//! The bearer token that callers must present.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use rand::{TryRng, rngs::SysRng};
use subtle::ConstantTimeEq;

pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("service.token")
}

/// Reads the token, or generates it on first start.
pub(crate) fn load_or_create(data_dir: &Path) -> io::Result<String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(data_dir)?;
    let path = path(data_dir);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(mut file) => {
            let mut bytes = [0; 32];
            SysRng
                .try_fill_bytes(&mut bytes)
                .map_err(io::Error::other)?;
            let token = hex::encode(bytes);
            file.write_all(token.as_bytes())?;
            Ok(token)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let token = fs::read_to_string(&path)?.trim().to_string();
            if token.len() != 64 {
                return Err(io::Error::other(format!(
                    "{} is damaged; delete it and start again",
                    path.display()
                )));
            }
            Ok(token)
        }
        Err(e) => Err(e),
    }
}

/// Checks an `Authorization` header value in constant time.
pub(crate) fn matches(token: &str, header: Option<&[u8]>) -> bool {
    header
        .and_then(|value| value.strip_prefix(b"Bearer "))
        .is_some_and(|presented| presented.ct_eq(token.as_bytes()).into())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn token_is_private_and_stable() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("zecexit");
        let token = load_or_create(&dir).unwrap();
        assert_eq!(token.len(), 64);
        assert_eq!(load_or_create(&dir).unwrap(), token);
        let mode = fs::metadata(path(&dir)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_empty_token_file_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(path(tmp.path()), "").unwrap();
        assert!(load_or_create(tmp.path()).is_err());
    }

    #[test]
    fn only_the_exact_token_matches() {
        assert!(matches("abc", Some(b"Bearer abc")));
        for wrong in [&b"Bearer abd"[..], b"Bearer ab", b"Bearer ", b"abc", b""] {
            assert!(!matches("abc", Some(wrong)));
        }
        assert!(!matches("abc", None));
    }
}
