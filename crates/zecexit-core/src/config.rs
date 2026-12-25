//! Network selection. The network is configuration: no code path is specific to one of them.

use std::{env, fmt, path::PathBuf, str::FromStr};

use serde::{Deserialize, Serialize};
use zcash_protocol::consensus;

use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    Test,
    Main,
}

impl Network {
    pub fn as_str(self) -> &'static str {
        match self {
            Network::Test => "test",
            Network::Main => "main",
        }
    }

    pub fn default_lightwalletd_url(self) -> &'static str {
        match self {
            Network::Test => "https://testnet.zec.rocks:443",
            Network::Main => "https://zec.rocks:443",
        }
    }

    pub(crate) fn params(self) -> consensus::Network {
        match self {
            Network::Test => consensus::Network::TestNetwork,
            Network::Main => consensus::Network::MainNetwork,
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Network {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "test" => Ok(Network::Test),
            "main" => Ok(Network::Main),
            _ => Err(Error::InvalidInput(format!(
                "ZEC_NETWORK must be \"test\" or \"main\", got {s:?}"
            ))),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub network: Network,
    pub lightwalletd_url: String,
    /// Root of all wallet data, `~/.zecexit` by default.
    pub data_dir: PathBuf,
}

impl Config {
    /// Reads `ZEC_NETWORK`, `LIGHTWALLETD_URL` and `ZECEXIT_DATA_DIR`. Unset or empty variables
    /// use the defaults: testnet, the zec.rocks server of the network, and `~/.zecexit`.
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| env::var(name).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let var = |name| var(name).filter(|value| !value.is_empty());
        let network = var("ZEC_NETWORK").map_or(Ok(Network::Test), |s| s.parse())?;
        let data_dir = var("ZECEXIT_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".zecexit")))
            .ok_or_else(|| Error::InvalidInput("HOME is not set".into()))?;
        Ok(Self {
            network,
            lightwalletd_url: var("LIGHTWALLETD_URL")
                .unwrap_or_else(|| network.default_lightwalletd_url().into()),
            data_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(vars: &[(&str, &str)]) -> Result<Config> {
        Config::from_vars(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn defaults_to_testnet() {
        let config = config(&[("HOME", "/home/u"), ("ZEC_NETWORK", "")]).unwrap();
        assert_eq!(config.network, Network::Test);
        assert_eq!(config.lightwalletd_url, "https://testnet.zec.rocks:443");
        assert_eq!(config.data_dir, PathBuf::from("/home/u/.zecexit"));
    }

    #[test]
    fn mainnet_is_only_configuration() {
        let config = config(&[("HOME", "/home/u"), ("ZEC_NETWORK", "main")]).unwrap();
        assert_eq!(config.network, Network::Main);
        assert_eq!(config.lightwalletd_url, "https://zec.rocks:443");
    }

    #[test]
    fn rejects_an_unknown_network() {
        assert!(config(&[("HOME", "/home/u"), ("ZEC_NETWORK", "mainnet")]).is_err());
    }
}
