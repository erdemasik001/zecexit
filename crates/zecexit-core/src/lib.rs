//! Exit Account wallet: one seed per account, light-client sync, shielding, deshielding, and the
//! view-only import that the dossier verifier builds on.
//!
//! This crate knows nothing about HTTP. Its async functions hold a SQLite connection across
//! await points and do heavy proving work, so callers should run them on a blocking thread.

mod account;
mod chain;
mod config;
mod error;
mod keys;
mod lightwalletd;
mod store;
mod view_only;
mod wallet;

pub use account::{Amount, ExitAccount};
pub use chain::{Chain, OutPoint, TransparentOutput, TransparentTx};
pub use config::{Config, Network};
pub use error::{Error, Result};
pub use store::{Addresses, Meta};
pub use view_only::{NoteRecord, ViewOnlyAccount, addresses_of};
pub use wallet::{Balance, HistoryEntry, SyncProgress, TxKind};

/// Version of this library, shown by the binaries that use it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Height of the current chain tip, after checking that the server is on the configured network.
pub async fn chain_tip(config: &Config) -> Result<u32> {
    let mut client = lightwalletd::connect(config).await?;
    lightwalletd::tip_height(&mut client).await
}
