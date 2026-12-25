//! View-only accounts: what a verifier can learn from a unified full viewing key alone.

use serde::Serialize;
use uuid::Uuid;
use zcash_client_backend::data_api::{AccountBirthday, AccountPurpose, WalletWrite};
use zcash_keys::keys::UnifiedFullViewingKey;
use zcash_protocol::{
    TxId,
    consensus::{NetworkUpgrade, Parameters},
};

use crate::{
    Addresses, Config, Error, Meta, Network, Result, SyncProgress, keys, lightwalletd,
    store::{Kind, Store},
    wallet::{self, Wallet},
};

/// A note that the account received in a mined transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoteRecord {
    /// The transaction that created the note.
    pub txid: String,
    /// `ironwood`, `orchard` or `sapling`.
    pub pool: String,
    pub value: u64,
    pub received_height: u32,
    /// The mined transaction that revealed this note's nullifier.
    pub spent_in_txid: Option<String>,
    /// Hex, in the byte order of the raw transaction.
    pub nullifier: String,
}

/// An account imported from a viewing key, in its own database. It holds no spending key.
#[derive(Clone, Debug)]
pub struct ViewOnlyAccount(Wallet);

impl ViewOnlyAccount {
    /// Imports a viewing key. `birthday` must not be later than the account's first transaction.
    pub async fn import(config: &Config, ufvk: &str, birthday: u32) -> Result<Self> {
        let params = config.network.params();
        let ufvk = decode_ufvk(config, ufvk)?;

        let mut client = lightwalletd::connect(config).await?;
        let tip = lightwalletd::tip_height(&mut client).await?;
        let earliest = params
            .activation_height(NetworkUpgrade::Nu6_3)
            .map_or(1, u32::from);
        // Exit Accounts did not exist before Ironwood did.
        if !(earliest..=tip).contains(&birthday) {
            return Err(Error::InvalidInput(format!(
                "birthday must be between {earliest} and {tip}, got {birthday}"
            )));
        }
        let account_birthday = lightwalletd::birthday(&mut client, birthday, Some(tip)).await?;
        Self::init(config, &ufvk, birthday, &account_birthday)
    }

