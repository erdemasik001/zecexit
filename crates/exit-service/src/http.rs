//! The JSON API.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use axum::{
    Json, Router,
    extract::{
        FromRequestParts, Path, Request, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tower_http::cors::CorsLayer;
use uuid::Uuid;
use zecexit_core::{Amount, Config, Error, ExitAccount, SyncProgress, ViewOnlyAccount};

use crate::{run_blocking, token};

/// The only web origin that browsers may call this service from.
const ALLOWED_ORIGIN: &str = "http://localhost:3000";

struct AppState {
    config: Config,
    token: String,
    syncs: Mutex<HashMap<Uuid, SyncState>>,
}

/// The background sync of one account since the service started.
#[derive(Clone, Default, Serialize)]
struct SyncState {
    running: bool,
    last_error: Option<String>,
}

type App = Arc<AppState>;

impl AppState {
    fn syncs(&self) -> MutexGuard<'_, HashMap<Uuid, SyncState>> {
        self.syncs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sync_json(&self, id: Uuid, progress: SyncProgress) -> Value {
        let state = self.syncs().get(&id).cloned().unwrap_or_default();
        json!({
            "running": state.running,
            "last_error": state.last_error,
            "synced": progress.is_synced(),
            "scanned_height": progress.scanned_height,
            "tip_height": progress.tip_height,
        })
    }
}

pub(crate) fn router(config: Config, token: String) -> Router {
    let state = Arc::new(AppState {
        config,
        token,
        syncs: Mutex::default(),
    });
    let cors = CorsLayer::new()
        .allow_origin(HeaderValue::from_static(ALLOWED_ORIGIN))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
    Router::new()
        .route("/health", get(health))
        .route("/accounts", post(create_account))
        .route("/accounts/{id}", get(get_account))
        .route("/accounts/{id}/sync", post(sync_account))
        .route("/accounts/{id}/shield", post(shield))
        .route("/accounts/{id}/send", post(send))
        .route("/accounts/{id}/history", get(history))
        .route("/accounts/{id}/disclosure", get(disclosure))
        .route("/viewonly", post(import_view_only))
        .route("/viewonly/{id}/sync", post(sync_view_only))
        .route("/viewonly/{id}/notes", get(notes))
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "not_found", "no such route") })
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        // Outermost, so that CORS preflight requests, which cannot carry a token, are answered.
        .layer(cors)
        .with_state(state)
}

async fn require_token(State(app): State<App>, request: Request, next: Next) -> Response {
    let header = request.headers().get(header::AUTHORIZATION);
    if token::matches(&app.token, header.map(HeaderValue::as_bytes)) {
        next.run(request).await
    } else {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "missing or wrong bearer token",
        )
        .into_response()
    }
}

async fn health(State(app): State<App>) -> ApiResult {
    let config = app.config.clone();
    let tip = run_blocking(|| async move { zecexit_core::chain_tip(&config).await }).await?;
    Ok(Json(json!({
        "network": app.config.network,
        "lightwalletd_url": app.config.lightwalletd_url,
        "tip_height": tip,
    }))
    .into_response())
}

async fn create_account(State(app): State<App>) -> ApiResult {
    let account =
        run_blocking(move || async move { ExitAccount::create(&app.config).await }).await?;
    Ok((StatusCode::CREATED, Json(account.meta())).into_response())
}

async fn get_account(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    run_blocking(move || async move {
        let account = ExitAccount::open(&app.config, id)?;
        let meta = account.meta();
        Ok(Json(json!({
            "id": meta.id,
            "network": meta.network,
            "addresses": meta.addresses,
            "birthday": meta.birthday,
            "created_at": meta.created_at,
            "sync": app.sync_json(id, account.progress()?),
            "balance": account.balance()?,
            "max_sendable": account.max_sendable()?,
        }))
        .into_response())
    })
    .await
}

async fn sync_account(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    let account = ExitAccount::open(&app.config, id)?;
    Ok(start_sync(
        app,
        id,
        move || async move { account.sync().await },
    ))
}

async fn sync_view_only(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    let account = ViewOnlyAccount::open(&app.config, id)?;
    Ok(start_sync(
        app,
        id,
        move || async move { account.sync().await },
    ))
}

