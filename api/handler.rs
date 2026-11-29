//! Vercel Rust Runtime entry point wrapping the `github-readme-stats` Axum router.

#![forbid(unsafe_code)]

use github_readme_stats::{AppConfig, AppState, ReqwestHttpClient, build_router};
use tower::ServiceBuilder;
use tracing_subscriber::EnvFilter;
use vercel_runtime::Error;
use vercel_runtime::axum::VercelLayer;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env();
    let http_client = ReqwestHttpClient::new()?;
    let state = AppState::new(config, http_client);
    let router = build_router(state);

    let app = ServiceBuilder::new()
        .layer(VercelLayer::new())
        .service(router);

    vercel_runtime::run(app).await
}
