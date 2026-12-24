//! On-disk layout and file permissions.
//!
//! ```text
//! ~/.zecexit/<network>/<account_id>/          Exit Account: seed, wallet.db, meta.json, lock
//! ~/.zecexit/<network>/viewonly/<id>/         view-only import: wallet.db, meta.json, lock
//! ```

use std::{
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Config, Error, Network, Result};

const SEED_FILE: &str = "seed";
const DB_FILE: &str = "wallet.db";
const META_FILE: &str = "meta.json";
const LOCK_FILE: &str = "lock";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addresses {
    pub unified: String,
    pub transparent: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub id: Uuid,
    pub network: Network,
    pub birthday: u32,
    pub addresses: Addresses,
    /// RFC 3339, UTC.
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Exit,
    ViewOnly,
}

/// The directory of one account.
#[derive(Clone, Debug)]
pub(crate) struct Store {
    dir: PathBuf,
}

impl Store {
    fn at(config: &Config, kind: Kind, id: Uuid) -> Self {
        let mut dir = config.data_dir.join(config.network.as_str());
        if kind == Kind::ViewOnly {
            dir.push("viewonly");
        }
        dir.push(id.to_string());
        Self { dir }
    }

    /// Creates a new, empty account directory with an empty database file.
    pub(crate) fn create(config: &Config, kind: Kind, id: Uuid) -> Result<Self> {
        let store = Self::at(config, kind, id);
        create_private_dir(&store.dir)?;
        // SQLite gives its journal files the permissions of the database file.
        create_private_file(&store.db_path(), b"")?;
        Ok(store)
    }

    /// Opens an account directory. An account exists once its `meta.json` does.
    pub(crate) fn open(config: &Config, kind: Kind, id: Uuid) -> Result<(Self, Meta)> {
        let store = Self::at(config, kind, id);
        let json = match fs::read(store.dir.join(META_FILE)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NotFound(id)),
            result => result?,
        };
        let meta: Meta = serde_json::from_slice(&json)
            .map_err(|e| Error::Storage(format!("{META_FILE}: {e}")))?;
        if meta.id != id || meta.network != config.network {
            return Err(Error::Storage(format!(
                "{META_FILE} is for another account"
            )));
        }
        Ok((store, meta))
    }

    pub(crate) fn db_path(&self) -> PathBuf {
        self.dir.join(DB_FILE)
    }

    pub(crate) fn write_seed(&self, mnemonic: &SecretString) -> Result<()> {
        create_private_file(
            &self.dir.join(SEED_FILE),
            mnemonic.expose_secret().as_bytes(),
        )
    }

    pub(crate) fn read_seed(&self) -> Result<SecretString> {
        Ok(SecretString::new(fs::read_to_string(
            self.dir.join(SEED_FILE),
        )?))
    }

    /// Writes `meta.json`, which completes the creation of the account.
    pub(crate) fn write_meta(&self, meta: &Meta) -> Result<()> {
        let json = serde_json::to_vec_pretty(meta).map_err(|e| Error::Storage(e.to_string()))?;
        create_private_file(&self.dir.join(META_FILE), &json)
    }

    /// Takes the account's exclusive lock until the returned file is dropped. It keeps the
    /// service and the CLI from syncing or spending from the same account at the same time.
    pub(crate) fn lock(&self) -> Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.dir.join(LOCK_FILE))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(Error::Busy),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

fn create_private_dir(path: &Path) -> Result<()> {
    Ok(DirBuilder::new().recursive(true).mode(0o700).create(path)?)
}

/// Creates a file that only its owner can read. Fails if the file exists.
fn create_private_file(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn config(dir: &Path) -> Config {
        Config {
            network: Network::Test,
            lightwalletd_url: String::new(),
            data_dir: dir.join("zecexit"),
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn files_are_private() {
        let tmp = tempfile::tempdir().unwrap();
        let config = config(tmp.path());
        let store = Store::create(&config, Kind::Exit, Uuid::new_v4()).unwrap();
        store
            .write_seed(&SecretString::new("secret".into()))
            .unwrap();
        let _lock = store.lock().unwrap();

        assert_eq!(mode(&config.data_dir), 0o700);
        assert_eq!(mode(&store.dir), 0o700);
        for file in [SEED_FILE, DB_FILE, LOCK_FILE] {
            assert_eq!(mode(&store.dir.join(file)), 0o600, "{file}");
        }
        // A seed is never overwritten.
        assert!(
            store
                .write_seed(&SecretString::new("other".into()))
                .is_err()
        );
    }

    #[test]
    fn unfinished_accounts_do_not_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let config = config(tmp.path());
        let id = Uuid::new_v4();
        Store::create(&config, Kind::Exit, id).unwrap();
        assert!(matches!(
            Store::open(&config, Kind::Exit, id),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn only_one_holder_of_the_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::create(&config(tmp.path()), Kind::Exit, Uuid::new_v4()).unwrap();
        let lock = store.lock().unwrap();
        assert!(matches!(store.lock(), Err(Error::Busy)));
        drop(lock);
        assert!(store.lock().is_ok());
    }
}