/// Starts a sync in the background, unless one is already running for this account.
fn start_sync<F>(app: App, id: Uuid, sync: impl FnOnce() -> F + Send + 'static) -> Response
where
    F: Future<Output = zecexit_core::Result<SyncProgress>> + 'static,
{
    let already_running = {
        let mut syncs = app.syncs();
        let state = syncs.entry(id).or_default();
        std::mem::replace(&mut state.running, true)
    };
    if !already_running {
        tokio::spawn(async move {
            // Clears `running` even if the sync panics.
            let task = tokio::spawn(run_blocking(sync));
            let last_error = match task.await {
                Ok(result) => result.err().map(|e| e.to_string()),
                Err(_) => Some("the sync task crashed".into()),
            };
            let state = SyncState {
                running: false,
                last_error,
            };
            app.syncs().insert(id, state);
        });
    }
    (StatusCode::ACCEPTED, Json(json!({ "running": true }))).into_response()
}

async fn shield(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    let account = ExitAccount::open(&app.config, id)?;
    let txid = run_blocking(move || async move { account.shield().await }).await?;
    Ok(Json(json!({ "txid": txid })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendRequest {
    to: String,
    /// Zatoshis, or `"max"`.
    amount: Value,
}

fn parse_amount(amount: &Value) -> Result<Amount, ApiError> {
    match amount {
        Value::String(s) if s == "max" => Ok(Amount::Max),
        value => value.as_u64().map(Amount::Zatoshis).ok_or_else(|| {
            ApiError::bad_request("amount must be a whole number of zatoshis or \"max\"")
        }),
    }
}

async fn send(
    State(app): State<App>,
    AccountId(id): AccountId,
    body: Result<Json<SendRequest>, JsonRejection>,
) -> ApiResult {
    let Json(request) = body?;
    let amount = parse_amount(&request.amount)?;
    let account = ExitAccount::open(&app.config, id)?;
    let txid =
        run_blocking(move || async move { account.send_transparent(&request.to, amount).await })
            .await?;
    Ok(Json(json!({ "txid": txid })).into_response())
}

async fn history(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    run_blocking(move || async move {
        let transactions = ExitAccount::open(&app.config, id)?.history()?;
        Ok(Json(json!({ "transactions": transactions })).into_response())
    })
    .await
}

/// What a dossier discloses about the account. The UFVK reveals all of its activity, so it is
/// never logged and the response must not be cached.
async fn disclosure(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    run_blocking(move || async move {
        let account = ExitAccount::open(&app.config, id)?;
        let meta = account.meta();
        let body = Json(json!({
            "ufvk": account.ufvk()?,
            "birthdayHeight": meta.birthday,
            "network": meta.network,
            "transparentAddress": meta.addresses.transparent,
            "unifiedAddress": meta.addresses.unified,
        }));
        Ok(([(header::CACHE_CONTROL, "no-store")], body).into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportRequest {
    ufvk: String,
    birthday: u32,
}

async fn import_view_only(
    State(app): State<App>,
    body: Result<Json<ImportRequest>, JsonRejection>,
) -> ApiResult {
    let Json(request) = body?;
    let account = run_blocking(move || async move {
        ViewOnlyAccount::import(&app.config, &request.ufvk, request.birthday).await
    })
    .await?;
    Ok((StatusCode::CREATED, Json(account.meta())).into_response())
}

/// The notes, with the sync state that says how far they can be trusted to be complete.
async fn notes(State(app): State<App>, AccountId(id): AccountId) -> ApiResult {
    run_blocking(move || async move {
        let account = ViewOnlyAccount::open(&app.config, id)?;
        // Read the progress first: a sync that advances in between only adds notes.
        let sync = app.sync_json(id, account.progress()?);
        Ok(Json(json!({ "sync": sync, "notes": account.notes()? })).into_response())
    })
    .await
}

/// The `{id}` path segment. Only UUIDs are accepted, so it cannot name another path.
struct AccountId(Uuid);

impl<S: Send + Sync> FromRequestParts<S> for AccountId {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &S,
    ) -> Result<Self, ApiError> {
        let Path(id) = Path::<Uuid>::from_request_parts(parts, state).await?;
        Ok(Self(id))
    }
}

type ApiResult = Result<Response, ApiError>;

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    txid: Option<String>,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            txid: None,
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_input", message)
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let (status, code) = match &e {
            Error::InvalidInput(_) => (StatusCode::BAD_REQUEST, "invalid_input"),
            Error::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            Error::Busy => (StatusCode::CONFLICT, "busy"),
            Error::SyncRequired => (StatusCode::CONFLICT, "sync_required"),
            Error::InsufficientFunds { .. } => (StatusCode::CONFLICT, "insufficient_funds"),
            Error::BroadcastRejected { .. } => (StatusCode::BAD_GATEWAY, "broadcast_rejected"),
            Error::BroadcastUnknown { .. } => (StatusCode::BAD_GATEWAY, "broadcast_unknown"),
            Error::Lightwalletd(_) => (StatusCode::BAD_GATEWAY, "lightwalletd"),
            Error::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "storage"),
            Error::Wallet(_) => (StatusCode::INTERNAL_SERVER_ERROR, "wallet"),
        };
        Self {
            txid: e.txid().map(str::to_string),
            ..Self::new(status, code, e.to_string())
        }
    }
}

impl From<JsonRejection> for ApiError {
    fn from(e: JsonRejection) -> Self {
        Self::bad_request(e.body_text())
    }
}

impl From<PathRejection> for ApiError {
    fn from(e: PathRejection) -> Self {
        Self::bad_request(e.body_text())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(txid) = self.txid {
            error["txid"] = txid.into();
        }
        (self.status, Json(json!({ "error": error }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use tower::ServiceExt;
    use zecexit_core::Network;

    use super::*;

    const TOKEN: &str = "test-token";

    /// Sends a request to a service with no accounts and an unreachable lightwalletd.
    async fn call(request: axum::http::request::Builder, body: &str) -> (StatusCode, Value) {
        let response = respond(request, body).await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn respond(request: axum::http::request::Builder, body: &str) -> Response {
        let tmp = tempfile::tempdir().unwrap();
        let config = Config {
            network: Network::Test,
            lightwalletd_url: "http://127.0.0.1:1".into(),
            data_dir: tmp.path().into(),
        };
        let request = request.body(Body::from(body.to_string())).unwrap();
        router(config, TOKEN.into()).oneshot(request).await.unwrap()
    }

    fn request(method: Method, path: &str) -> axum::http::request::Builder {
        Request::builder().method(method).uri(path)
    }

    fn authorized(method: Method, path: &str) -> axum::http::request::Builder {
        request(method, path)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
    }

    #[tokio::test]
    async fn every_route_needs_the_token() {
        let id = Uuid::new_v4();
        for (method, path) in [
            (Method::GET, "/health".to_string()),
            (Method::POST, "/accounts".into()),
            (Method::GET, format!("/accounts/{id}")),
            (Method::POST, format!("/accounts/{id}/sync")),
            (Method::POST, format!("/accounts/{id}/shield")),
            (Method::POST, format!("/accounts/{id}/send")),
            (Method::GET, format!("/accounts/{id}/history")),
            (Method::GET, format!("/accounts/{id}/disclosure")),
            (Method::POST, "/viewonly".into()),
            (Method::POST, format!("/viewonly/{id}/sync")),
            (Method::GET, format!("/viewonly/{id}/notes")),
            (Method::GET, "/no-such-route".into()),
        ] {
            let (status, _) = call(request(method.clone(), &path), "").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
            let wrong = request(method.clone(), &path).header(header::AUTHORIZATION, "Bearer no");
            let (status, _) = call(wrong, "").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
    }

    #[tokio::test]
    async fn cors_allows_only_the_web_app() {
        for (origin, allowed) in [
            (ALLOWED_ORIGIN, true),
            ("http://evil.example", false),
            ("http://localhost:3001", false),
            ("null", false),
        ] {
            let preflight = request(Method::OPTIONS, "/accounts")
                .header(header::ORIGIN, origin)
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization");
            let response = respond(preflight, "").await;
            let header = response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
            // The browser enforces this: it compares the header with the page's origin.
            assert_eq!(header.is_some_and(|h| h == origin), allowed, "{origin}");
        }
    }

    #[tokio::test]
    async fn errors_are_json_with_a_code() {
        let id = Uuid::new_v4();
        let cases = [
            (Method::GET, format!("/accounts/{id}"), "", 404, "not_found"),
            (
                Method::GET,
                "/accounts/..%2Fx".into(),
                "",
                400,
                "invalid_input",
            ),
            (Method::POST, "/viewonly".into(), "{}", 400, "invalid_input"),
            (
                Method::POST,
                "/viewonly".into(),
                r#"{"ufvk":"nonsense","birthday":1}"#,
                400,
                "invalid_input",
            ),
            (
                Method::POST,
                format!("/accounts/{id}/send"),
                r#"{"to":"tm","amount":-1}"#,
                400,
                "invalid_input",
            ),
            (Method::GET, "/health".into(), "", 502, "lightwalletd"),
        ];
        for (method, path, body, status, code) in cases {
            let (actual, json) = call(authorized(method, &path), body).await;
            assert_eq!(actual.as_u16(), status, "{path}: {json}");
            assert_eq!(json["error"]["code"], code, "{path}");
        }
    }

    #[test]
    fn amounts() {
        assert_eq!(parse_amount(&json!("max")).unwrap(), Amount::Max);
        assert_eq!(parse_amount(&json!(5)).unwrap(), Amount::Zatoshis(5));
        for invalid in [json!("5"), json!(1.5), json!(-1), json!(null)] {
            assert!(parse_amount(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_failed_broadcast_reports_the_txid() {
        let error = ApiError::from(Error::BroadcastUnknown {
            txid: "ab".into(),
            reason: "connection lost".into(),
        });
        assert_eq!(error.txid.as_deref(), Some("ab"));
        assert_eq!(error.code, "broadcast_unknown");
    }
}
