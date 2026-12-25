//! `POST /verify` for the web app. Only this machine can reach it.

use std::{net::Ipv4Addr, path::PathBuf, sync::Arc};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tokio::sync::Semaphore;

use crate::{evidence::Endpoints, verify};

const MAX_BODY: usize = 1024 * 1024;
/// Each run scans the chain. Further requests wait.
const MAX_RUNS: usize = 2;

#[derive(Clone)]
struct App {
    endpoints: Endpoints,
    work_dir: PathBuf,
    runs: Arc<Semaphore>,
}

pub async fn serve(port: u16, endpoints: Endpoints, work_dir: PathBuf) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    println!("zecexit-verify on http://{}", listener.local_addr()?);
    axum::serve(listener, router(endpoints, work_dir)).await
}

fn router(endpoints: Endpoints, work_dir: PathBuf) -> Router {
    Router::new()
        .route("/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/verify", post(handle))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(App {
            endpoints,
            work_dir,
            runs: Arc::new(Semaphore::new(MAX_RUNS)),
        })
}

async fn handle(State(app): State<App>, headers: HeaderMap, body: String) -> Response {
    // A web page on another origin can only send this type after a CORS preflight, which we
    // do not answer.
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if !is_json {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "expected application/json",
        );
    }
    let Ok(_run) = app.runs.acquire().await else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "shutting down");
    };
    match verify(body, app.endpoints, app.work_dir).await {
        Ok(report) => ([(header::CACHE_CONTROL, "no-store")], Json(report)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::testing::phase_2a;

    async fn post(content_type: &str, body: String) -> (StatusCode, Value) {
        let work_dir = tempfile::tempdir().unwrap();
        let endpoints = Endpoints {
            lightwalletd: Some("http://127.0.0.1:1".into()),
            bsc_rpc: String::new(),
            oneclick: String::new(),
        };
        let request = Request::post("/verify")
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body))
            .unwrap();
        let response = router(endpoints, work_dir.path().into())
            .oneshot(request)
            .await
            .unwrap();
        // Nothing is left of the run.
        assert_eq!(work_dir.path().read_dir().unwrap().count(), 0);
        let status = response.status();
        let body = to_bytes(response.into_body(), MAX_BODY).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    #[tokio::test]
    async fn reports_on_invalid_dossiers() {
        for body in ["not json", "{}", "[]"] {
            let (status, report) = post("application/json", body.into()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(report["verdict"], "FAIL");
            assert_eq!(report["failed"], json!(["S1"]));
        }
    }

    #[tokio::test]
    async fn gives_no_verdict_without_a_server() {
        let (status, body) = post("application/json", phase_2a().to_string()).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(body["verdict"].is_null());
        assert!(!body.to_string().contains("uviewtest"));
    }

    #[tokio::test]
    async fn refuses_other_content_types_and_large_bodies() {
        let (status, _) = post("text/plain", "{}".into()).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let (status, _) = post("application/json", " ".repeat(MAX_BODY + 1)).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }
}
