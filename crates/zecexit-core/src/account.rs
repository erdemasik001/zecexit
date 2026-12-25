//! The Exit Account: a wallet with its own seed, used for a single exit.

use std::{convert::Infallible, fmt::Display};

use uuid::Uuid;
use zcash_client_backend::{
    data_api::{
        Account, AccountBirthday, CoinbaseFilter, MaxSpendMode, WalletRead, WalletWrite,
        wallet::{
            ConfirmationsPolicy, SpendingKeys, create_proposed_transactions,
            input_selection::{GreedyInputSelector, LockedInputPolicy},
            propose_send_max_transfer, propose_shielding_to_pool,
            propose_standard_transfer_to_address,
        },
    },
    fees::StandardFeeRule,
    proposal::{MaxTransactionSize, Proposal},
    wallet::OvkPolicy,
};
use zcash_client_sqlite::{ReceivedNoteId, util::SystemClock};
use zcash_keys::address::Address;
use zcash_proofs::prover::LocalTxProver;
use zcash_protocol::{ShieldedPool, TxId, value::Zatoshis};

use rand::{rand_core::UnwrapErr, rngs::SysRng};

use crate::{
    Balance, Config, Error, HistoryEntry, Meta, Result, SyncProgress, keys, lightwalletd,
    store::{Kind, Store},
    wallet::{self, Db, Wallet},
};

/// The only shielded pool that accepts deposits (Orchard closed at NU6.3, Sapling at NU8).
const POOL: ShieldedPool = ShieldedPool::Ironwood;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Zatoshis(u64),
    /// The whole shielded balance minus the fee. Fails while any of it is unconfirmed, so that
    /// nothing is left behind unnoticed.
    Max,
}

#[derive(Clone, Debug)]
pub struct ExitAccount(Wallet);

impl ExitAccount {
    /// Creates an account with a new seed. Its birthday is the current chain tip.
    pub async fn create(config: &Config) -> Result<Self> {
        let mut client = lightwalletd::connect(config).await?;
        let height = lightwalletd::tip_height(&mut client).await?;
        let birthday = lightwalletd::birthday(&mut client, height, None).await?;
        Self::init(config, height, &birthday)
    }

    pub(crate) fn init(config: &Config, height: u32, birthday: &AccountBirthday) -> Result<Self> {
        let id = Uuid::new_v4();
        let store = Store::create(config, Kind::Exit, id)?;
        let mnemonic = keys::generate_mnemonic();
        store.write_seed(&mnemonic)?;
        let seed = keys::seed(&mnemonic)?;
        let mut db = wallet::init_db(config, &store)?;
        let (_, usk) = db.create_account("exit", &seed, birthday, None)?;

        let meta = Meta {
            id,
            network: config.network,
            birthday: height,
            addresses: keys::addresses(config.network, &usk.to_unified_full_viewing_key())?,
            created_at: wallet::now_rfc3339()?,
        };
        store.write_meta(&meta)?;
        Ok(Self(Wallet {
            config: config.clone(),
            store,
            meta,
        }))
    }

    pub fn open(config: &Config, id: Uuid) -> Result<Self> {
        Wallet::open(config, Kind::Exit, id).map(Self)
    }

    pub fn meta(&self) -> &Meta {
        &self.0.meta
    }

    /// The unified full viewing key. Whoever has it sees all past and future activity of this
    /// account, but cannot spend.
    pub fn ufvk(&self) -> Result<String> {
        let db = self.0.db()?;
        let account = db
            .get_account(wallet::account_id(&db)?)?
            .ok_or(Error::NotFound(self.0.meta.id))?;
        let ufvk = account
            .ufvk()
            .ok_or_else(|| Error::Wallet("the account has no full viewing key".into()))?;
        ufvk.encode(&self.0.params()).map_err(Error::wallet)
    }

    pub async fn sync(&self) -> Result<SyncProgress> {
        self.0.sync().await
    }

    pub fn progress(&self) -> Result<SyncProgress> {
        self.0.progress()
    }

