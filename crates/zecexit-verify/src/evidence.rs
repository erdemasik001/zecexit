//! Fetches what the checks need from lightwalletd, 1Click and a BSC node.

use std::{path::Path, sync::Arc, time::Duration};

use serde_json::{Value, json};
use zecexit_core::{Addresses, Chain, Config, Error, NoteRecord, TransparentTx, ViewOnlyAccount};

use crate::dossier::{Dossier, PAYOUT_CHAIN_ID};

/// T1 inputs whose address is looked up. Each one takes a request.
const MAX_SOURCES: usize = 50;

#[derive(Clone, Debug, clap::Args)]
pub struct Endpoints {
    /// lightwalletd server. Default: the zec.rocks server of the dossier's network.
    #[arg(long, value_name = "URL")]
    pub lightwalletd: Option<String>,
    /// JSON-RPC endpoint of BNB Smart Chain mainnet.
    #[arg(
        long,
        value_name = "URL",
        default_value = "https://bsc-dataseed.bnbchain.org"
    )]
    pub bsc_rpc: String,
    /// NEAR Intents 1Click API.
    #[arg(
        long,
        value_name = "URL",
        default_value = "https://1click.chaindefuser.com"
    )]
    pub oneclick: String,
}

/// A server could not be asked. This says nothing about the dossier, so there is no verdict.
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the verification could not be completed: {}", self.0)
    }
}

impl From<Error> for Unavailable {
    fn from(e: Error) -> Self {
        Self(e.to_string())
    }
}

/// What the viewing key reveals.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountView {
    pub addresses: Addresses,
    pub notes: Vec<NoteRecord>,
    pub tip: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    /// `Err` says why the viewing key or its birthday cannot be used.
    pub account: Result<AccountView, String>,
    /// `None` if the transaction does not exist.
    pub t1: Option<TransparentTx>,
    pub t2: Option<TransparentTx>,
    pub t3: Option<TransparentTx>,
    /// The addresses that funded T1.
    pub t1_sources: Vec<String>,
    /// The 1Click status of the deposit address. Not fetched for a simulated exit.
    pub status: Option<Value>,
    /// The receipt of the payout. Not fetched for a simulated exit.
    pub receipt: Option<Value>,
}

/// Collects the evidence. The wallet database is created in `work_dir`, which the caller removes.
pub async fn collect(
    dossier: &Dossier,
    endpoints: &Endpoints,
    work_dir: &Path,
) -> Result<Evidence, Unavailable> {
    let network = dossier.meta.network;
    let config = Config {
        network,
        lightwalletd_url: endpoints
            .lightwalletd
            .clone()
            .unwrap_or_else(|| network.default_lightwalletd_url().into()),
        data_dir: work_dir.into(),
    };
    let mut chain = Chain::connect(&config).await?;
    let zcash = &dossier.zcash;
    let t1 = chain.transaction(&zcash.t1.txid).await?;
    let t2 = chain.transaction(&zcash.t2.txid).await?;
    let t3 = match &zcash.t3 {
        Some(t3) => chain.transaction(&t3.txid).await?,
        None => None,
    };
    let t1_sources = sources(&mut chain, t1.as_ref()).await?;
    let account = view(&config, dossier).await?;

    let (mut status, mut receipt) = (None, None);
    if let (false, Some(bnb)) = (dossier.meta.simulated, &dossier.bnb) {
        let http = Http::new();
        let deposit_address = &dossier.near.quote_response.deposit_address;
        status = http.status(&endpoints.oneclick, deposit_address)?;
        receipt = http.receipt(&endpoints.bsc_rpc, &bnb.payout_tx_hash)?;
    }
    Ok(Evidence {
        account,
        t1,
        t2,
        t3,
        t1_sources,
        status,
        receipt,
    })
}

/// Imports the viewing key into a new database and scans the chain with it.
async fn view(
    config: &Config,
    dossier: &Dossier,
) -> Result<Result<AccountView, String>, Unavailable> {
    let disclosed = &dossier.exit_account;
    let import = ViewOnlyAccount::import(config, &disclosed.ufvk, disclosed.birthday_height);
    let account = match import.await {
        // The server was reached before, so this is about the key or the birthday.
        Err(Error::InvalidInput(reason)) => return Ok(Err(reason)),
        result => result?,
    };
    let progress = account.sync().await?;
    if !progress.is_synced() {
        return Err(Unavailable("the scan did not reach the chain tip".into()));
    }
    Ok(Ok(AccountView {
        addresses: account.meta().addresses.clone(),
        notes: account.notes()?,
        tip: progress.tip_height.unwrap_or_default(),
    }))
}

