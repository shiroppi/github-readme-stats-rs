//! Binary entry point for `github-readme-stats-server`.

#![forbid(unsafe_code)]

use std::net::SocketAddr;

use anyhow::Context;
use github_readme_stats::{AppConfig, AppState, ReqwestHttpClient, build_router};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let port = resolve_port()?;
    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    let config = AppConfig::from_env();
    let http_client = ReqwestHttpClient::new().context("initializing upstream HTTP client")?;
    let state = AppState::new(config, http_client);
    let router = build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding TCP listener on {addr}"))?;

    info!(%addr, "github-readme-stats-server listening");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serving HTTP requests")?;

    Ok(())
}

fn resolve_port() -> anyhow::Result<u16> {
    let raw = std::env::var("PORT")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("port").ok().filter(|v| !v.is_empty()));
    match raw {
        Some(value) => value
            .parse::<u16>()
            .with_context(|| format!("invalid PORT value: {value:?}")),
        None => Ok(9000),
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
