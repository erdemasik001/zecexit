//! Requests to the lightwalletd server.

use std::{collections::BTreeSet, time::Duration};

use futures_util::TryStreamExt;
use tonic::{
    Code,
    transport::{Channel, ClientTlsConfig},
};
use zcash_client_backend::{
    data_api::{
        AccountBirthday, TransactionDataRequest, TransactionStatus, WalletRead, WalletWrite,
        wallet::decrypt_and_store_transaction,
    },
    proto::service::{
        BlockId, BlockRange, ChainSpec, Empty, RawTransaction, TransparentAddressBlockFilter,
        TxFilter, compact_tx_streamer_client::CompactTxStreamerClient,
    },
};
use zcash_primitives::transaction::Transaction;
use zcash_protocol::{
    TxId,
    consensus::{BlockHeight, BranchId, Network as Params},
};

use crate::{Config, Error, Result, wallet::Db};

pub(crate) type Client = CompactTxStreamerClient<Channel>;

/// Connects, and checks that the server follows the configured network.
pub(crate) async fn connect(config: &Config) -> Result<Client> {
    let transport = |e: tonic::transport::Error| {
        let source = std::error::Error::source(&e).map(|s| format!(": {s}"));
        Error::Lightwalletd(format!("{e}{}", source.unwrap_or_default()))
    };
    let mut endpoint = Channel::from_shared(config.lightwalletd_url.clone())
        .map_err(|e| Error::InvalidInput(format!("LIGHTWALLETD_URL: {e}")))?
        .connect_timeout(Duration::from_secs(15));
    if config.lightwalletd_url.starts_with("https://") {
        endpoint = endpoint
            .tls_config(ClientTlsConfig::new().with_webpki_roots())
            .map_err(transport)?;
    }
    let mut client = CompactTxStreamerClient::new(endpoint.connect().await.map_err(transport)?);

    let chain = client
        .get_lightd_info(Empty {})
        .await?
        .into_inner()
        .chain_name;
    if chain != config.network.as_str() {
        return Err(Error::Lightwalletd(format!(
            "the server is on the {chain:?} network, expected {:?}",
            config.network.as_str()
        )));
    }
    Ok(client)
}

pub(crate) async fn tip_height(client: &mut Client) -> Result<u32> {
    let height = client
        .get_latest_block(ChainSpec::default())
        .await?
        .into_inner()
        .height;
    u32::try_from(height).map_err(|_| Error::Lightwalletd(format!("invalid tip height {height}")))
}

/// Builds an account birthday. The server learns the birthday height from this request.
pub(crate) async fn birthday(
    client: &mut Client,
    height: u32,
    recover_until: Option<u32>,
) -> Result<AccountBirthday> {
    let tree_state = client
        .get_tree_state(BlockId {
            height: u64::from(height) - 1,
            ..Default::default()
        })
        .await?
        .into_inner();
    AccountBirthday::from_treestate(tree_state, recover_until.map(BlockHeight::from_u32))
        .map_err(|_| Error::Lightwalletd("the server returned an invalid tree state".into()))
}

/// Sends a transaction that the wallet has already stored. Sends it once: a failure is reported
/// to the caller and never retried, because the first attempt may have reached the network.
pub(crate) async fn broadcast(client: &mut Client, db: &Db, txid: TxId) -> Result<()> {
    let tx = db
        .get_transaction(txid)?
        .ok_or_else(|| Error::Wallet(format!("transaction {txid} was not stored")))?;
    let mut raw = RawTransaction::default();
    tx.write(&mut raw.data)?;

    match client.send_transaction(raw).await {
        Ok(response) => {
            let response = response.into_inner();
            if response.error_code == 0 {
                Ok(())
            } else {
                Err(Error::BroadcastRejected {
                    txid: txid.to_string(),
                    code: response.error_code,
                    reason: response.error_message,
                })
            }
        }
        Err(status) => Err(Error::BroadcastUnknown {
            txid: txid.to_string(),
            reason: status.to_string(),
        }),
    }
}

/// Fetches what compact blocks leave out: full transactions, the status of pending ones, and the
/// history of the account's transparent addresses.
pub(crate) async fn enhance(client: &mut Client, params: &Params, db: &mut Db) -> Result<()> {
    let Some(tip) = db.chain_height()? else {
        return Ok(());
    };
    let mut handled = BTreeSet::new();
    loop {
        // Storing one result can create further requests.
        let pending: Vec<_> = db
            .transaction_data_requests()?
            .into_iter()
            .filter(|request| !handled.contains(request))
            .collect();
        if pending.is_empty() {
            return Ok(());
        }
        for request in pending {
            match &request {
                TransactionDataRequest::GetStatus(txid) => {
                    let status = match fetch_transaction(client, params, tip, *txid).await? {
                        None => TransactionStatus::TxidNotRecognized,
                        Some((_, None)) => TransactionStatus::NotInMainChain,
                        Some((_, Some(height))) => TransactionStatus::Mined(height),
                    };
                    db.set_transaction_status(*txid, status)?;
                }
                TransactionDataRequest::Enhancement(txid) => {
                    match fetch_transaction(client, params, tip, *txid).await? {
                        None => {
                            db.set_transaction_status(*txid, TransactionStatus::TxidNotRecognized)?
                        }
                        Some((tx, height)) => {
                            decrypt_and_store_transaction(params, db, &tx, height)?
                        }
                    }
                }
                TransactionDataRequest::TransactionsInvolvingAddress(query) => {
                    let block = |height: BlockHeight| BlockId {
                        height: height.into(),
                        ..Default::default()
                    };
                    let filter = TransparentAddressBlockFilter {
                        address: query.lookup_address(params).encode(),
                        range: Some(BlockRange {
                            start: Some(block(query.block_range_start())),
                            // Our range excludes its end; the server's includes it.
                            end: query.block_range_end().map(|end| block(end - 1)),
                            pool_types: vec![],
                        }),
                    };
                    let transactions: Vec<RawTransaction> = client
                        .get_taddress_txids(filter)
                        .await?
                        .into_inner()
                        .try_collect()
                        .await?;
                    for raw in transactions {
                        let (tx, height) = parse_transaction(params, tip, raw)?;
                        decrypt_and_store_transaction(params, db, &tx, height)?;
                    }
                }
            }
            handled.insert(request);
        }
    }
}

pub(crate) type FetchedTransaction = (Transaction, Option<BlockHeight>);

pub(crate) async fn fetch_transaction(
    client: &mut Client,
    params: &Params,
    tip: BlockHeight,
    txid: TxId,
) -> Result<Option<FetchedTransaction>> {
    let filter = TxFilter {
        hash: txid.as_ref().to_vec(),
        ..Default::default()
    };
    match client.get_transaction(filter).await {
        Ok(raw) => parse_transaction(params, tip, raw.into_inner()).map(Some),
        Err(status) if status.code() == Code::NotFound => Ok(None),
        Err(status) => Err(status.into()),
    }
}

/// Parses a transaction and its mined height. lightwalletd reports 0 or -1 for unmined ones.
fn parse_transaction(
    params: &Params,
    tip: BlockHeight,
    raw: RawTransaction,
) -> Result<FetchedTransaction> {
    let height = u32::try_from(raw.height)
        .ok()
        .filter(|height| *height > 0)
        .map(BlockHeight::from_u32);
    let branch = BranchId::for_height(params, height.unwrap_or(tip));
    Ok((Transaction::read(&raw.data[..], branch)?, height))
}
