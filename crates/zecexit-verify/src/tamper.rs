//! Changed copies of dossiers must fail on exactly the right check.
//!
//! The same cases run offline, on evidence recorded from testnet, and against testnet itself:
//!
//! ```text
//! ZECEXIT_LIVE_TESTS=1 cargo test -p zecexit-verify live -- --nocapture
//! ```

use serde_json::{Value, json};
use zecexit_core::{
    Addresses, Network, NoteRecord, OutPoint, TransparentOutput, TransparentTx, addresses_of,
};

use crate::{
    canonical, checks, dossier,
    evidence::{self, AccountView, Endpoints, Evidence},
    report::{Id, Report, Status, Verdict},
    testing::{phase_2a, sample, set},
};

const T1: &str = "d315cad321e3be7a62d40be73e437aa2d2b67575e1d32ec9d1f2c1356d9c39df";
const T2: &str = "7ea923f9390cfa033e987d8836470925bfb953e61ec26c7bb39033656d34b61a";
const T3: &str = "82bd97613b578df733f9d704edfffe7654de990068d8ad00818cffa4bdc5a67b";
const T2_HEIGHT: u32 = 4_783_126;
const T3_HEIGHT: u32 = 4_783_134;
/// The deposit account of the simulated exit.
const DEPOSIT_ADDRESS: &str = "tmSsZHfCYS7LdYjoauqXFWKVkhvdDfC8rDg";

/// The testnet viewing key of the public all-zero-entropy BIP-39 mnemonic. The live run uses
/// `ZECEXIT_TEST_OTHER_UFVK` instead, if it is set.
const OTHER_UFVK: &str = "uviewtest1w4wqdd4qw09p5hwll0u5wgl9m359nzn0z5hevyllf9ymg7a2ep7ndk5rhh4gut0gaanep78eylutxdua5unlpcpj8gvh9tjwf7r20de8074g7g6ywvawjuhuxc0hlsxezvn64cdsr49pcyzncjx5q084fcnk9qwa2hj5ae3dplstlg9yv950hgs9jjfnxvtcvu79mdrq66ajh62t5zrvp8tqkqsgh8r4xa6dr2v0mdruac46qk4hlddm58h3khmrrn8awwdm20vfxsr9n6a94vkdf3dzyfpdul558zgxg80kkgth4ghzudd7nx5gvry49sxs78l9xft0lme0llmc5pkh0a4dv4ju6xv4a2y7xh6ekrnehnyrhwcfnpsqw4qwwm3q6c8r02fnqxt9adqwuj5hyzedt9ms9sk0j35ku7j6sm6z0m2x4cesch6nhe9ln44wpw8e7nnyak0up92d6mm6dwdx4r60pyaq7k8vj0r2neqxtqmsgcrd";

