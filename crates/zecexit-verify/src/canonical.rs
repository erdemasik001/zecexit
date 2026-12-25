//! Canonical JSON (RFC 8785) and the dossier hashes. The same as `packages/dossier`; both are
//! tested against `fixtures/dossier-v1-sample.json`.

use serde_json::{Number, Value};
use sha2::{Digest, Sha256};

pub fn canonicalize(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

/// SHA-256 of the canonical form, as lowercase hex.
pub fn hash(value: &Value) -> String {
    hex::encode(Sha256::digest(canonicalize(value)))
}

/// The hash of everything except the attestation.
pub fn dossier_hash(dossier: &Value) -> String {
    hash(&hash_view(dossier))
}

/// The hash of what is known before the deposit.
pub fn pre_hash(dossier: &Value) -> String {
    let mut view = hash_view(dossier);
    view["zcash"]["t3"] = Value::Null;
    view["near"]["finalStatus"] = Value::Null;
    view["near"]["statusHistory"] = Value::Null;
    view["bnb"] = Value::Null;
    hash(&view)
}

fn hash_view(dossier: &Value) -> Value {
    let mut view = dossier.clone();
    if let Some(object) = view.as_object_mut() {
        object.remove("attestation");
    }
    view
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number(n)),
        // serde_json escapes exactly what RFC 8785 asks for.
        Value::String(_) => out.push_str(&value.to_string()),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Value::Object(object) => {
            let mut members: Vec<_> = object.iter().collect();
            members.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, (key, member)) in members.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(&Value::String(key.clone()), out);
                out.push(':');
                write(member, out);
            }
            out.push('}');
        }
    }
}

/// Formats a number like ECMAScript's `Number::toString`, which RFC 8785 prescribes.
fn number(n: &Number) -> String {
    // JSON numbers are doubles there, so large integers lose precision here as well.
    let x = n.as_f64().unwrap_or(f64::NAN);
    if x == 0.0 {
        return "0".into();
    }
    // Rust prints the shortest digits that round-trip, like ECMAScript: "-1.234e-7".
    let scientific = format!("{:e}", x.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits = mantissa.replace('.', "");
    let len = digits.len() as i32;
    // The decimal point comes after this many digits.
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let zeros = |count: i32| "0".repeat(count as usize);
    let sign = if x < 0.0 { "-" } else { "" };
    let body = if len <= point && point <= 21 {
        format!("{digits}{}", zeros(point - len))
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(point as usize);
        format!("{whole}.{fraction}")
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", zeros(-point))
    } else {
        let exponent = point - 1;
        let plus = if exponent > 0 { "+" } else { "" };
        format!("{mantissa}e{plus}{exponent}")
    };
    format!("{sign}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::sample;

    #[test]
    fn matches_the_shared_vectors() {
        for vector in sample()["canonical"].as_array().unwrap() {
            let input: Value = serde_json::from_str(vector["input"].as_str().unwrap()).unwrap();
            assert_eq!(canonicalize(&input), vector["output"].as_str().unwrap());
            assert_eq!(hash(&input), vector["sha256"].as_str().unwrap());
        }
    }

    #[test]
    fn hashes_match_the_shared_sample() {
        let sample = sample();
        assert_eq!(dossier_hash(&sample["dossier"]), sample["dossierHash"]);
        assert_eq!(pre_hash(&sample["dossier"]), sample["preHash"]);
    }
}
