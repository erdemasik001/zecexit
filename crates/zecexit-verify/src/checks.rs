//! The checks. They are pure: `evidence.rs` fetches everything they look at.

use serde_json::{Value, json};
use zecexit_core::{NoteRecord, TransparentTx};

use crate::{
    canonical,
    dossier::{self, Dossier, Mode},
    evidence::Evidence,
    report::{Check, Id, Report, Status, Verdict},
};

/// `Transfer(address,address,uint256)`
const TRANSFER_TOPIC: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";

const REMAINING: [Id; 8] = [
    Id::Z1,
    Id::Z2,
    Id::Z3,
    Id::Z4,
    Id::Z5,
    Id::Z6,
    Id::N1,
    Id::B1,
];

/// The report on a dossier that is not valid JSON.
pub fn not_json(error: &str) -> Report {
    let mut checks = vec![
        skipped(Id::H1, "there is nothing to hash"),
        Check::new(Id::S1, Status::Fail, format!("not valid JSON: {error}")),
    ];
    checks.extend(REMAINING.map(|id| skipped(id, "the dossier is not valid")));
    report(None, None, None, checks)
}

/// The report on a dossier that does not follow the schema.
pub fn invalid(value: &Value, issues: &[dossier::Issue]) -> Report {
    let list: Vec<_> = issues.iter().map(ToString::to_string).collect();
    let mut checks = vec![
        Check::new(
            Id::H1,
            Status::Info,
            "computed the hash; claimed hashes are only compared for a valid dossier",
        ),
        Check::new(Id::S1, Status::Fail, list.join("; ")),
    ];
    checks.extend(REMAINING.map(|id| skipped(id, "the dossier is not valid")));
    report(None, Some(canonical::dossier_hash(value)), None, checks)
}

/// The report on a valid dossier.
pub fn run(value: &Value, dossier: &Dossier, evidence: &Evidence) -> Report {
    let dossier_hash = canonical::dossier_hash(value);
    let pre_hash = canonical::pre_hash(value);
    let mut checks = vec![
        hash(dossier, &dossier_hash, &pre_hash),
        Check::new(Id::S1, Status::Pass, "a valid Exit Dossier v1"),
    ];
    checks.extend(zcash(dossier, evidence));
    checks.push(one_click(dossier, evidence));
    checks.push(payout(dossier, evidence));
    report(Some(dossier), Some(dossier_hash), Some(pre_hash), checks)
}

fn report(
    dossier: Option<&Dossier>,
    dossier_hash: Option<String>,
    pre_hash: Option<String>,
    checks: Vec<Check>,
) -> Report {
    Report {
        verdict: Verdict::of(&checks),
        failed: checks
            .iter()
            .filter(|check| check.status == Status::Fail)
            .map(|check| check.id)
            .collect(),
        dossier_id: dossier.map(|d| d.meta.dossier_id.clone()),
        network: dossier.map(|d| d.meta.network),
        mode: dossier.map(|d| d.meta.mode),
        simulated: dossier.map(|d| d.meta.simulated),
        dossier_hash,
        pre_hash,
        verifier: concat!("zecexit-verify ", env!("CARGO_PKG_VERSION")),
        checks,
    }
}

fn skipped(id: Id, reason: &str) -> Check {
    Check::new(id, Status::Skipped, reason)
}

/// H1
fn hash(dossier: &Dossier, dossier_hash: &str, pre_hash: &str) -> Check {
    let Some(claimed) = &dossier.attestation else {
        return Check::new(
            Id::H1,
            Status::Info,
            format!("computed {dossier_hash}; the dossier claims no hash to compare it with"),
        );
    };
    let wrong_final = claimed
        .final_hash
        .as_deref()
        .is_some_and(|claimed| claimed != dossier_hash);
    Check::from_result(
        Id::H1,
        if claimed.pre_hash != pre_hash {
            Err(format!(
                "the attestation claims the pre-hash {}, computed {pre_hash}",
                claimed.pre_hash
            ))
        } else if wrong_final {
            Err(format!(
                "the attestation claims another final hash; computed {dossier_hash}"
            ))
        } else {
            Ok(format!(
                "computed {dossier_hash}; it agrees with the attestation"
            ))
        },
    )
}