struct Case {
    name: &'static str,
    changes: Vec<(&'static str, Value)>,
    /// The checks that must fail, and no others.
    fails: &'static [Id],
}

fn cases(other_ufvk: &str) -> Vec<Case> {
    let case = |name, field, value: Value, fails| Case {
        name,
        changes: vec![(field, value)],
        fails,
    };
    let unknown_txid = json!("ab".repeat(32));
    let attestation = |pre_hash: &str| {
        json!({ "chainId": 97, "registryAddress": format!("0x{}", "6".repeat(40)),
                "preHash": pre_hash, "finalHash": null })
    };
    vec![
        Case {
            name: "unchanged",
            changes: vec![],
            fails: &[],
        },
        // The cases that the Phase 3 brief lists.
        case(
            "T3 is an unknown transaction",
            "zcash.t3.txid",
            unknown_txid.clone(),
            &[Id::Z3, Id::Z4],
        ),
        case(
            "T3 is another real transaction (T2)",
            "zcash.t3.txid",
            json!(T2),
            &[Id::Z3, Id::Z4],
        ),
        case(
            "amountIn is 1 zatoshi higher",
            "near.quoteResponse.amountIn",
            json!("2000001"),
            &[Id::Z4],
        ),
        case(
            "another deposit address",
            "near.quoteResponse.depositAddress",
            json!("tmBsTi2xWTjUdEXnuTceL7fecEQKeWaPDJd"),
            &[Id::Z4],
        ),
        case(
            "viewing key of another account",
            "exitAccount.ufvk",
            json!(other_ufvk),
            &[Id::Z2],
        ),
        case(
            "another payout hash",
            "bnb.payoutTxHash",
            json!(format!("0xSIMULATED{}", "1".repeat(55))),
            &[],
        ),
        // Further cases.
        case(
            "T1 is an unknown transaction",
            "zcash.t1.txid",
            unknown_txid.clone(),
            &[Id::Z5],
        ),
        case(
            "T1 is another real transaction (T3)",
            "zcash.t1.txid",
            json!(T3),
            &[Id::Z5],
        ),
        case(
            "T2 is an unknown transaction",
            "zcash.t2.txid",
            unknown_txid,
            &[Id::Z2, Id::Z5],
        ),
        case(
            "another transparent address",
            "exitAccount.transparentAddress",
            json!("tmBsTi2xWTjUdEXnuTceL7fecEQKeWaPDJd"),
            &[Id::Z2, Id::Z5],
        ),
        case(
            "another unified address",
            "exitAccount.unifiedAddress",
            json!("utest1example"),
            &[Id::Z2],
        ),
        case(
            "birthday after T2",
            "exitAccount.birthdayHeight",
            json!(T2_HEIGHT + 1),
            &[Id::Z2],
        ),
        case(
            "birthday in the future",
            "exitAccount.birthdayHeight",
            json!(u32::MAX),
            &[Id::Z1],
        ),
        case(
            "damaged viewing key",
            "exitAccount.ufvk",
            json!("uviewtest1damaged"),
            &[Id::Z1],
        ),
        Case {
            name: "T3 removed",
            changes: vec![
                ("bnb", Value::Null),
                ("near.finalStatus", Value::Null),
                ("near.statusHistory", Value::Null),
                ("zcash.t3", Value::Null),
            ],
            fails: &[Id::Z3, Id::Z4],
        },
        case(
            "not marked as simulated",
            "meta.simulated",
            json!(false),
            &[Id::S1],
        ),
        case("moved to mainnet", "meta.network", json!("main"), &[Id::S1]),
        case("unknown field", "note", json!("x"), &[Id::S1]),
        case(
            "attestation of the right pre-hash",
            "attestation",
            attestation(&canonical::pre_hash(&phase_2a())),
            &[],
        ),
        case(
            "attestation of another pre-hash",
            "attestation",
            attestation(&"0".repeat(64)),
            &[Id::H1],
        ),
        case("ownership mode", "meta.mode", json!("ownership"), &[]),
    ]
}

impl Case {
    fn dossier(&self) -> Value {
        let mut dossier = phase_2a();
        for (field, value) in &self.changes {
            set(&mut dossier, field, value.clone());
        }
        dossier
    }

