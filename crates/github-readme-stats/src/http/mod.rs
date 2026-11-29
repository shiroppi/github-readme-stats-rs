//! Axum HTTP router, shared application state, and query extractors (`api/*.js`).

pub(crate) mod handlers;
pub(crate) mod query;

use std::sync::Arc;

use axum::Router;
use axum::response::Redirect;
use axum::routing::get;

use crate::config::AppConfig;
use crate::fetchers::http::HttpClient;

/// Repository redirect URL configured in `vercel.json`.
pub const ROOT_REDIRECT_URL: &str = "https://github.com/shiroppi/github-readme-stats-rs";

/// Shared application state injected into every HTTP handler.
#[derive(Clone)]
pub struct AppState {
    /// Loaded runtime configuration (`PAT_*`, whitelists, cache overrides, `NODE_ENV`).
    pub(crate) config: Arc<AppConfig>,
    /// Async HTTP transport for GitHub GraphQL/REST and `WakaTime` calls.
    pub(crate) http_client: Arc<dyn HttpClient>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// Creates a new [`AppState`] from configuration and an HTTP client implementation.
    pub fn new(config: AppConfig, http_client: impl HttpClient + 'static) -> Self {
        Self {
            config: Arc::new(config),
            http_client: Arc::new(http_client),
        }
    }

    /// Returns a reference to the loaded runtime configuration.
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Returns a reference to the configured HTTP transport client.
    pub fn http_client(&self) -> &dyn HttpClient {
        self.http_client.as_ref()
    }
}

/// Builds the `axum::Router` serving all card endpoints, and optionally the
/// status endpoints (`/api/status/up`, `/api/status/pat-info`) when
/// [`AppConfig::enable_status_endpoints`] is enabled.
pub fn build_router(state: AppState) -> Router {
    let mut router = Router::new()
        .route(
            "/",
            get(|| async { Redirect::temporary(ROOT_REDIRECT_URL) }),
        )
        .route("/api", get(handlers::stats_handler))
        .route("/api/", get(handlers::stats_handler))
        .route("/api/pin", get(handlers::pin_handler))
        .route("/api/pin/", get(handlers::pin_handler))
        .route("/api/top-langs", get(handlers::top_langs_handler))
        .route("/api/top-langs/", get(handlers::top_langs_handler))
        .route("/api/wakatime", get(handlers::wakatime_handler))
        .route("/api/wakatime/", get(handlers::wakatime_handler))
        .route("/api/gist", get(handlers::gist_handler))
        .route("/api/gist/", get(handlers::gist_handler));

    if state.config().enable_status_endpoints {
        router = router
            .route("/api/status/up", get(handlers::status_up_handler))
            .route("/api/status/up/", get(handlers::status_up_handler))
            .route(
                "/api/status/pat-info",
                get(handlers::status_pat_info_handler),
            )
            .route(
                "/api/status/pat-info/",
                get(handlers::status_pat_info_handler),
            );
    }

    router.with_state(state)
}
