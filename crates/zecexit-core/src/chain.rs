//! Public transaction data, for checks that need no viewing key.

use zcash_keys::encoding::AddressCodec;
use zcash_protocol::{TxId, consensus::BlockHeight};
use zcash_transparent::bundle::OutPoint as RawOutPoint;

use crate::{
    Config, Error, Network, Result,
    lightwalletd::{self, Client},
};

/// The transparent part of a transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransparentTx {
    pub txid: String,
    /// As reported by the server. `None` if the transaction is not mined.
    pub mined_height: Option<u32>,
    /// The outputs that this transaction spends. Empty for a coinbase transaction.
    pub inputs: Vec<OutPoint>,
    pub coinbase: bool,
    pub outputs: Vec<TransparentOutput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutPoint {
    pub txid: String,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransparentOutput {
    /// `None` if the script is not a standard P2PKH or P2SH one.
    pub address: Option<String>,
    pub value: u64,
}

/// A connection for reading transactions.
pub struct Chain {
    client: Client,
    network: Network,
    tip: BlockHeight,
}

impl Chain {
    pub async fn connect(config: &Config) -> Result<Self> {
        let mut client = lightwalletd::connect(config).await?;
        let tip = lightwalletd::tip_height(&mut client).await?;
        Ok(Self {
            client,
            network: config.network,
            tip: BlockHeight::from_u32(tip),
        })
    }

    pub fn tip(&self) -> u32 {
        self.tip.into()
    }

    /// Fetches a transaction, or `None` if the server does not know it. The content is checked
    /// against the txid, so the server can withhold a transaction but not alter its effects.
    pub async fn transaction(&mut self, txid: &str) -> Result<Option<TransparentTx>> {
        let id = parse_txid(txid)?;
        let params = self.network.params();
        let fetched =
            lightwalletd::fetch_transaction(&mut self.client, &params, self.tip, id).await?;
        let Some((tx, height)) = fetched else {
            return Ok(None);
        };
        if tx.txid() != id {
            return Err(Error::Lightwalletd(format!(
                "asked for transaction {id}, got {}",
                tx.txid()
            )));
        }
        let bundle = tx.transparent_bundle();
        let coinbase = bundle
            .iter()
            .flat_map(|b| b.vin())
            .any(|input| *input.prevout() == RawOutPoint::NULL);
        Ok(Some(TransparentTx {
            txid: id.to_string(),
            mined_height: height.map(u32::from),
            coinbase,
            inputs: bundle
                .iter()
                .flat_map(|b| b.vin())
                .map(|input| input.prevout())
                .filter(|prevout| **prevout != RawOutPoint::NULL)
                .map(|prevout| OutPoint {
                    txid: TxId::from_bytes(*prevout.hash()).to_string(),
                    index: prevout.n(),
                })
                .collect(),
            outputs: bundle
                .iter()
                .flat_map(|b| b.vout())
                .map(|output| TransparentOutput {
                    address: output.recipient_address().map(|a| a.encode(&params)),
                    value: output.value().into_u64(),
                })
                .collect(),
        }))
    }
}

/// Parses the hex form that explorers show, which is the reverse of the raw byte order.
fn parse_txid(txid: &str) -> Result<TxId> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(txid, &mut bytes)
        .map_err(|_| Error::InvalidInput(format!("not a transaction id: {txid}")))?;
    bytes.reverse();
    Ok(TxId::from_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn txids_keep_their_displayed_form() {
        let txid = "d315cad321e3be7a62d40be73e437aa2d2b67575e1d32ec9d1f2c1356d9c39df";
        assert_eq!(parse_txid(txid).unwrap().to_string(), txid);
        assert!(parse_txid("d315").is_err());
    }
}
