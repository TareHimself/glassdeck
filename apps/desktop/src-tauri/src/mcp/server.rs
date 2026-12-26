//! Listens on this PC for `glassdeck mcp`'s calls, and answers the ones with the right token.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use axum::extract::rejection::JsonRejection;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use glassdeck_mcp::{CALL_PATH, Call, ConnectionFile, FORMAT, Refusal};
use tokio::net::TcpListener;

use super::answer;
use crate::check::Folders;

/// Answers forever. `file` tells clients the port and token, which are new every time.
pub async fn serve(folders: Folders, file: &Path) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.context("listening on 127.0.0.1")?;
    let connection = ConnectionFile { format: FORMAT, port: listener.local_addr()?.port(), token: new_token()? };
    glassdeck_paths::write_atomically(file, &serde_json::to_vec_pretty(&connection)?)?;
    axum::serve(listener, router(folders, &connection.token)).await.context("answering calls")
}

fn router(folders: Folders, token: &str) -> Router {
    let expected: Arc<str> = format!("Bearer {token}").into();
    Router::new().route(CALL_PATH, post(call)).with_state(Arc::new(folders)).layer(middleware::from_fn_with_state(expected, authorize))
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("generating the token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

async fn authorize(State(expected): State<Arc<str>>, request: Request, next: Next) -> Response {
    match request.headers().get(AUTHORIZATION) {
        Some(given) if given.as_bytes() == expected.as_bytes() => next.run(request).await,
        _ => refuse(StatusCode::UNAUTHORIZED, "missing or wrong token".to_owned()),
    }
}

async fn call(State(folders): State<Arc<Folders>>, call: Result<Json<Call>, JsonRejection>) -> Response {
    let call = match call {
        Ok(Json(call)) => call,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, e.body_text()),
    };
    match tokio::task::spawn_blocking(move || answer(&call, &folders)).await {
        Ok(Ok(answer)) => Json(answer).into_response(),
        Ok(Err(e)) => refuse(StatusCode::BAD_REQUEST, format!("{e:#}")),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, format!("Glassdeck failed while answering: {e}")),
    }
}

fn refuse(status: StatusCode, error: String) -> Response {
    (status, Json(Refusal { error })).into_response()
}
