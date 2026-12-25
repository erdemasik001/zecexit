//! Exit Dossier v1, validated like the zod schema in `packages/dossier`.

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Map, Value};
use zecexit_core::Network;

pub const PAYOUT_CHAIN_ID: u64 = 56;
/// USDT on BNB Chain.
pub const PAYOUT_TOKEN: &str = "0x55d398326f99059ff775485246999027b3197955";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Dossier {
    pub meta: Meta,
    pub exit_account: ExitAccount,
    pub zcash: Zcash,
    pub near: Near,
    #[serde(deserialize_with = "nullable")]
    pub bnb: Option<Bnb>,
    #[serde(default, deserialize_with = "not_null")]
    pub attestation: Option<Attestation>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Meta {
    pub version: u32,
    pub dossier_id: String,
    pub network: Network,
    pub mode: Mode,
    pub simulated: bool,
    pub created_at: String,
    pub tool: Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The funds came to the Exit Account in a public transaction.
    Provenance,
    /// The funds came from the user's own shielded wallet.
    Ownership,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub version: String,
    pub commit: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExitAccount {
    pub ufvk: String,
    pub birthday_height: u32,
    pub transparent_address: String,
    pub unified_address: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zcash {
    pub t1: Funding,
    pub t2: Transaction,
    #[serde(deserialize_with = "nullable")]
    pub t3: Option<Transaction>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Funding {
    pub txid: String,
    pub claimed_source: ClaimedSource,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transaction {
    pub txid: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimedSource {
    pub kind: SourceKind,
    #[serde(default, deserialize_with = "not_null")]
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    Exchange,
    OwnWallet,
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Near {
    pub quote_request: QuoteRequest,
    pub quote_response: QuoteResponse,
    #[serde(deserialize_with = "nullable")]
    pub final_status: Option<Map<String, Value>>,
    #[serde(default)]
    pub status_history: Option<Vec<StatusEntry>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteRequest {
    pub origin_asset: String,
    pub destination_asset: String,
    pub amount: String,
    /// Basis points.
    pub slippage_tolerance: u32,
    #[allow(dead_code, reason = "required by the schema")]
    pub refund_to: String,
    pub recipient: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QuoteResponse {
    pub deposit_address: String,
    pub deadline: String,
    pub amount_in: String,
    pub amount_out: String,
    pub correlation_id: String,
    #[allow(dead_code, reason = "required by the schema")]
    pub raw: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusEntry {
    pub at: String,
    #[allow(dead_code, reason = "required by the schema")]
    pub response: Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Bnb {
    pub chain_id: u64,
    pub recipient: String,
    pub token: Token,
    pub payout_tx_hash: String,
    pub amount_out: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    pub address: String,
    pub symbol: String,
    pub decimals: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Attestation {
    pub chain_id: u64,
    pub registry_address: String,
    pub pre_hash: String,
    #[serde(deserialize_with = "nullable")]
    pub final_hash: Option<String>,
}

/// A field that may be null but not absent.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// A field that may be absent but not null.
fn not_null<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// Something wrong with one field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// For example `zcash.t1.txid`.
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

pub fn parse(value: &Value) -> Result<Dossier, Vec<Issue>> {
    let dossier: Dossier = serde_path_to_error::deserialize(value).map_err(|e| {
        vec![Issue {
            path: e.path().to_string(),
            message: e.inner().to_string(),
        }]
    })?;
    let issues = check(&dossier);
    if issues.is_empty() {
        Ok(dossier)
    } else {
        Err(issues)
    }
}

/// The rules that the types do not express.
fn check(d: &Dossier) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut require = |ok: bool, path: &str, message: &str| {
        if !ok {
            issues.push(Issue {
                path: path.into(),
                message: message.into(),
            });
        }
    };

    const TIME: &str = "expected a UTC time like 2027-01-06T12:00:00Z";
    const TEXT: &str = "expected 1 to 200 characters";
    const AMOUNT: &str = "expected a whole number as a string";
    const HASH: &str = "expected 64 lowercase hex characters";
    const EVM_ADDRESS: &str = "expected a 0x address";

    require(d.meta.version == 1, "meta.version", "expected 1");
    require(
        is_uuid(&d.meta.dossier_id),
        "meta.dossierId",
        "expected a lowercase UUID",
    );
    require(is_time(&d.meta.created_at), "meta.createdAt", TIME);
    require(is_text(&d.meta.tool.name), "meta.tool.name", TEXT);
    require(is_text(&d.meta.tool.version), "meta.tool.version", TEXT);
    require(is_text(&d.meta.tool.commit), "meta.tool.commit", TEXT);

    let account = &d.exit_account;
    let (ufvk, unified, transparent) = match d.meta.network {
        Network::Main => ("uview1", "u1", ["t1", "t3"]),
        Network::Test => ("uviewtest1", "utest1", ["tm", "t2"]),
    };
    let network = "expected a value of the network in meta.network";
    require(account.ufvk.starts_with(ufvk), "exitAccount.ufvk", network);
    require(
        account.birthday_height >= 1,
        "exitAccount.birthdayHeight",
        "expected a block height",
    );
    require(
        transparent
            .iter()
            .any(|prefix| account.transparent_address.starts_with(prefix)),
        "exitAccount.transparentAddress",
        network,
    );
    require(
        account.unified_address.starts_with(unified),
        "exitAccount.unifiedAddress",
        network,
    );
    // 1Click exists on mainnet only, so an exit is simulated exactly when it is on testnet.
    require(
        d.meta.simulated == (d.meta.network == Network::Test),
        "meta.simulated",
        "must be true on testnet and false on mainnet",
    );

    let source = &d.zcash.t1.claimed_source;
    require(is_hash(&d.zcash.t1.txid), "zcash.t1.txid", HASH);
    require(
        source.label.as_deref().is_none_or(is_text),
        "zcash.t1.claimedSource.label",
        TEXT,
    );
    require(
        d.meta.mode == Mode::Provenance || source.kind == SourceKind::OwnWallet,
        "zcash.t1.claimedSource.kind",
        "must be own-wallet in ownership mode",
    );
    require(is_hash(&d.zcash.t2.txid), "zcash.t2.txid", HASH);
    require(
        d.zcash.t3.as_ref().is_none_or(|t3| is_hash(&t3.txid)),
        "zcash.t3.txid",
        HASH,
    );

    let (request, response) = (&d.near.quote_request, &d.near.quote_response);
    require(
        is_amount(&request.amount),
        "near.quoteRequest.amount",
        AMOUNT,
    );
    require(
        request.slippage_tolerance <= 10_000,
        "near.quoteRequest.slippageTolerance",
        "expected at most 10000",
    );
    require(
        is_evm_address(&request.recipient),
        "near.quoteRequest.recipient",
        EVM_ADDRESS,
    );
    require(
        is_time(&response.deadline),
        "near.quoteResponse.deadline",
        TIME,
    );
    require(
        is_amount(&response.amount_in),
        "near.quoteResponse.amountIn",
        AMOUNT,
    );
    require(
        is_amount(&response.amount_out),
        "near.quoteResponse.amountOut",
        AMOUNT,
    );
    require(
        is_text(&response.correlation_id),
        "near.quoteResponse.correlationId",
        TEXT,
    );
    for (i, entry) in d.near.status_history.iter().flatten().enumerate() {
        require(
            is_time(&entry.at),
            &format!("near.statusHistory[{i}].at"),
            TIME,
        );
    }
    require(
        d.zcash.t3.is_some() || d.near.final_status.is_none(),
        "near.finalStatus",
        "must be null before the deposit",
    );
    require(
        d.near.final_status.is_some() || d.bnb.is_none(),
        "bnb",
        "must be null before the final status",
    );

    if let Some(bnb) = &d.bnb {
        require(
            bnb.chain_id == PAYOUT_CHAIN_ID,
            "bnb.chainId",
            "expected 56",
        );
        require(is_evm_address(&bnb.recipient), "bnb.recipient", EVM_ADDRESS);
        require(
            bnb.token.address.eq_ignore_ascii_case(PAYOUT_TOKEN),
            "bnb.token.address",
            "expected USDT on BNB Chain",
        );
        require(
            bnb.token.symbol == "USDT",
            "bnb.token.symbol",
            "expected USDT",
        );
        require(
            bnb.token.decimals == 18,
            "bnb.token.decimals",
            "expected 18",
        );
        // A simulated hash is not hex, so that it cannot be mistaken for a real one.
        require(
            bnb.payout_tx_hash.strip_prefix("0x").is_some_and(|hash| {
                hash.len() == 64
                    && hash.bytes().all(|b| {
                        b.is_ascii_hexdigit() || (d.meta.simulated && b.is_ascii_alphanumeric())
                    })
            }),
            "bnb.payoutTxHash",
            "expected a transaction hash",
        );
        require(is_amount(&bnb.amount_out), "bnb.amountOut", AMOUNT);
    }
    if let Some(attestation) = &d.attestation {
        require(
            attestation.chain_id >= 1,
            "attestation.chainId",
            "expected a chain id",
        );
        require(
            is_evm_address(&attestation.registry_address),
            "attestation.registryAddress",
            EVM_ADDRESS,
        );
        require(is_hash(&attestation.pre_hash), "attestation.preHash", HASH);
        require(
            attestation.final_hash.as_deref().is_none_or(is_hash),
            "attestation.finalHash",
            HASH,
        );
    }
    issues
}

fn is_text(s: &str) -> bool {
    (1..=200).contains(&s.encode_utf16().count())
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(is_lower_hex)
}

fn is_lower_hex(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'a'..=b'f')
}

fn is_evm_address(s: &str) -> bool {
    s.strip_prefix("0x")
        .is_some_and(|hex| hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Every accepted amount fits in a `u128`.
fn is_amount(s: &str) -> bool {
    (1..=38).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'))
}

fn is_uuid(s: &str) -> bool {
    let groups: Vec<_> = s.split('-').collect();
    groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups.iter().all(|g| g.bytes().all(is_lower_hex))
}

fn is_time(s: &str) -> bool {
    let shape = |s: &str, pattern: &str| {
        s.len() == pattern.len()
            && s.bytes().zip(pattern.bytes()).all(|(b, p)| {
                if p == b'0' {
                    b.is_ascii_digit()
                } else {
                    b == p
                }
            })
    };
    let Some(time) = s.strip_suffix('Z') else {
        return false;
    };
    let (seconds, fraction) = time.split_once('.').unwrap_or((time, "0"));
    shape(seconds, "0000-00-00T00:00:00")
        && !fraction.is_empty()
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{phase_2a, sample, set};

    #[test]
    fn accepts_the_sample_and_the_simulated_exit() {
        assert!(parse(&sample()["dossier"]).is_ok());
        assert!(parse(&phase_2a()).is_ok());
    }

    #[test]
    fn names_the_field_that_is_wrong() {
        let sample = sample();
        for case in sample["invalid"].as_array().unwrap() {
            let field = case["set"].as_str().unwrap();
            let mut dossier = sample["dossier"].clone();
            set(&mut dossier, field, case["value"].clone());
            let issues = parse(&dossier).expect_err(field);
            // zod reports an unknown field on its parent, serde on the field itself.
            let expected = match case["path"].as_str().unwrap() {
                "" => field,
                path => path,
            };
            assert!(
                issues.iter().any(|issue| issue.path == expected),
                "{field}: {issues:?}"
            );
        }
    }

    #[test]
    fn required_and_optional_fields() {
        let dossier = sample()["dossier"].clone();
        for (parent, key) in [("", "bnb"), ("/zcash", "t3"), ("/near", "finalStatus")] {
            let mut dossier = dossier.clone();
            let object = dossier.pointer_mut(parent).unwrap().as_object_mut();
            object.unwrap().remove(key).unwrap();
            assert!(parse(&dossier).is_err(), "{key} is required");
        }
        for (field, ok) in [
            ("near.statusHistory", true),
            ("attestation", false),
            ("zcash.t1.claimedSource.label", false),
        ] {
            let mut dossier = dossier.clone();
            set(&mut dossier, field, Value::Null);
            assert_eq!(parse(&dossier).is_ok(), ok, "{field} set to null");
        }
    }
}