    fn init(
        config: &Config,
        ufvk: &UnifiedFullViewingKey,
        birthday: u32,
        account_birthday: &AccountBirthday,
    ) -> Result<Self> {
        let addresses = keys::addresses(config.network, ufvk)?;
        let id = Uuid::new_v4();
        let store = Store::create(config, Kind::ViewOnly, id)?;
        wallet::init_db(config, &store)?.import_account_ufvk(
            "view-only",
            ufvk,
            account_birthday,
            AccountPurpose::ViewOnly,
            None,
        )?;
        let meta = Meta {
            id,
            network: config.network,
            birthday,
            addresses,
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
        Wallet::open(config, Kind::ViewOnly, id).map(Self)
    }

    pub fn meta(&self) -> &Meta {
        &self.0.meta
    }

    pub async fn sync(&self) -> Result<SyncProgress> {
        self.0.sync().await
    }

    pub fn progress(&self) -> Result<SyncProgress> {
        self.0.progress()
    }

    /// All notes received in mined transactions, oldest first, each with the mined transaction
    /// that spent it. The result is only as recent as the last sync.
    pub fn notes(&self) -> Result<Vec<NoteRecord>> {
        notes(&self.0.read_only_connection()?)
    }
}

/// The two receiving addresses of an Exit Account with this viewing key.
pub fn addresses_of(network: Network, ufvk: &str) -> Result<Addresses> {
    let ufvk = UnifiedFullViewingKey::decode(&network.params(), ufvk.trim())
        .map_err(|e| Error::InvalidInput(format!("invalid viewing key: {e}")))?;
    keys::addresses(network, &ufvk)
}

fn decode_ufvk(config: &Config, ufvk: &str) -> Result<UnifiedFullViewingKey> {
    let ufvk = UnifiedFullViewingKey::decode(&config.network.params(), ufvk.trim())
        .map_err(|e| Error::InvalidInput(format!("invalid viewing key: {e}")))?;
    // Reject keys without the components that an Exit Account has, before touching the disk.
    keys::addresses(config.network, &ufvk)?;
    Ok(ufvk)
}

fn notes(conn: &rusqlite::Connection) -> Result<Vec<NoteRecord>> {
    let select = |pool: &str| {
        // The spending transaction is joined in a subquery so that an unmined spend leaves the
        // note in the result, unspent.
        format!(
            "SELECT tx.txid, '{pool}', note.value, tx.mined_height, spend.txid, note.nf, note.id
             FROM {pool}_received_notes note
             JOIN transactions tx ON tx.id_tx = note.transaction_id
             LEFT JOIN (
                 SELECT s.{pool}_received_note_id AS note_id, t.txid
                 FROM {pool}_received_note_spends s
                 JOIN transactions t ON t.id_tx = s.transaction_id
                 WHERE t.mined_height IS NOT NULL
             ) spend ON spend.note_id = note.id
             WHERE tx.mined_height IS NOT NULL AND note.nf IS NOT NULL"
        )
    };
    let query = ["sapling", "orchard", "ironwood"]
        .map(select)
        .join(" UNION ALL ")
        + " ORDER BY 4, 7";
    let mut statement = conn.prepare(&query)?;
    let rows = statement.query_map([], |row| {
        Ok(NoteRecord {
            txid: TxId::from_bytes(row.get(0)?).to_string(),
            pool: row.get(1)?,
            value: row.get(2)?,
            received_height: row.get(3)?,
            spent_in_txid: row
                .get::<_, Option<[u8; 32]>>(4)?
                .map(|txid| TxId::from_bytes(txid).to_string()),
            nullifier: hex::encode(row.get::<_, [u8; 32]>(5)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use rusqlite::params;

    use super::*;
    use crate::{
        ExitAccount,
        account::tests::{BIRTHDAY, offline_birthday, offline_config},
    };

    fn import(config: &Config, ufvk: &str) -> ViewOnlyAccount {
        let ufvk = decode_ufvk(config, ufvk).unwrap();
        ViewOnlyAccount::init(config, &ufvk, BIRTHDAY, &offline_birthday()).unwrap()
    }

    #[test]
    fn import_derives_the_same_addresses_in_a_separate_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let exit = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let view = import(&config, &exit.ufvk().unwrap());

        assert_eq!(view.meta().addresses, exit.meta().addresses);
        let dir = tmp
            .path()
            .join("test/viewonly")
            .join(view.meta().id.to_string());
        assert!(dir.join("wallet.db").exists());
        assert!(!dir.join("seed").exists());
        assert!(matches!(
            ExitAccount::open(&config, view.meta().id),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn rejects_keys_of_the_other_network() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = offline_config(tmp.path());
        let exit = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let ufvk = exit.ufvk().unwrap();
        config.network = Network::Main;
        assert!(decode_ufvk(&config, &ufvk).is_err());
        assert!(decode_ufvk(&config, "uview1nonsense").is_err());
    }

    /// Checks the query alone, on rows written by hand. That scanning really fills these tables
    /// from the chain is shown by the testnet run recorded in STATUS.md.
    #[test]
    fn notes_report_only_mined_spends() {
        let tmp = tempfile::tempdir().unwrap();
        let config = offline_config(tmp.path());
        let exit = ExitAccount::init(&config, BIRTHDAY, &offline_birthday()).unwrap();
        let view = import(&config, &exit.ufvk().unwrap());
        assert!(view.notes().unwrap().is_empty());

        let conn = rusqlite::Connection::open(view.0.store.db_path()).unwrap();
        let account: i64 = conn
            .query_row("SELECT id FROM accounts", [], |row| row.get(0))
            .unwrap();
        let tx = |id: u8, height: Option<u32>| {
            conn.execute(
                "INSERT INTO transactions (id_tx, txid, mined_height, min_observed_height)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, [id; 32], height, BIRTHDAY],
            )
            .unwrap();
        };
        let note = |id: u8, received_in: u8| {
            conn.execute(
                "INSERT INTO ironwood_received_notes
                 (id, transaction_id, action_index, account_id, diversifier, value, rho, rseed,
                  nf, is_change, note_version)
                 VALUES (?1, ?2, ?1, ?3, x'', 100, x'', x'', ?4, 0, 3)",
                params![id, received_in, account, [0xa0 + id; 32]],
            )
            .unwrap();
        };
        let spend = |note: u8, tx: u8| {
            conn.execute(
                "INSERT INTO ironwood_received_note_spends VALUES (?1, ?2)",
                params![note, tx],
            )
            .unwrap();
        };
        tx(1, Some(BIRTHDAY + 1));
        tx(2, Some(BIRTHDAY + 2));
        tx(3, None);
        note(1, 1); // spent in a mined transaction, after an attempt that was never mined
        spend(1, 3);
        spend(1, 2);
        note(2, 1); // spent only in an unmined transaction
        spend(2, 3);
        note(3, 3); // received in an unmined transaction

        let notes = view.notes().unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].txid, "01".repeat(32));
        assert_eq!(notes[0].pool, "ironwood");
        assert_eq!(notes[0].received_height, BIRTHDAY + 1);
        assert_eq!(notes[0].nullifier, "a1".repeat(32));
        assert_eq!(notes[0].spent_in_txid, Some("02".repeat(32)));
        assert_eq!(notes[1].nullifier, "a2".repeat(32));
        assert_eq!(notes[1].spent_in_txid, None);
    }
}