/// Z1 to Z6
fn zcash(dossier: &Dossier, evidence: &Evidence) -> Vec<Check> {
    let mut checks = Vec::new();
    // The notes that T2 created for the account, if the checks up to Z2 pass.
    let mut received: Option<Vec<&NoteRecord>> = None;
    match &evidence.account {
        Err(reason) => {
            checks.push(Check::new(Id::Z1, Status::Fail, reason));
            checks.push(skipped(Id::Z2, "Z1 failed"));
        }
        Ok(account) => {
            checks.push(Check::new(
                Id::Z1,
                Status::Pass,
                format!(
                    "scanned blocks {} to {} with the viewing key alone; notes received: {}",
                    dossier.exit_account.birthday_height,
                    account.tip,
                    account.notes.len()
                ),
            ));
            match receipt(dossier, evidence) {
                Ok(notes) => {
                    let summary: Vec<_> = notes
                        .iter()
                        .map(|n| {
                            format!("{} zat in {} (nullifier {})", n.value, n.pool, n.nullifier)
                        })
                        .collect();
                    let data: Vec<_> = notes
                        .iter()
                        .map(|n| {
                            json!({ "pool": n.pool, "value": n.value.to_string(),
                                    "nullifier": n.nullifier, "height": n.received_height })
                        })
                        .collect();
                    checks.push(
                        Check::new(
                            Id::Z2,
                            Status::Pass,
                            format!("T2 paid the account {}", summary.join(", ")),
                        )
                        .with_data(json!({ "notes": data })),
                    );
                    received = Some(notes);
                }
                Err(reason) => checks.push(Check::new(Id::Z2, Status::Fail, reason)),
            }
        }
    }
    let received = received.as_deref();
    checks.push(match received {
        Some(received) => Check::from_result(Id::Z3, spend(dossier, evidence, received)),
        None => skipped(Id::Z3, "there is no received note to follow"),
    });
    checks.push(Check::from_result(
        Id::Z4,
        deposit(dossier, evidence, received),
    ));
    let private_funding = dossier.meta.mode == Mode::Ownership;
    checks.push(if private_funding {
        Check::new(
            Id::Z5,
            Status::Info,
            "ownership mode: the funding is shielded, so its path is not public",
        )
    } else {
        Check::from_result(Id::Z5, link(dossier, evidence, received))
    });
    checks.push(source(evidence, private_funding));
    checks
}

fn sum(notes: &[&NoteRecord]) -> u64 {
    notes.iter().map(|note| note.value).sum()
}

/// Z2
fn receipt<'a>(dossier: &Dossier, evidence: &'a Evidence) -> Result<Vec<&'a NoteRecord>, String> {
    let account = evidence.account.as_ref().map_err(Clone::clone)?;
    let t2 = &dossier.zcash.t2.txid;
    let notes: Vec<_> = account.notes.iter().filter(|n| n.txid == *t2).collect();
    if notes.is_empty() {
        return Err(format!("T2 {t2} created no note for this viewing key"));
    }
    let claimed = &dossier.exit_account;
    if account.addresses.transparent != claimed.transparent_address
        || account.addresses.unified != claimed.unified_address
    {
        return Err("the addresses in exitAccount do not belong to this viewing key".into());
    }
    Ok(notes)
}

/// Z3
fn spend(
    dossier: &Dossier,
    evidence: &Evidence,
    received: &[&NoteRecord],
) -> Result<String, String> {
    let t3 = dossier
        .zcash
        .t3
        .as_ref()
        .map(|t3| t3.txid.as_str())
        .ok_or("the dossier has no T3")?;
    for note in received {
        match note.spent_in_txid.as_deref() {
            None => return Err("the note from T2 is unspent".into()),
            Some(txid) if txid != t3 => {
                return Err(format!("the note from T2 was spent in {txid}, not in T3"));
            }
            Some(_) => {}
        }
    }
    let foreign = evidence
        .account
        .iter()
        .flat_map(|account| &account.notes)
        .find(|n| n.spent_in_txid.as_deref() == Some(t3) && n.txid != dossier.zcash.t2.txid);
    if let Some(note) = foreign {
        return Err(format!("T3 also spends a note from {}", note.txid));
    }
    if evidence.t3.as_ref().is_some_and(|tx| !tx.inputs.is_empty()) {
        return Err("T3 also spends transparent outputs".into());
    }
    Ok("T3 reveals the nullifier of the note from T2, and spends no other note".into())
}

fn mined<'a>(
    name: &str,
    txid: &str,
    tx: Option<&'a TransparentTx>,
) -> Result<&'a TransparentTx, String> {
    let tx = tx.ok_or_else(|| format!("{name} {txid} does not exist on this network"))?;
    match tx.mined_height {
        Some(_) => Ok(tx),
        None => Err(format!("{name} {txid} is not mined")),
    }
}

