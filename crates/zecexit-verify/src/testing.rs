//! Shared test data.

use serde_json::Value;

pub fn sample() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/dossier-v1-sample.json")).unwrap()
}

/// The dossier of the simulated exit of Phase 2A.
pub fn phase_2a() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/phase2a-simulated.dossier.json"
    ))
    .unwrap()
}

/// Sets a field given by a path like `zcash.t1.txid`.
pub fn set(value: &mut Value, path: &str, new: Value) {
    let mut target = value;
    for key in path.split('.') {
        target = &mut target[key];
    }
    *target = new;
}
