//! The result of a verification.

use std::fmt;

use serde::Serialize;
use serde_json::Value;
use zecexit_core::Network;

use crate::dossier::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    Pass,
    Fail,
    /// The dossier is of a simulated exit, so there is nothing real to check.
    Simulated,
    /// For the reader to judge. Never counts against the dossier.
    Info,
    /// Not run, because an earlier check failed.
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Id {
    H1,
    S1,
    Z1,
    Z2,
    Z3,
    Z4,
    Z5,
    Z6,
    N1,
    B1,
}

impl Id {
    fn name(self) -> &'static str {
        match self {
            Id::H1 => "hash",
            Id::S1 => "schema",
            Id::Z1 => "view-only sync",
            Id::Z2 => "receipt",
            Id::Z3 => "spend",
            Id::Z4 => "deposit output",
            Id::Z5 => "transparent link",
            Id::Z6 => "source",
            Id::N1 => "1Click status",
            Id::B1 => "BSC payout",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub id: Id,
    pub name: &'static str,
    pub status: Status,
    /// One line for people.
    pub reason: String,
    /// The values behind the reason, for programs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl Check {
    pub fn new(id: Id, status: Status, reason: impl Into<String>) -> Self {
        Self {
            id,
            name: id.name(),
            status,
            reason: reason.into(),
            data: None,
        }
    }

    /// PASS with the reason in `Ok`, or FAIL with the one in `Err`.
    pub fn from_result(id: Id, result: Result<String, String>) -> Self {
        match result {
            Ok(reason) => Self::new(id, Status::Pass, reason),
            Err(reason) => Self::new(id, Status::Fail, reason),
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Pass,
    Simulated,
    Fail,
}

impl Verdict {
    pub fn of(checks: &[Check]) -> Self {
        let any = |status| checks.iter().any(|check| check.status == status);
        // A skipped check always follows a failed one. It is tested here as well so that a check
        // that did not run can never lead to a PASS.
        if any(Status::Fail) || any(Status::Skipped) {
            Verdict::Fail
        } else if any(Status::Simulated) {
            Verdict::Simulated
        } else {
            Verdict::Pass
        }
    }

    pub fn exit_code(self) -> u8 {
        match self {
            Verdict::Pass => 0,
            Verdict::Fail => 1,
            Verdict::Simulated => 2,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub verdict: Verdict,
    /// The ids of the failed checks.
    pub failed: Vec<Id>,
    pub dossier_id: Option<String>,
    pub network: Option<Network>,
    pub mode: Option<Mode>,
    pub simulated: Option<bool>,
    pub dossier_hash: Option<String>,
    pub pre_hash: Option<String>,
    pub verifier: &'static str,
    pub checks: Vec<Check>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = match self.verdict {
            Verdict::Pass => "PASS",
            Verdict::Simulated => "SIMULATED (not a real exit)",
            Verdict::Fail => "FAIL",
        };
        write!(f, "{verdict}")?;
        for id in &self.failed {
            write!(f, " {id:?}")?;
        }
        writeln!(f)?;
        if let Some(mode) = self.mode {
            writeln!(f, "mode         {}", format!("{mode:?}").to_lowercase())?;
        }
        for (label, hash) in [
            ("dossierHash", &self.dossier_hash),
            ("preHash", &self.pre_hash),
        ] {
            writeln!(f, "{label:<12} {}", hash.as_deref().unwrap_or("-"))?;
        }
        for check in &self.checks {
            let status = format!("{:?}", check.status).to_uppercase();
            // The reasons can quote the dossier, so control characters are escaped.
            let reason: String = check
                .reason
                .chars()
                .flat_map(|c| {
                    let escaped = c.is_control().then(|| c.escape_default());
                    let plain = (!c.is_control()).then_some(c);
                    escaped.into_iter().flatten().chain(plain)
                })
                .collect();
            write!(
                f,
                "\n{:?}  {status:<9}  {:<16}  {reason}",
                check.id, check.name
            )?;
        }
        Ok(())
    }
}