/// Z4
fn deposit(
    dossier: &Dossier,
    evidence: &Evidence,
    received: Option<&[&NoteRecord]>,
) -> Result<String, String> {
    let t3 = dossier.zcash.t3.as_ref().ok_or("the dossier has no T3")?;
    let t3 = mined("T3", &t3.txid, evidence.t3.as_ref())?;
    let quote = &dossier.near.quote_response;
    let paid: Vec<_> = t3
        .outputs
        .iter()
        .filter(|output| output.address.as_deref() == Some(&quote.deposit_address))
        .map(|output| output.value)
        .collect();
    if paid.is_empty() {
        return Err(format!(
            "T3 pays nothing to the deposit address {}",
            quote.deposit_address
        ));
    }
    let amount = &quote.amount_in;
    if !paid.iter().any(|value| value.to_string() == *amount) {
        return Err(format!(
            "T3 pays {paid:?} zat to the deposit address, but the quote is for {amount}"
        ));
    }
    if received.is_some_and(|notes| u128::from(sum(notes)) < parse_amount(amount)) {
        return Err("the note from T2 is smaller than the deposit".into());
    }
    Ok(format!(
        "T3 pays exactly the quoted {amount} zat to the deposit address"
    ))
}

/// Z5
fn link(
    dossier: &Dossier,
    evidence: &Evidence,
    received: Option<&[&NoteRecord]>,
) -> Result<String, String> {
    let t1 = mined("T1", &dossier.zcash.t1.txid, evidence.t1.as_ref())?;
    let t2 = mined("T2", &dossier.zcash.t2.txid, evidence.t2.as_ref())?;
    let address = &dossier.exit_account.transparent_address;
    let pays = |output: &&zecexit_core::TransparentOutput| output.address.as_ref() == Some(address);
    if !t1.outputs.iter().any(|output| pays(&output)) {
        return Err(format!("T1 pays nothing to {address}"));
    }
    if t2.inputs.is_empty() {
        return Err("T2 spends no transparent output".into());
    }
    let mut total = 0;
    for input in &t2.inputs {
        let output = t1
            .outputs
            .get(input.index as usize)
            .filter(|output| input.txid == t1.txid && pays(output))
            .ok_or_else(|| {
                format!(
                    "T2 spends output {} of {}, which is not a payment of T1 to the account",
                    input.index, input.txid
                )
            })?;
        total += output.value;
    }
    if received.is_some_and(|notes| sum(notes) > total) {
        return Err("T2 shields more than T1 paid, so it has another source".into());
    }
    Ok(format!(
        "T1 paid {total} zat to the account, and T2 spends exactly that"
    ))
}

/// Z6
fn source(evidence: &Evidence, private_funding: bool) -> Check {
    let info = |reason: String| Check::new(Id::Z6, Status::Info, reason);
    if private_funding {
        return info("ownership mode: the source is the user's claim and is not public".into());
    }
    let Some(t1) = &evidence.t1 else {
        return info("T1 was not found".into());
    };
    if t1.coinbase {
        return info("T1 is a mining reward".into());
    }
    if t1.inputs.is_empty() {
        return info("T1 was paid from a shielded pool, so its sender is not public".into());
    }
    let addresses = &evidence.t1_sources;
    info(format!(
        "T1 has {} transparent inputs, from {}. Who controls them is not checked",
        t1.inputs.len(),
        if addresses.is_empty() {
            "unknown addresses".into()
        } else {
            addresses.join(", ")
        }
    ))
    .with_data(json!({ "inputs": t1.inputs.len(), "addresses": addresses }))
}

/// N1
fn one_click(dossier: &Dossier, evidence: &Evidence) -> Check {
    if dossier.meta.simulated {
        return Check::new(
            Id::N1,
            Status::Simulated,
            "the swap was simulated; 1Click was not asked",
        );
    }
    Check::from_result(Id::N1, swap(dossier, evidence.status.as_ref()))
}

