use zcash_client_backend::{data_api::error::Error as BackendError, fees::ChangeError};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    InvalidInput(String),
    #[error("no such account: {0}")]
    NotFound(uuid::Uuid),
    #[error("another operation is running on this account")]
    Busy,
    #[error("the wallet is not synced far enough; run sync and try again")]
    SyncRequired,
    #[error("insufficient funds: {available} zatoshis available, {required} required")]
    InsufficientFunds { available: u64, required: u64 },
    /// The transaction was created and stored, and the server refused it.
    #[error("the server rejected transaction {txid} (code {code}): {reason}")]
    BroadcastRejected {
        txid: String,
        code: i32,
        reason: String,
    },
    /// The transaction was created and stored, but the connection failed while it was being sent.
    /// It may or may not have reached the network.
    #[error(
        "transaction {txid} was sent once but the outcome is unknown ({reason}); \
         sync and check the history before sending again"
    )]
    BroadcastUnknown { txid: String, reason: String },
    #[error("lightwalletd: {0}")]
    Lightwalletd(String),
    #[error("storage: {0}")]
    Storage(String),
    #[error("wallet: {0}")]
    Wallet(String),
}

impl Error {
    /// The transaction this error is about, if one was created.
    pub fn txid(&self) -> Option<&str> {
        match self {
            Error::BroadcastRejected { txid, .. } | Error::BroadcastUnknown { txid, .. } => {
                Some(txid)
            }
            _ => None,
        }
    }

    pub(crate) fn wallet(e: impl std::fmt::Display) -> Self {
        Error::Wallet(e.to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Storage(e.to_string())
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Storage(e.to_string())
    }
}

impl From<zcash_client_sqlite::error::SqliteClientError> for Error {
    fn from(e: zcash_client_sqlite::error::SqliteClientError) -> Self {
        Error::Wallet(e.to_string())
    }
}

impl From<tonic::Status> for Error {
    fn from(e: tonic::Status) -> Self {
        Error::Lightwalletd(e.to_string())
    }
}

/// Errors of the proposal and transaction building functions.
impl<DE, TE, SE, FE, CE, N> From<BackendError<DE, TE, SE, FE, CE, N>> for Error
where
    BackendError<DE, TE, SE, FE, CE, N>: std::fmt::Display,
{
    fn from(e: BackendError<DE, TE, SE, FE, CE, N>) -> Self {
        match e {
            BackendError::ScanRequired => Error::SyncRequired,
            BackendError::InsufficientFunds {
                available,
                required,
            }
            | BackendError::Change(ChangeError::InsufficientFunds {
                available,
                required,
            }) => Error::InsufficientFunds {
                available: available.into_u64(),
                required: required.into_u64(),
            },
            e => Error::Wallet(e.to_string()),
        }
    }
}