    fn check(&self, report: &Report) {
        assert_eq!(report.failed, self.fails, "{}: {report}", self.name);
        // Never PASS: this is a simulated exit.
        let verdict = if self.fails.is_empty() {
            Verdict::Simulated
        } else {
            Verdict::Fail
        };
        assert_eq!(report.verdict, verdict, "{}", self.name);
        let original = canonical::dossier_hash(&phase_2a());
        let changed = canonical::dossier_hash(&self.dossier()) != original;
        // The hash covers everything except the attestation.
        let covered = self
            .changes
            .iter()
            .any(|(field, _)| *field != "attestation");
        assert_eq!(changed, covered, "{}", self.name);
        assert_eq!(
            report.dossier_hash.as_deref() != Some(&original),
            covered,
            "{}",
            self.name
        );
    }
}

fn note(txid: &str, value: u64, height: u32, nullifier: &str, spent: Option<&str>) -> NoteRecord {
    NoteRecord {
        txid: txid.into(),
        pool: "ironwood".into(),
        value,
        received_height: height,
        spent_in_txid: spent.map(Into::into),
        nullifier: nullifier.into(),
    }
}

fn paid(address: &str, value: u64) -> TransparentOutput {
    TransparentOutput {
        address: Some(address.into()),
        value,
    }
}

/// Answers like testnet did when the evidence was recorded.
fn recorded(value: &Value) -> Evidence {
    let dossier = dossier::parse(value).unwrap();
    let original = dossier::parse(&phase_2a()).unwrap();
    let own = &original.exit_account;
    let tx = |txid: &str| {
        let (height, inputs, outputs) = match txid {
            T1 => (
                4_783_123,
                vec![],
                vec![paid(&own.transparent_address, 2_006_000)],
            ),
            T2 => (
                T2_HEIGHT,
                vec![OutPoint {
                    txid: T1.into(),
                    index: 0,
                }],
                vec![],
            ),
            T3 => (T3_HEIGHT, vec![], vec![paid(DEPOSIT_ADDRESS, 2_000_000)]),
            _ => return None,
        };
        Some(TransparentTx {
            txid: txid.into(),
            mined_height: Some(height),
            coinbase: false,
            inputs,
            outputs,
        })
    };
    let disclosed = &dossier.exit_account;
    let account = match addresses_of(Network::Test, &disclosed.ufvk) {
        Err(e) => Err(e.to_string()),
        Ok(_) if disclosed.birthday_height > RECORDED_TIP => Err("birthday".into()),
        Ok(addresses) => {
            let mut notes = Vec::new();
            if disclosed.ufvk == own.ufvk {
                notes = recorded_notes();
                notes.retain(|note| note.received_height >= disclosed.birthday_height);
            }
            Ok(AccountView {
                addresses,
                notes,
                tip: RECORDED_TIP,
            })
        }
    };
    Evidence {
        account,
        t1: tx(&dossier.zcash.t1.txid),
        t2: tx(&dossier.zcash.t2.txid),
        t3: dossier.zcash.t3.as_ref().and_then(|t3| tx(&t3.txid)),
        t1_sources: vec![],
        status: None,
        receipt: None,
    }
}

const RECORDED_TIP: u32 = 4_783_247;

fn recorded_notes() -> Vec<NoteRecord> {
    vec![
        note(
            T2,
            2_003_000,
            T2_HEIGHT,
            "1695f5f31bb876926f7df2ab0e2669581a54aef198e619cf38285751a1db533a",
            Some(T3),
        ),
        note(
            T3,
            0,
            T3_HEIGHT,
            "011488dfec5db62a3341ac9fd86cfc7e8e3b218d9e33adc605110780d793bb06",
            None,
        ),
    ]
}

/// Verifies like the binary does, but on recorded evidence.
fn verify_recorded(value: &Value) -> Report {
    match dossier::parse(value) {
        Ok(dossier) => checks::run(value, &dossier, &recorded(value)),
        Err(issues) => checks::invalid(value, &issues),
    }
}

fn status(report: &Report, id: Id) -> Status {
    let check = report.checks.iter().find(|check| check.id == id).unwrap();
    check.status
}

#[test]
fn each_change_fails_on_the_right_check() {
    for case in cases(OTHER_UFVK) {
        case.check(&verify_recorded(&case.dossier()));
    }
}

fn assert_statuses_of_the_simulated_exit(report: &Report) {
    for (id, expected) in [
        (Id::H1, Status::Info),
        (Id::S1, Status::Pass),
        (Id::Z1, Status::Pass),
        (Id::Z2, Status::Pass),
        (Id::Z3, Status::Pass),
        (Id::Z4, Status::Pass),
        (Id::Z5, Status::Pass),
        (Id::Z6, Status::Info),
        (Id::N1, Status::Simulated),
        (Id::B1, Status::Simulated),
    ] {
        assert_eq!(status(report, id), expected, "{id:?}");
    }
}

#[test]
fn the_simulated_exit_is_green_and_simulated() {
    assert_statuses_of_the_simulated_exit(&verify_recorded(&phase_2a()));
}

/// Cases that need other chain data instead of another dossier.
#[test]
fn commingled_funds_fail() {
    let value = phase_2a();
    let dossier = dossier::parse(&value).unwrap();
    let failed = |change: &dyn Fn(&mut Evidence)| {
        let mut evidence = recorded(&value);
        change(&mut evidence);
        checks::run(&value, &dossier, &evidence).failed
    };
    let notes = |e: &mut Evidence, change: &dyn Fn(&mut Vec<NoteRecord>)| {
        change(&mut e.account.as_mut().unwrap().notes);
    };
    let foreign = OutPoint {
        txid: "cd".repeat(32),
        index: 0,
    };

    let other_note = |e: &mut Evidence| {
        notes(e, &|n| {
            n.push(note(&"cd".repeat(32), 5, T2_HEIGHT, "00", Some(T3)))
        });
    };
    assert_eq!(failed(&other_note), [Id::Z3]);
    assert_eq!(
        failed(&|e| notes(e, &|n| n[0].spent_in_txid = None)),
        [Id::Z3]
    );
    assert_eq!(
        failed(&|e| notes(e, &|n| n[0].spent_in_txid = Some("cd".repeat(32)))),
        [Id::Z3]
    );
    assert_eq!(
        failed(&|e| e.t3.as_mut().unwrap().inputs.push(foreign.clone())),
        [Id::Z3]
    );
    // The deposit is larger than what came from T2.
    assert_eq!(failed(&|e| notes(e, &|n| n[0].value = 1_999_999)), [Id::Z4]);
    // T2 shields something else as well.
    assert_eq!(
        failed(&|e| e.t2.as_mut().unwrap().inputs.push(foreign.clone())),
        [Id::Z5]
    );
    assert_eq!(failed(&|e| notes(e, &|n| n[0].value = 2_006_001)), [Id::Z5]);
    // Transactions that are not mined prove nothing.
    assert_eq!(
        failed(&|e| e.t1.as_mut().unwrap().mined_height = None),
        [Id::Z5]
    );
    assert_eq!(
        failed(&|e| e.t3.as_mut().unwrap().mined_height = None),
        [Id::Z4]
    );
}

/// An invented exit on mainnet that satisfies every check. Phase 2B will replace it by a real one.
fn invented() -> (Value, Evidence) {
    let value = sample()["dossier"].clone();
    let txid = |digit: &str| digit.repeat(64);
    let tx = |digit, inputs, outputs| {
        Some(TransparentTx {
            txid: txid(digit),
            mined_height: Some(1),
            coinbase: false,
            inputs,
            outputs,
        })
    };
    let input = |digit: &str| {
        vec![OutPoint {
            txid: digit.repeat(64),
            index: 0,
        }]
    };
    let near = &value["near"];
    let mut quote = near["quoteResponse"]["raw"]["quote"].clone();
    quote["depositAddress"] = near["quoteResponse"]["depositAddress"].clone();
    let word = |hex: &str| format!("0x{hex:0>64}");
    let evidence = Evidence {
        account: Ok(AccountView {
            addresses: Addresses {
                unified: "u1example".into(),
                transparent: "t1Example".into(),
            },
            notes: vec![note(&txid("2"), 1_997_000, 1, "00", Some(&txid("3")))],
            tip: 1,
        }),
        t1: tx("1", input("9"), vec![paid("t1Example", 2_000_000)]),
        t2: tx("2", input("1"), vec![]),
        t3: tx("3", vec![], vec![paid("t1ExampleDeposit", 1_994_000)]),
        t1_sources: vec!["t1Sender".into()],
        status: Some(json!({
            "status": "SUCCESS",
            "quoteResponse": { "quoteRequest": near["quoteRequest"], "quote": quote },
            "swapDetails": near["finalStatus"]["swapDetails"],
        })),
        receipt: Some(json!({
            "status": "0x1",
            "logs": [{
                "address": value["bnb"]["token"]["address"],
                "topics": [
                    "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
                    word("7"),
                    word(&"5".repeat(40)),
                ],
                "data": word(&format!("{:x}", 14_999_000_000_000_000_000_u64)),
            }],
        })),
    };
    (value, evidence)
}

#[test]
fn a_complete_exit_passes() {
    let (value, evidence) = invented();
    let dossier = dossier::parse(&value).unwrap();
    let report = checks::run(&value, &dossier, &evidence);
    assert_eq!(report.verdict, Verdict::Pass, "{report}");
    assert_eq!(status(&report, Id::H1), Status::Pass);
}

#[test]
fn n1_and_b1_check_the_swap_and_the_payout() {
    let (value, evidence) = invented();
    let dossier = dossier::parse(&value).unwrap();
    let failed = |evidence: &Evidence| checks::run(&value, &dossier, evidence).failed;

    let status_fields = [
        ("status", json!("REFUNDED")),
        ("swapDetails.originChainTxHashes", json!([])),
        ("swapDetails.destinationChainTxHashes", json!([])),
        ("quoteResponse.quote.depositAddress", json!("t1Other")),
        ("quoteResponse.quote.amountIn", json!("1")),
        ("quoteResponse.quote.amountOut", json!("1")),
        ("quoteResponse.quoteRequest.recipient", json!("0x0")),
        ("quoteResponse.quoteRequest.destinationAsset", json!("x")),
        ("quoteResponse.quoteRequest.slippageTolerance", json!(9_999)),
        ("quoteResponse", Value::Null),
    ];
    for (field, new) in status_fields {
        let mut evidence = evidence.clone();
        set(evidence.status.as_mut().unwrap(), field, new);
        assert_eq!(failed(&evidence), [Id::N1], "{field}");
    }

    let amount = |amount: u128| json!(format!("0x{amount:064x}"));
    let quoted = 15_000_000_000_000_000_000_u128;
    let payout = |pointer: &str, new: Value, fails: &[Id]| {
        let mut evidence = evidence.clone();
        *evidence
            .receipt
            .as_mut()
            .unwrap()
            .pointer_mut(pointer)
            .unwrap() = new;
        assert_eq!(failed(&evidence), fails, "{pointer}");
    };
    payout("/status", json!("0x0"), &[Id::B1]);
    payout("/logs", json!([]), &[Id::B1]);
    payout("/logs/0/address", json!("0x0"), &[Id::B1]);
    payout("/logs/0/topics/0", json!("0x0"), &[Id::B1]);
    payout("/logs/0/topics/2", json!("0x0"), &[Id::B1]);
    // The slippage tolerance is 1%.
    payout("/logs/0/data", amount(quoted / 100 * 99), &[]);
    payout("/logs/0/data", amount(quoted / 100 * 99 - 1), &[Id::B1]);
    payout("/logs/0/data", amount(quoted / 100 * 101 + 1), &[Id::B1]);
    payout(
        "/logs/0/data",
        json!(format!("0x{}", "f".repeat(64))),
        &[Id::B1],
    );

    let unknown = Evidence {
        status: None,
        receipt: None,
        ..evidence.clone()
    };
    assert_eq!(failed(&unknown), [Id::N1, Id::B1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn live_testnet_gives_the_same_results() {
    if std::env::var("ZECEXIT_LIVE_TESTS").as_deref() != Ok("1") {
        eprintln!("skipped: set ZECEXIT_LIVE_TESTS=1 to run against testnet");
        return;
    }
    let endpoints = Endpoints {
        lightwalletd: std::env::var("LIGHTWALLETD_URL").ok(),
        bsc_rpc: String::new(),
        oneclick: String::new(),
    };
    let work_dir = tempfile::tempdir().unwrap();

    // The recorded evidence is what testnet says.
    let value = phase_2a();
    let runtime = tokio::runtime::Handle::current();
    let (dossier, live_endpoints) = (dossier::parse(&value).unwrap(), endpoints.clone());
    let dir = work_dir.path().to_path_buf();
    let mut live = tokio::task::spawn_blocking(move || {
        runtime.block_on(evidence::collect(&dossier, &live_endpoints, &dir))
    })
    .await
    .unwrap()
    .unwrap();
    live.account.as_mut().unwrap().tip = RECORDED_TIP;
    assert_eq!(live, recorded(&value));

    let other = std::env::var("ZECEXIT_TEST_OTHER_UFVK").unwrap_or_else(|_| OTHER_UFVK.into());
    let cases = cases(&other);
    for batch in cases.chunks(4) {
        let runs: Vec<_> = batch
            .iter()
            .map(|case| {
                let text = case.dossier().to_string();
                let run = crate::verify(text, endpoints.clone(), work_dir.path().into());
                (case, tokio::spawn(run))
            })
            .collect();
        for (case, run) in runs {
            let report = run
                .await
                .unwrap()
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            println!(
                "| {} | {:?} | {:?} |",
                case.name, report.verdict, report.failed
            );
            case.check(&report);
            if case.changes.is_empty() {
                assert_statuses_of_the_simulated_exit(&report);
            }
        }
    }
}