    /// `None` until the first sync.
    pub fn balance(&self) -> Result<Option<Balance>> {
        self.0.balance()
    }

    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        self.0.history()
    }

    /// T2: moves everything at the account's transparent address into one Ironwood note of the
    /// same account. Returns the txid.
    pub async fn shield(&self) -> Result<String> {
        let _lock = self.0.store.lock()?;
        let from =
            keys::decode_transparent(self.0.config.network, &self.0.meta.addresses.transparent)?;
        self.create_and_broadcast(|db| {
            let account = wallet::account_id(db)?;
            Ok(propose_shielding_to_pool::<_, _, _, Infallible>(
                db,
                &self.0.params(),
                &GreedyInputSelector::new(),
                &StandardFeeRule::Zip317,
                Zatoshis::ZERO,
                &[from.into()],
                account,
                POOL,
                MaxSpendMode::MaxSpendable,
                ConfirmationsPolicy::default(),
                CoinbaseFilter::AllTransparentOutputs,
                MaxTransactionSize::ZIP_273_DEFAULT,
                None,
            )?)
        })
        .await
    }

    /// T3: pays a transparent address from the shielded balance. Returns the txid.
    pub async fn send_transparent(&self, to: &str, amount: Amount) -> Result<String> {
        let _lock = self.0.store.lock()?;
        let params = self.0.params();
        let to = Address::from(keys::decode_transparent(self.0.config.network, to)?);
        match amount {
            Amount::Max => {
                self.create_and_broadcast(|db| self.propose_max(db, &to))
                    .await
            }
            Amount::Zatoshis(value) => {
                let value = Zatoshis::from_u64(value)
                    .ok()
                    .filter(|value| *value > Zatoshis::ZERO)
                    .ok_or_else(|| Error::InvalidInput(format!("invalid amount: {value}")))?;
                self.create_and_broadcast(|db| {
                    let account = wallet::account_id(db)?;
                    Ok(propose_standard_transfer_to_address::<_, _, Infallible>(
                        db,
                        &params,
                        StandardFeeRule::Zip317,
                        account,
                        ConfirmationsPolicy::default(),
                        &to,
                        value,
                        None,
                        None,
                        POOL,
                        MaxTransactionSize::ZIP_273_DEFAULT,
                        None,
                        None,
                    )?)
                })
                .await
            }
        }
    }

    /// The amount that sending `Amount::Max` to a transparent address would deliver: the shielded
    /// balance minus the fee. `None` before the first sync, while any of the balance is
    /// unconfirmed, and when the balance does not cover the fee. Creates no transaction.
    pub fn max_sendable(&self) -> Result<Option<u64>> {
        match self.0.balance()? {
            Some(balance) if balance.shielded_pending == 0 && balance.shielded_spendable > 0 => {}
            _ => return Ok(None),
        }
        // The fee is the same for every transparent recipient, so any address will do.
        let to = Address::from(keys::decode_transparent(
            self.0.config.network,
            &self.0.meta.addresses.transparent,
        )?);
        let proposal = match self.propose_max(&mut self.0.db()?, &to) {
            Ok(proposal) => proposal,
            Err(Error::InsufficientFunds { .. } | Error::SyncRequired) => return Ok(None),
            Err(e) => return Err(e),
        };
        let total = proposal
            .steps()
            .head
            .transaction_request()
            .total()
            .map_err(Error::wallet)?;
        Ok(total.map(Zatoshis::into_u64))
    }

    fn propose_max(
        &self,
        db: &mut Db,
        to: &Address,
    ) -> Result<Proposal<StandardFeeRule, ReceivedNoteId>> {
        let account = wallet::account_id(db)?;
        let params = self.0.params();
        Ok(propose_send_max_transfer::<_, _, _, Infallible>(
            db,
            &params,
            account,
            &[POOL],
            &StandardFeeRule::Zip317,
            to.to_zcash_address(&params),
            None,
            MaxSpendMode::Everything,
            ConfirmationsPolicy::default(),
            &LockedInputPolicy::Exclude,
            MaxTransactionSize::ZIP_273_DEFAULT,
            None,
        )?)
    }

    /// Builds the proposed transaction, stores it in the wallet database, then sends it once.
    ///
    /// The database marks the spent inputs as soon as the transaction is stored, so repeating a
    /// call after a failure cannot spend them a second time before the transaction expires.
    async fn create_and_broadcast<N: Display>(
        &self,
        propose: impl FnOnce(&mut Db) -> Result<Proposal<StandardFeeRule, N>>,
    ) -> Result<String> {
        // Connect first: if the server is unreachable, nothing has been created yet.
        let mut client = lightwalletd::connect(&self.0.config).await?;
        let mut db = self.0.db()?;
        let proposal = propose(&mut db)?;
        if proposal.steps().len() != 1 {
            return Err(Error::Wallet("expected a single transaction".into()));
        }
        let txid = self.build(&mut db, &proposal)?;
        lightwalletd::broadcast(&mut client, &db, txid).await?;
        Ok(txid.to_string())
    }

    fn build<N: Display>(
        &self,
        db: &mut Db,
        proposal: &Proposal<StandardFeeRule, N>,
    ) -> Result<TxId> {
        let seed = keys::seed(&self.0.store.read_seed()?)?;
        let usk = keys::spending_key(self.0.config.network, &seed)?;
        let prover = LocalTxProver::bundled();
        let txids = create_proposed_transactions::<_, _, Infallible, _, Infallible, _>(
            db,
            &self.0.params(),
            &SystemClock,
            &mut UnwrapErr(SysRng),
            &prover,
            &prover,
            &SpendingKeys::from_unified_spending_key(usk),
            OvkPolicy::Sender,
            proposal,
            None,
        )?;
        Ok(txids.head)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use zcash_client_backend::data_api::chain::ChainState;
    use zcash_primitives::block::BlockHash;
    use zcash_protocol::consensus::BlockHeight;

    use super::*;
    use crate::Network;

    pub(crate) const BIRTHDAY: u32 = 4_780_000;

    pub(crate) fn offline_config(data_dir: &Path) -> Config {
        Config {
            network: Network::Test,
            // Nothing listens here, so a test that needs the network fails.
            lightwalletd_url: "http://127.0.0.1:1".into(),
            data_dir: data_dir.into(),
        }
    }

    pub(crate) fn offline_birthday() -> AccountBirthday {
        let prior = ChainState::empty(BlockHeight::from_u32(BIRTHDAY - 1), BlockHash([0; 32]));
        AccountBirthday::from_parts(prior, None)
    }

    #[test]
    fn new_account_watches_its_transparent_address() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let created = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let account = ExitAccount::open(&config, created.meta().id).unwrap();
        assert_eq!(account.meta(), created.meta());
        assert_eq!(account.meta().birthday, BIRTHDAY);

        let db = account.0.db().unwrap();
        let watched = db
            .get_transparent_receivers(wallet::account_id(&db).unwrap(), true, true)
            .unwrap();
        let address =
            keys::decode_transparent(Network::Test, &account.meta().addresses.transparent).unwrap();
        assert!(watched.contains_key(&address.into()));

        assert_eq!(account.balance().unwrap(), None);
        assert_eq!(account.max_sendable().unwrap(), None);
        assert!(!account.progress().unwrap().is_synced());
        assert!(account.history().unwrap().is_empty());
    }

    #[test]
    fn accounts_do_not_share_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let a = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let b = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        assert_ne!(a.ufvk().unwrap(), b.ufvk().unwrap());
        assert_ne!(a.meta().addresses, b.meta().addresses);
    }

    #[tokio::test]
    async fn nothing_is_created_when_the_server_is_unreachable() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let account = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        assert!(matches!(
            account.shield().await,
            Err(Error::Lightwalletd(_))
        ));
        assert!(account.history().unwrap().is_empty());
    }

    #[tokio::test]
    async fn refuses_a_shielded_recipient() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let account = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let unified = account.meta().addresses.unified.clone();
        assert!(matches!(
            account.send_transparent(&unified, Amount::Max).await,
            Err(Error::InvalidInput(_))
        ));
    }
}