async fn sources(
    chain: &mut Chain,
    t1: Option<&TransparentTx>,
) -> Result<Vec<String>, Unavailable> {
    let mut addresses = Vec::new();
    for input in t1.iter().flat_map(|t1| &t1.inputs).take(MAX_SOURCES) {
        let funding = chain.transaction(&input.txid).await?;
        let address = funding
            .and_then(|tx| tx.outputs.into_iter().nth(input.index as usize))
            .and_then(|output| output.address);
        if let Some(address) = address
            && !addresses.contains(&address)
        {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

struct Http(ureq::Agent);

impl Http {
    #[allow(
        deprecated,
        reason = "rustls prefers aws-lc-rs, which needs cmake; tonic uses ring here too"
    )]
    fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        Self(config.into())
    }

    /// The 1Click status of a deposit address, or `None` if 1Click does not know it.
    fn status(&self, base: &str, deposit_address: &str) -> Result<Option<Value>, Unavailable> {
        let url = format!("{}/v0/status", base.trim_end_matches('/'));
        let response = self
            .0
            .get(url)
            .query("depositAddress", deposit_address)
            .call();
        match json_body("1Click", response)? {
            (404, _) => Ok(None),
            (200, Some(body)) => Ok(Some(body)),
            (code, _) => Err(Unavailable(format!("1Click answered with HTTP {code}"))),
        }
    }

    /// The receipt of a BSC transaction, or `None` if it does not exist.
    fn receipt(&self, url: &str, tx_hash: &str) -> Result<Option<Value>, Unavailable> {
        let chain = self.rpc(url, "eth_chainId", json!([]))?;
        if chain != format!("{PAYOUT_CHAIN_ID:#x}") {
            return Err(Unavailable(format!(
                "the BSC endpoint is on chain {chain}, expected {PAYOUT_CHAIN_ID}"
            )));
        }
        let receipt = self.rpc(url, "eth_getTransactionReceipt", json!([tx_hash]))?;
        Ok(Some(receipt).filter(|receipt| !receipt.is_null()))
    }

    fn rpc(&self, url: &str, method: &str, params: Value) -> Result<Value, Unavailable> {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = self
            .0
            .post(url)
            .content_type("application/json")
            .send(request.to_string());
        let (code, body) = json_body("the BSC endpoint", response)?;
        match body.as_ref().and_then(|body| body.get("result")) {
            Some(result) if code == 200 => Ok(result.clone()),
            _ => Err(Unavailable(format!(
                "the BSC endpoint did not answer {method} (HTTP {code})"
            ))),
        }
    }
}

fn json_body(
    name: &str,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, Option<Value>), Unavailable> {
    let mut response = response.map_err(|e| Unavailable(format!("{name}: {e}")))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| Unavailable(format!("{name}: {e}")))?;
    Ok((response.status().as_u16(), serde_json::from_str(&text).ok()))
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, extract::Query, http::StatusCode, routing};
    use std::collections::HashMap;

    use super::*;

    /// A local stand-in for 1Click and the BSC node.
    async fn server(chain_id: &'static str) -> String {
        let status = |Query(query): Query<HashMap<String, String>>| async move {
            match query["depositAddress"].as_str() {
                "known &x=1" => (StatusCode::OK, Json(json!({ "status": "SUCCESS" }))),
                "broken" => (StatusCode::BAD_GATEWAY, Json(json!({}))),
                _ => (StatusCode::NOT_FOUND, Json(json!({}))),
            }
        };
        let rpc = move |Json(request): Json<Value>| async move {
            let result = match request["method"].as_str().unwrap() {
                "eth_chainId" => json!(chain_id),
                _ if request["params"][0] == "0x1" => json!({ "status": "0x1" }),
                _ => Value::Null,
            };
            Json(json!({ "jsonrpc": "2.0", "id": 1, "result": result }))
        };
        let app = Router::new()
            .route("/v0/status", routing::get(status))
            .route("/rpc", routing::post(rpc));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unknown_and_unavailable_are_different() {
        let url = server("0x38").await;
        let rpc = format!("{url}/rpc");
        let http = Http::new();
        let known = http.status(&url, "known &x=1").unwrap();
        assert_eq!(known, Some(json!({ "status": "SUCCESS" })));
        assert_eq!(http.status(&url, "other").unwrap(), None);
        assert!(http.status(&url, "broken").is_err());
        assert!(http.receipt(&rpc, "0x1").unwrap().is_some());
        assert!(http.receipt(&rpc, "0x2").unwrap().is_none());
        assert!(http.receipt(&url, "0x1").is_err());
        assert!(http.status("http://127.0.0.1:1", "x").is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_another_evm_chain() {
        let url = server("0x61").await;
        let error = Http::new().receipt(&format!("{url}/rpc"), "0x1");
        assert!(error.unwrap_err().0.contains("expected 56"));
    }
}