fn swap(dossier: &Dossier, status: Option<&Value>) -> Result<String, String> {
    let (Some(t3), Some(bnb)) = (&dossier.zcash.t3, &dossier.bnb) else {
        return Err("the dossier has no payout".into());
    };
    let status = status.ok_or("1Click does not know this deposit address")?;
    if status["status"] != "SUCCESS" {
        return Err(format!("1Click reports {}", status["status"]));
    }
    let lists = |field: &str, hash: &str| {
        status["swapDetails"][field]
            .as_array()
            .into_iter()
            .flatten()
            .any(|tx| {
                tx["hash"]
                    .as_str()
                    .is_some_and(|h| h.eq_ignore_ascii_case(hash))
            })
    };
    if !lists("originChainTxHashes", &t3.txid) {
        return Err("1Click does not list T3 as a deposit of this swap".into());
    }
    if !lists("destinationChainTxHashes", &bnb.payout_tx_hash) {
        return Err("1Click does not list the payout transaction for this swap".into());
    }
    // The quote in the dossier must be the one that 1Click has on record.
    let request = &status["quoteResponse"]["quoteRequest"];
    let quote = &status["quoteResponse"]["quote"];
    let (near, asked) = (&dossier.near, &dossier.near.quote_request);
    let same = |actual: &Value, claimed: &str| {
        actual
            .as_str()
            .is_some_and(|a| a.eq_ignore_ascii_case(claimed))
    };
    for (field, matches) in [
        (
            "depositAddress",
            quote["depositAddress"] == near.quote_response.deposit_address.as_str(),
        ),
        (
            "amountIn",
            same(&quote["amountIn"], &near.quote_response.amount_in),
        ),
        (
            "amountOut",
            same(&quote["amountOut"], &near.quote_response.amount_out),
        ),
        (
            "originAsset",
            same(&request["originAsset"], &asked.origin_asset),
        ),
        (
            "destinationAsset",
            same(&request["destinationAsset"], &asked.destination_asset),
        ),
        (
            "recipient",
            same(&request["recipient"], &asked.recipient)
                && same(&request["recipient"], &bnb.recipient),
        ),
        (
            "slippageTolerance",
            request["slippageTolerance"] == asked.slippage_tolerance,
        ),
    ] {
        if !matches {
            return Err(format!(
                "1Click has another {field} on record for this swap"
            ));
        }
    }
    Ok("1Click reports SUCCESS for this quote, with T3 as deposit and this payout".into())
}

/// B1
fn payout(dossier: &Dossier, evidence: &Evidence) -> Check {
    if dossier.meta.simulated {
        return Check::new(
            Id::B1,
            Status::Simulated,
            "the payout was simulated; there is no BSC transaction",
        );
    }
    Check::from_result(Id::B1, transfer(dossier, evidence.receipt.as_ref()))
}

fn transfer(dossier: &Dossier, receipt: Option<&Value>) -> Result<String, String> {
    let bnb = dossier.bnb.as_ref().ok_or("the dossier has no payout")?;
    let receipt = receipt.ok_or("the payout transaction does not exist on BSC")?;
    if receipt["status"] != "0x1" {
        return Err("the payout transaction failed".into());
    }
    let same = |value: &Value, expected: &str| {
        value
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(expected))
    };
    let recipient = format!("0x{:0>64}", &bnb.recipient[2..]);
    let amounts: Vec<u128> = receipt["logs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|log| {
            same(&log["address"], &bnb.token.address)
                && same(&log["topics"][0], TRANSFER_TOPIC)
                && same(&log["topics"][2], &recipient)
        })
        .filter_map(|log| log["data"].as_str()?.strip_prefix("0x"))
        .filter_map(|data| u128::from_str_radix(data, 16).ok())
        .collect();
    if amounts.is_empty() {
        return Err(format!(
            "the transaction transfers no {} to {}",
            bnb.token.symbol, bnb.recipient
        ));
    }
    let quoted = parse_amount(&dossier.near.quote_response.amount_out);
    let tolerance = share(quoted, dossier.near.quote_request.slippage_tolerance);
    let in_band = |amount: u128| amount.abs_diff(quoted) <= tolerance;
    let Some(amount) = amounts.iter().find(|amount| in_band(**amount)) else {
        return Err(format!(
            "the transfer of {amounts:?} is outside the slippage tolerance around {quoted}"
        ));
    };
    if !in_band(parse_amount(&bnb.amount_out)) {
        return Err(format!(
            "bnb.amountOut is {}, but {amount} was transferred",
            bnb.amount_out
        ));
    }
    Ok(format!(
        "{} received {amount} units of {}; the quote was {quoted}",
        bnb.recipient, bnb.token.symbol
    ))
}

/// The schema limits amounts to 38 digits, so this cannot fail.
fn parse_amount(amount: &str) -> u128 {
    amount.parse().unwrap_or(u128::MAX)
}

/// `amount * basis_points / 10000`, without overflow.
fn share(amount: u128, basis_points: u32) -> u128 {
    let basis_points = u128::from(basis_points);
    amount / 10_000 * basis_points + amount % 10_000 * basis_points / 10_000
}
