//! What Exit Accounts and view-only accounts share: the wallet database and syncing it.

use std::{
    collections::BTreeMap,
    convert::Infallible,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rand::{rand_core::UnwrapErr, rngs::SysRng};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;
use zcash_client_backend::{
    data_api::{
        WalletRead,
        chain::{BlockCache, BlockSource, error::Error as ChainError},
        scanning::ScanRange,
        wallet::ConfirmationsPolicy,
    },
    proto::compact_formats::CompactBlock,
    sync,
};
use zcash_client_sqlite::{AccountUuid, WalletDb, util::SystemClock, wallet::init::init_wallet_db};
use zcash_protocol::{
    TxId,
    consensus::{BlockHeight, Network as Params},
};

use crate::{
    Config, Error, Meta, Result, lightwalletd,
    store::{Kind, Store},
};

pub(crate) type Db = WalletDb<Connection, Params, SystemClock, UnwrapErr<SysRng>>;

/// Blocks downloaded and scanned at a time. Progress is visible after each batch.
const BATCH_SIZE: u32 = 1_000;

/// One pass normally reaches the tip. A pass can uncover more ranges to scan, for example around
/// a note it found, so sync repeats a bounded number of times.
const MAX_SYNC_PASSES: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SyncProgress {
    /// All blocks from the birthday up to this height have been scanned.
    pub scanned_height: Option<u32>,
    /// The chain tip as of the last sync.
    pub tip_height: Option<u32>,
}

impl SyncProgress {
    pub fn is_synced(&self) -> bool {
        self.tip_height.is_some() && self.scanned_height == self.tip_height
    }
}

/// Balances in zatoshis, under the default ZIP 315 policy: 3 confirmations for our own change,
/// 10 for everything else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Balance {
    pub transparent: u64,
    pub shielded_spendable: u64,
    /// Received or change value that is still waiting for confirmations.
    pub shielded_pending: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TxKind {
    Receive,
    Shield,
    Send,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    pub txid: String,
    pub kind: TxKind,
    /// `None` while the transaction is unmined.
    pub mined_height: Option<u32>,
    /// The transaction was never mined and can no longer be.
    pub expired: bool,
    /// Change of the account's balance in zatoshis, including the fee.
    pub balance_delta: i64,
    pub fee: Option<u64>,
}

/// An account directory with its metadata.
#[derive(Clone, Debug)]
pub(crate) struct Wallet {
    pub(crate) config: Config,
    pub(crate) store: Store,
    pub(crate) meta: Meta,
}

impl Wallet {
    pub(crate) fn open(config: &Config, kind: Kind, id: Uuid) -> Result<Self> {
        let (store, meta) = Store::open(config, kind, id)?;
        Ok(Self {
            config: config.clone(),
            store,
            meta,
        })
    }

    pub(crate) fn params(&self) -> Params {
        self.config.network.params()
    }

    pub(crate) fn db(&self) -> Result<Db> {
        open_db(&self.config, &self.store)
    }

    /// A read-only connection for the queries that the wallet library does not offer.
    pub(crate) fn read_only_connection(&self) -> Result<Connection> {
        Ok(Connection::open_with_flags(
            self.store.db_path(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?)
    }

    /// Scans from the last scanned block, or the birthday, to the chain tip. Can be interrupted
    /// at any point and called again. `progress` can be read while it runs.
    pub(crate) async fn sync(&self) -> Result<SyncProgress> {
        let _lock = self.store.lock()?;
        let params = self.params();
        let mut db = self.db()?;
        let mut client = lightwalletd::connect(&self.config).await?;
        for _ in 0..MAX_SYNC_PASSES {
            let cache = MemoryBlockCache::default();
            sync::run(&mut client, &params, &cache, &mut db, BATCH_SIZE)
                .await
                .map_err(|e| match e {
                    sync::Error::Server(status) => status.into(),
                    e => Error::wallet(e),
                })?;
            lightwalletd::enhance(&mut client, &params, &mut db).await?;
            if db.suggest_scan_ranges()?.iter().all(ScanRange::is_empty) {
                break;
            }
        }
        progress(&db)
    }

    pub(crate) fn progress(&self) -> Result<SyncProgress> {
        progress(&self.db()?)
    }

    /// `None` until the first sync.
    pub(crate) fn balance(&self) -> Result<Option<Balance>> {
        let db = self.db()?;
        let account = account_id(&db)?;
        let summary = db.get_wallet_summary(ConfirmationsPolicy::default())?;
        Ok(summary.map(|summary| {
            summary
                .account_balances()
                .get(&account)
                .map(|balance| {
                    let pools = [
                        balance.sapling_balance(),
                        balance.orchard_balance(),
                        balance.ironwood_balance(),
                    ];
                    Balance {
                        transparent: balance.unshielded_balance().total().into_u64(),
                        shielded_spendable: pools
                            .iter()
                            .map(|pool| pool.spendable_value().into_u64())
                            .sum(),
                        shielded_pending: pools
                            .iter()
                            .map(|pool| {
                                pool.change_pending_confirmation().into_u64()
                                    + pool.value_pending_spendability().into_u64()
                            })
                            .sum(),
                    }
                })
                .unwrap_or_default()
        }))
    }

    /// Newest first; unmined transactions come before mined ones.
    pub(crate) fn history(&self) -> Result<Vec<HistoryEntry>> {
        let conn = self.read_only_connection()?;
        let mut statement = conn.prepare(
            "SELECT txid, mined_height, expired_unmined, account_balance_delta, fee_paid,
                    is_shielding
             FROM v_transactions
             ORDER BY mined_height IS NOT NULL, mined_height DESC, tx_index DESC",
        )?;
        let rows = statement.query_map([], |row| {
            let balance_delta: i64 = row.get(3)?;
            Ok(HistoryEntry {
                txid: TxId::from_bytes(row.get(0)?).to_string(),
                mined_height: row.get(1)?,
                expired: row.get::<_, Option<bool>>(2)?.unwrap_or(false),
                balance_delta,
                fee: row.get(4)?,
                kind: if row.get(5)? {
                    TxKind::Shield
                } else if balance_delta < 0 {
                    TxKind::Send
                } else {
                    TxKind::Receive
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

pub(crate) fn open_db(config: &Config, store: &Store) -> Result<Db> {
    Ok(WalletDb::for_path(
        store.db_path(),
        config.network.params(),
        SystemClock,
        UnwrapErr(SysRng),
    )?)
}

pub(crate) fn init_db(config: &Config, store: &Store) -> Result<Db> {
    let mut db = open_db(config, store)?;
    init_wallet_db(&mut db, None).map_err(|e| Error::Storage(e.to_string()))?;
    Ok(db)
}

/// Each database holds exactly one account.
pub(crate) fn account_id(db: &Db) -> Result<AccountUuid> {
    match db.get_account_ids()?[..] {
        [id] => Ok(id),
        ref ids => Err(Error::Storage(format!(
            "expected one account in the wallet database, found {}",
            ids.len()
        ))),
    }
}

pub(crate) fn now_rfc3339() -> Result<String> {
    OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .map_err(Error::wallet)?
        .format(&Rfc3339)
        .map_err(Error::wallet)
}

fn progress(db: &Db) -> Result<SyncProgress> {
    Ok(SyncProgress {
        scanned_height: db.block_fully_scanned()?.map(|b| b.block_height().into()),
        tip_height: db.chain_height()?.map(u32::from),
    })
}

/// Holds downloaded blocks until they are scanned. Exit Accounts live for a short time, so the
/// blocks of one sync fit in memory.
#[derive(Default)]
struct MemoryBlockCache(Mutex<BTreeMap<BlockHeight, CompactBlock>>);

impl MemoryBlockCache {
    fn blocks(&self) -> MutexGuard<'_, BTreeMap<BlockHeight, CompactBlock>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl BlockSource for MemoryBlockCache {
    type Error = Infallible;

    fn with_blocks<F, WalletErrT>(
        &self,
        from_height: Option<BlockHeight>,
        limit: Option<usize>,
        mut with_block: F,
    ) -> std::result::Result<(), ChainError<WalletErrT, Self::Error>>
    where
        F: FnMut(CompactBlock) -> std::result::Result<(), ChainError<WalletErrT, Self::Error>>,
    {
        let from = from_height.unwrap_or(BlockHeight::from_u32(0));
        self.blocks()
            .range(from..)
            .take(limit.unwrap_or(usize::MAX))
            .try_for_each(|(_, block)| with_block(block.clone()))
    }
}

#[async_trait::async_trait]
impl BlockCache for MemoryBlockCache {
    fn get_tip_height(
        &self,
        range: Option<&ScanRange>,
    ) -> std::result::Result<Option<BlockHeight>, Infallible> {
        Ok(self
            .blocks()
            .keys()
            .rev()
            .find(|height| range.is_none_or(|range| range.block_range().contains(height)))
            .copied())
    }

    async fn read(&self, range: &ScanRange) -> std::result::Result<Vec<CompactBlock>, Infallible> {
        Ok(self
            .blocks()
            .range(range.block_range().clone())
            .map(|(_, block)| block.clone())
            .collect())
    }

    async fn insert(&self, blocks: Vec<CompactBlock>) -> std::result::Result<(), Infallible> {
        self.blocks()
            .extend(blocks.into_iter().map(|block| (block.height(), block)));
        Ok(())
    }

    async fn delete(&self, range: ScanRange) -> std::result::Result<(), Infallible> {
        self.blocks()
            .retain(|height, _| !range.block_range().contains(height));
        Ok(())
    }
}
