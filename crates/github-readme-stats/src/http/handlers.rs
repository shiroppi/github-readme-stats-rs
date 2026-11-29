//! HTTP endpoint handlers mirroring `api/*.js` and `api/status/*.js`.

use axum::extract::{RawQuery, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, EXPIRES, PRAGMA, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::Utc;

use crate::assets::i18n::is_locale_available;
use crate::cards::gist::{GistCardOptions, render_gist_card};
use crate::cards::repo::{RepoCardOptions, render_repo_card};
use crate::cards::stats::{StatsCardOptions, render_stats_card};
use crate::cards::top_languages::{TopLanguagesCardOptions, render_top_languages};
use crate::cards::wakatime::{WakatimeCardOptions, render_wakatime_card};
use crate::cards::{
    CommonCardOptions, NumberFormat, RankIconStyle, TopLangLayout, TopLangStatsFormat,
    WakatimeDisplayFormat, WakatimeLayout,
};
use crate::config::{
    AccessDecision, AccessTarget, CacheHeaders, DEFAULT_WAKATIME_API_DOMAIN, StatusCacheOutcome,
    cache_ttl, card_cache_headers, error_cache_headers, guard_access, resolve_cache_seconds,
    status_cache_headers,
};
use crate::error::{CardError, ErrorKind};
use crate::fetchers::gist::fetch_gist;
use crate::fetchers::repo::fetch_repo;
use crate::fetchers::stats::{FetchStatsRequest, fetch_stats};
use crate::fetchers::status::{
    InstanceHealth, UptimeResponseType, check_uptime, collect_pat_info, shields_uptime_badge,
};
use crate::fetchers::top_languages::{FetchTopLanguagesRequest, fetch_top_languages};
use crate::fetchers::wakatime::fetch_wakatime_stats;
use crate::fmt::{ColorOverrides, parse_array};
use crate::http::AppState;
use crate::http::query::QueryParams;
use crate::svg::{ErrorRenderOptions, render_card_error, render_error};

const SVG_CONTENT_TYPE: &str = "image/svg+xml";
const SVG_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";
const NOSNIFF: &str = "nosniff";
const JSON_CONTENT_TYPE: &str = "application/json";

/// Builds an HTTP 200 response with `Content-Type: image/svg+xml`, security headers, and optional cache headers.
fn svg_response(body: String, cache: Option<&CacheHeaders>) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(SVG_CONTENT_TYPE));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(SVG_CSP));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static(NOSNIFF));
    if let Some(cache) = cache {
        apply_cache_headers(&mut headers, cache);
    }
    (StatusCode::OK, headers, body).into_response()
}

/// Builds an HTTP 200 response with `Content-Type: application/json` and cache headers.
fn json_response(body: String, cache: &CacheHeaders) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(JSON_CONTENT_TYPE));
    apply_cache_headers(&mut headers, cache);
    (StatusCode::OK, headers, body).into_response()
}

fn apply_cache_headers(headers: &mut HeaderMap, cache: &CacheHeaders) {
    if let Ok(val) = HeaderValue::from_str(&cache.cache_control) {
        headers.insert(CACHE_CONTROL, val);
    }
    if let Some(pragma) = cache.pragma {
        headers.insert(PRAGMA, HeaderValue::from_static(pragma));
    }
    if let Some(expires) = cache.expires {
        headers.insert(EXPIRES, HeaderValue::from_static(expires));
    }
}

/// Renders an error SVG card matching `renderError({ message, secondaryMessage, renderOptions })`,
/// falling back to default colors if color/theme resolution fails (preserving safe
/// behavior where JS `renderError` would throw `TypeError`).
fn render_error_svg_safe(
    message: &str,
    secondary_message: &str,
    options: &ErrorRenderOptions,
) -> String {
    render_error(message, secondary_message, options).unwrap_or_else(|_| {
        let fallback = ErrorRenderOptions {
            colors: ColorOverrides::default(),
            show_repo_link: options.show_repo_link,
        };
        render_error(message, secondary_message, &fallback).unwrap_or_default()
    })
}

/// Renders a [`CardError`] into an SVG error card matching `api/*.js` catch blocks.
fn render_card_error_svg(err: &CardError, colors: ColorOverrides) -> String {
    render_card_error(err, colors)
        .unwrap_or_else(|_| render_card_error(err, ColorOverrides::default()).unwrap_or_default())
}

/// Evaluates `guard_access` and returns an error SVG response (without error cache headers,
/// matching `src/common/access.js`) when denied.
fn check_access(
    state: &AppState,
    id: Option<&str>,
    target: AccessTarget,
    query: &QueryParams,
) -> Option<Response> {
    match guard_access(&state.config, id, target) {
        AccessDecision::Allowed => None,
        AccessDecision::Denied {
            message,
            secondary_message,
        } => {
            let svg = render_error_svg_safe(
                message,
                secondary_message,
                &ErrorRenderOptions {
                    colors: query.error_color_overrides(),
                    show_repo_link: false,
                },
            );
            Some(svg_response(svg, None))
        }
    }
}

enum LocaleCheck {
    Valid(Option<String>),
    Invalid(Response),
}

/// Validates `locale` query parameter if non-empty (`if (locale && !isLocaleAvailable(locale))`).
fn check_locale(query: &QueryParams, not_found_secondary_message: &str) -> LocaleCheck {
    let Some(locale) = query.get_single("locale").filter(|s| !s.is_empty()) else {
        return LocaleCheck::Valid(None);
    };
    if !is_locale_available(locale) {
        let svg = render_error_svg_safe(
            "Something went wrong",
            not_found_secondary_message,
            &ErrorRenderOptions {
                colors: query.error_color_overrides(),
                show_repo_link: true,
            },
        );
        return LocaleCheck::Invalid(svg_response(svg, None));
    }
    LocaleCheck::Valid(Some(locale.to_ascii_lowercase()))
}

fn parse_csv_param(query: &QueryParams, key: &str) -> Vec<String> {
    parse_array(query.get_single(key))
}

/// Handler for `GET /api` (`api/index.js`).
pub(crate) async fn stats_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let username = query.get_single("username");

    if let Some(denied) = check_access(&state, username, AccessTarget::Username, &query) {
        return denied;
    }

    let locale = match check_locale(&query, "Language not found") {
        LocaleCheck::Valid(loc) => loc,
        LocaleCheck::Invalid(resp) => return resp,
    };

    let show = parse_csv_param(&query, "show");
    let exclude_repo = parse_csv_param(&query, "exclude_repo");
    let include_all_commits = query.get_bool("include_all_commits").unwrap_or(false);
    let commits_year = query.get_js_int("commits_year");

    let req = FetchStatsRequest {
        username,
        include_all_commits,
        exclude_repo: &exclude_repo,
        include_merged_pull_requests: show.iter().any(|s| s == "prs_merged")
            || show.iter().any(|s| s == "prs_merged_percentage"),
        include_discussions: show.iter().any(|s| s == "discussions_started"),
        include_discussions_answers: show.iter().any(|s| s == "discussions_answered"),
        commits_year,
    };

    let stats_data = match fetch_stats(state.http_client.as_ref(), &state.config, &req).await {
        Ok(data) => data,
        Err(err) => {
            let cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            return svg_response(svg, Some(&cache));
        }
    };

    let cache_seconds = resolve_cache_seconds(
        query.get_js_int("cache_seconds"),
        cache_ttl::STATS_CARD,
        state.config.cache_seconds_override,
    );
    let cache = card_cache_headers(cache_seconds, state.config.runtime_mode);

    let line_height = if query.contains_key("line_height") {
        query.get_js_int("line_height")
    } else {
        Some(25)
    };

    let options = StatsCardOptions {
        common: CommonCardOptions {
            colors: query.color_overrides(),
            border_radius: query.get_single("border_radius").map(ToOwned::to_owned),
            locale,
            hide_border: query.get_bool("hide_border").unwrap_or(false),
            animation_policy: state.config.animation_policy(),
        },
        hide: parse_csv_param(&query, "hide"),
        show,
        show_icons: query.get_bool("show_icons").unwrap_or(false),
        hide_title: query.get_bool("hide_title").unwrap_or(false),
        card_width: query.get_js_int_f64("card_width"),
        hide_rank: query.get_bool("hide_rank").unwrap_or(false),
        include_all_commits,
        commits_year,
        line_height,
        text_bold: query.get_bool("text_bold").unwrap_or(true),
        custom_title: query.get_single("custom_title").map(ToOwned::to_owned),
        disable_animations: query.get_bool("disable_animations").unwrap_or(false),
        number_format: NumberFormat::from_query(query.get_single("number_format")),
        number_precision: query.get_js_int("number_precision"),
        rank_icon: RankIconStyle::from_query(query.get_single("rank_icon")),
    };

    match render_stats_card(&stats_data, &options) {
        Ok(svg) => svg_response(svg, Some(&cache)),
        Err(err) => {
            let err_cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            svg_response(svg, Some(&err_cache))
        }
    }
}

/// Handler for `GET /api/pin` (`api/pin.js`).
pub(crate) async fn pin_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let username = query.get_single("username");
    let repo = query.get_single("repo");

    if let Some(denied) = check_access(&state, username, AccessTarget::Username, &query) {
        return denied;
    }

    let locale = match check_locale(&query, "Language not found") {
        LocaleCheck::Valid(loc) => loc,
        LocaleCheck::Invalid(resp) => return resp,
    };

    let repo_data =
        match fetch_repo(state.http_client.as_ref(), &state.config, username, repo).await {
            Ok(data) => data,
            Err(err) => {
                let cache = error_cache_headers(&state.config);
                let svg = render_card_error_svg(&err, query.error_color_overrides());
                return svg_response(svg, Some(&cache));
            }
        };

    let cache_seconds = resolve_cache_seconds(
        query.get_js_int("cache_seconds"),
        cache_ttl::PIN_CARD,
        state.config.cache_seconds_override,
    );
    let cache = card_cache_headers(cache_seconds, state.config.runtime_mode);

    let mut colors = query.color_overrides();
    if colors.theme.is_none() {
        colors.theme = Some("default_repocard".to_owned());
    }

    let options = RepoCardOptions {
        common: CommonCardOptions {
            colors,
            border_radius: query.get_single("border_radius").map(ToOwned::to_owned),
            locale,
            hide_border: query.get_bool("hide_border").unwrap_or(false),
            animation_policy: state.config.animation_policy(),
        },
        show_owner: query.get_bool("show_owner").unwrap_or(false),
        description_lines_count: query.get_js_int("description_lines_count"),
    };

    match render_repo_card(&repo_data, &options) {
        Ok(svg) => svg_response(svg, Some(&cache)),
        Err(err) => {
            let err_cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            svg_response(svg, Some(&err_cache))
        }
    }
}

/// Handler for `GET /api/top-langs` (`api/top-langs.js`).
pub(crate) async fn top_langs_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let username = query.get_single("username");

    if let Some(denied) = check_access(&state, username, AccessTarget::Username, &query) {
        return denied;
    }

    let locale = match check_locale(&query, "Locale not found") {
        LocaleCheck::Valid(loc) => loc,
        LocaleCheck::Invalid(resp) => return resp,
    };

    let layout = if query.contains_key("layout") {
        let Some(parsed) = query
            .get_single("layout")
            .and_then(TopLangLayout::parse_strict)
        else {
            let svg = render_error_svg_safe(
                "Something went wrong",
                "Incorrect layout input",
                &ErrorRenderOptions {
                    colors: query.error_color_overrides(),
                    show_repo_link: true,
                },
            );
            return svg_response(svg, None);
        };
        parsed
    } else {
        TopLangLayout::Normal
    };

    let stats_format = if query.contains_key("stats_format") {
        let Some(parsed) = query
            .get_single("stats_format")
            .and_then(TopLangStatsFormat::parse_strict)
        else {
            let svg = render_error_svg_safe(
                "Something went wrong",
                "Incorrect stats_format input",
                &ErrorRenderOptions {
                    colors: query.error_color_overrides(),
                    show_repo_link: true,
                },
            );
            return svg_response(svg, None);
        };
        parsed
    } else {
        TopLangStatsFormat::Percentages
    };

    let exclude_repo = parse_csv_param(&query, "exclude_repo");
    let size_weight = query.get_f64("size_weight").unwrap_or(1.0);
    let count_weight = query.get_f64("count_weight").unwrap_or(0.0);

    let req = FetchTopLanguagesRequest {
        username,
        exclude_repo: &exclude_repo,
        size_weight,
        count_weight,
    };

    let top_langs = match fetch_top_languages(state.http_client.as_ref(), &state.config, &req).await
    {
        Ok(data) => data,
        Err(err) => {
            let cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            return svg_response(svg, Some(&cache));
        }
    };

    let cache_seconds = resolve_cache_seconds(
        query.get_js_int("cache_seconds"),
        cache_ttl::TOP_LANGS_CARD,
        state.config.cache_seconds_override,
    );
    let cache = card_cache_headers(cache_seconds, state.config.runtime_mode);

    let options = TopLanguagesCardOptions {
        common: CommonCardOptions {
            colors: query.color_overrides(),
            border_radius: query.get_single("border_radius").map(ToOwned::to_owned),
            locale,
            hide_border: query.get_bool("hide_border").unwrap_or(false),
            animation_policy: state.config.animation_policy(),
        },
        hide_title: query.get_bool("hide_title").unwrap_or(false),
        card_width: query.get_js_int_f64("card_width"),
        hide: parse_csv_param(&query, "hide"),
        layout,
        custom_title: query.get_single("custom_title").map(ToOwned::to_owned),
        langs_count: query.get_js_int("langs_count"),
        disable_animations: query.get_bool("disable_animations").unwrap_or(false),
        hide_progress: query.get_bool("hide_progress").unwrap_or(false),
        stats_format,
    };

    match render_top_languages(&top_langs, &options) {
        Ok(svg) => svg_response(svg, Some(&cache)),
        Err(err) => {
            let err_cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            svg_response(svg, Some(&err_cache))
        }
    }
}

/// Handler for `GET /api/wakatime` (`api/wakatime.js`).
pub(crate) async fn wakatime_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let username = query.get_single("username");

    if let Some(denied) = check_access(&state, username, AccessTarget::Wakatime, &query) {
        return denied;
    }

    let locale = match check_locale(&query, "Language not found") {
        LocaleCheck::Valid(loc) => loc,
        LocaleCheck::Invalid(resp) => return resp,
    };

    let api_domain = query.get_single("api_domain");
    let normalized_domain = api_domain
        .filter(|d| !d.is_empty())
        .map_or(DEFAULT_WAKATIME_API_DOMAIN, |d| {
            d.strip_suffix('/').unwrap_or(d)
        });
    if !state
        .config
        .wakatime_api_domains
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(normalized_domain))
    {
        let err = CardError::custom(ErrorKind::InvalidApiDomain, "api_domain is not allowed", None);
        let cache = error_cache_headers(&state.config);
        let svg = render_card_error_svg(&err, query.error_color_overrides());
        return svg_response(svg, Some(&cache));
    }

    let waka_stats =
        match fetch_wakatime_stats(state.http_client.as_ref(), username, api_domain).await {
            Ok(data) => data,
            Err(err) => {
                let cache = error_cache_headers(&state.config);
                let svg = render_card_error_svg(&err, query.error_color_overrides());
                return svg_response(svg, Some(&cache));
            }
        };

    let cache_seconds = resolve_cache_seconds(
        query.get_js_int("cache_seconds"),
        cache_ttl::WAKATIME_CARD,
        state.config.cache_seconds_override,
    );
    let cache = card_cache_headers(cache_seconds, state.config.runtime_mode);

    let line_height = if query.contains_key("line_height") {
        query.get_js_int("line_height").unwrap_or(25)
    } else {
        25
    };
    let hide_progress = query
        .get_single("hide_progress")
        .is_some_and(|v| !v.is_empty());
    let langs_count = query
        .get_single("langs_count")
        .filter(|v| !v.is_empty())
        .map(|raw| crate::fmt::parse_js_int(raw).unwrap_or(0));

    let options = WakatimeCardOptions {
        common: CommonCardOptions {
            colors: query.color_overrides(),
            border_radius: query.get_single("border_radius").map(ToOwned::to_owned),
            locale,
            hide_border: query.get_bool("hide_border").unwrap_or(false),
            animation_policy: state.config.animation_policy(),
        },
        hide_title: query.get_bool("hide_title").unwrap_or(false),
        hide: parse_csv_param(&query, "hide"),
        card_width: query.get_js_int_f64("card_width"),
        line_height,
        hide_progress,
        custom_title: query.get_single("custom_title").map(ToOwned::to_owned),
        layout: WakatimeLayout::from_query(query.get_single("layout")),
        langs_count,
        display_format: WakatimeDisplayFormat::from_query(query.get_single("display_format")),
        disable_animations: query.get_bool("disable_animations").unwrap_or(false),
    };

    match render_wakatime_card(&waka_stats, &options) {
        Ok(svg) => svg_response(svg, Some(&cache)),
        Err(err) => {
            let err_cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            svg_response(svg, Some(&err_cache))
        }
    }
}

/// Handler for `GET /api/gist` (`api/gist.js`).
pub(crate) async fn gist_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let id = query.get_single("id");

    if let Some(denied) = check_access(&state, id, AccessTarget::Gist, &query) {
        return denied;
    }

    let locale = match check_locale(&query, "Language not found") {
        LocaleCheck::Valid(loc) => loc,
        LocaleCheck::Invalid(resp) => return resp,
    };

    let gist_data = match fetch_gist(state.http_client.as_ref(), &state.config, id).await {
        Ok(data) => data,
        Err(err) => {
            let cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            return svg_response(svg, Some(&cache));
        }
    };

    let cache_seconds = resolve_cache_seconds(
        query.get_js_int("cache_seconds"),
        cache_ttl::GIST_CARD,
        state.config.cache_seconds_override,
    );
    let cache = card_cache_headers(cache_seconds, state.config.runtime_mode);

    let options = GistCardOptions {
        common: CommonCardOptions {
            colors: query.color_overrides(),
            border_radius: query.get_single("border_radius").map(ToOwned::to_owned),
            locale,
            hide_border: query.get_bool("hide_border").unwrap_or(false),
            animation_policy: state.config.animation_policy(),
        },
        show_owner: query.get_bool("show_owner").unwrap_or(false),
    };

    match render_gist_card(&gist_data, &options) {
        Ok(svg) => svg_response(svg, Some(&cache)),
        Err(err) => {
            let err_cache = error_cache_headers(&state.config);
            let svg = render_card_error_svg(&err, query.error_color_overrides());
            svg_response(svg, Some(&err_cache))
        }
    }
}

/// Handler for `GET /api/status/up` (`api/status/up.js`).
pub(crate) async fn status_up_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let query = QueryParams::from_option(raw_query.as_deref());
    let response_type =
        UptimeResponseType::from_query(query.get_single("type").filter(|s| !s.is_empty()));

    let pats_valid = check_uptime(state.http_client.as_ref(), &state.config).await;
    let outcome = if pats_valid {
        StatusCacheOutcome::Cacheable
    } else {
        StatusCacheOutcome::NoStore
    };
    let cache = status_cache_headers(outcome);

    let serialized = match response_type {
        UptimeResponseType::Shields => {
            let health = if pats_valid {
                InstanceHealth::Up
            } else {
                InstanceHealth::Down
            };
            serde_json::to_string(&shields_uptime_badge(health))
        }
        UptimeResponseType::Json => serde_json::to_string(&serde_json::json!({ "up": pats_valid })),
        UptimeResponseType::Boolean => serde_json::to_string(&pats_valid),
    };

    match serialized {
        Ok(body) => json_response(body, &cache),
        Err(err) => {
            tracing::error!(?err, "failed to serialize /api/status/up response");
            let err_cache = status_cache_headers(StatusCacheOutcome::NoStore);
            json_response(format!("Something went wrong: {err}"), &err_cache)
        }
    }
}

/// Handler for `GET /api/status/pat-info` (`api/status/pat-info.js`).
pub(crate) async fn status_pat_info_handler(
    State(state): State<AppState>,
    RawQuery(_raw_query): RawQuery,
) -> Response {
    match collect_pat_info(state.http_client.as_ref(), &state.config, Utc::now()).await {
        Ok(report) => match serde_json::to_string_pretty(&report) {
            Ok(body) => {
                let cache = status_cache_headers(StatusCacheOutcome::Cacheable);
                json_response(body, &cache)
            }
            Err(err) => {
                tracing::error!(?err, "failed to serialize /api/status/pat-info report");
                let err_cache = status_cache_headers(StatusCacheOutcome::NoStore);
                json_response(format!("Something went wrong: {err}"), &err_cache)
            }
        },
        Err(err) => {
            tracing::error!(?err, "collect_pat_info failed");
            let err_cache = status_cache_headers(StatusCacheOutcome::NoStore);
            json_response(err.into_status_message(), &err_cache)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use axum::body::to_bytes;
    use axum::http::Request;
    use tower::ServiceExt as _;

    use crate::config::{ApiToken, AppConfig, NamedPat, RuntimeMode};
    use crate::fetchers::http::{BoxFuture, HttpClient, HttpRequest, HttpResponse};
    use crate::http::{ROOT_REDIRECT_URL, build_router};

    use super::*;

    struct MockHttpClient {
        responses: Mutex<VecDeque<Result<HttpResponse, String>>>,
    }

    impl MockHttpClient {
        fn new(responses: Vec<Result<HttpResponse, String>>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
            }
        }
    }

    impl HttpClient for MockHttpClient {
        fn send(&self, _request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
            let item = {
                let mut queue = self.responses.lock().unwrap();
                if queue.len() > 1 {
                    queue.pop_front().unwrap()
                } else if let Some(front) = queue.front() {
                    front.clone()
                } else {
                    Ok(HttpResponse {
                        status: 200,
                        status_text: "OK".to_owned(),
                        body: "{}".to_owned(),
                    })
                }
            };
            let res = item.map_err(|msg| CardError::custom(ErrorKind::HttpTransport, msg, None));
            Box::pin(async move { res })
        }
    }

    fn test_app(responses: Vec<Result<HttpResponse, String>>) -> axum::Router {
        let cfg = AppConfig {
            pats: vec![
                NamedPat {
                    name: "PAT_1".to_owned(),
                    token: ApiToken::new("tok1"),
                },
                NamedPat {
                    name: "PAT_2".to_owned(),
                    token: ApiToken::new("tok2"),
                },
            ],
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        };
        build_router(AppState::new(cfg, MockHttpClient::new(responses)))
    }

    fn test_app_with_status(responses: Vec<Result<HttpResponse, String>>) -> axum::Router {
        let cfg = AppConfig {
            pats: vec![
                NamedPat {
                    name: "PAT_1".to_owned(),
                    token: ApiToken::new("tok1"),
                },
                NamedPat {
                    name: "PAT_2".to_owned(),
                    token: ApiToken::new("tok2"),
                },
            ],
            enable_status_endpoints: true,
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        };
        build_router(AppState::new(cfg, MockHttpClient::new(responses)))
    }

    async fn get_uri(app: axum::Router, uri: &str) -> (StatusCode, HeaderMap, String) {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn root_redirects_to_upstream_repo() {
        let app = test_app(vec![]);
        let (status, headers, _) = get_uri(app, "/").await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(headers["location"], ROOT_REDIRECT_URL);
    }

    #[tokio::test]
    async fn card_routes_enforce_access_control_and_locale_parity() {
        // Blacklisted username on /api
        let (status, headers, body) = get_uri(test_app(vec![]), "/api?username=renovate-bot").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert!(body.contains("This username is blacklisted"));
        assert!(body.contains("Please deploy your own instance"));
        assert!(!body.contains("https://tiny.one/readme-stats"));
        assert!(headers.get(CACHE_CONTROL).is_none());

        // Invalid locale on /api -> "Language not found"
        let (_, _, body) = get_uri(test_app(vec![]), "/api?username=alice&locale=asdf").await;
        assert!(body.contains("Something went wrong"));
        assert!(body.contains("Language not found"));

        // Invalid locale on /api/top-langs -> "Locale not found"
        let (_, _, body) = get_uri(
            test_app(vec![]),
            "/api/top-langs?username=alice&locale=asdf",
        )
        .await;
        assert!(body.contains("Something went wrong"));
        assert!(body.contains("Locale not found"));

        // Invalid or duplicate layout on /api/top-langs
        let (_, _, body) = get_uri(
            test_app(vec![]),
            "/api/top-langs?username=alice&layout=pie&layout=compact",
        )
        .await;
        assert!(body.contains("Incorrect layout input"));

        let (_, _, body) =
            get_uri(test_app(vec![]), "/api/top-langs?username=alice&layout=bad").await;
        assert!(body.contains("Incorrect layout input"));

        // Invalid stats_format on /api/top-langs
        let (_, _, body) = get_uri(
            test_app(vec![]),
            "/api/top-langs?username=alice&stats_format=invalid",
        )
        .await;
        assert!(body.contains("Incorrect stats_format input"));
    }

    #[tokio::test]
    async fn card_routes_return_error_svg_with_error_cache_on_missing_params() {
        let (status, headers, body) = get_uri(test_app(vec![]), "/api/pin").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert_eq!(
            headers[CACHE_CONTROL],
            "max-age=600, s-maxage=600, stale-while-revalidate=86400"
        );
        assert!(body.contains("Missing params"));
        assert!(!body.contains("https://tiny.one/readme-stats"));

        let (_, headers, body) = get_uri(test_app(vec![]), "/api/gist").await;
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert!(body.contains("/api/gist?id=GIST_ID"));
    }

    #[tokio::test]
    async fn status_up_handler_matches_all_types_and_cache_headers() {
        let ok_resp = Ok(HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{"data":{"rateLimit":{"remaining":4986}}}"#.to_owned(),
        });

        let (status, headers, body) =
            get_uri(test_app_with_status(vec![ok_resp.clone()]), "/api/status/up").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "max-age=0, s-maxage=300");
        assert_eq!(body, "true");

        let (_, _, body) = get_uri(
            test_app_with_status(vec![ok_resp.clone()]),
            "/api/status/up?type=json",
        )
        .await;
        assert_eq!(body, r#"{"up":true}"#);

        let (_, _, body) = get_uri(
            test_app_with_status(vec![ok_resp]),
            "/api/status/up?type=shields",
        )
        .await;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({
                "schemaVersion": 1,
                "label": "Public Instance",
                "message": "up",
                "color": "brightgreen",
                "isError": true
            })
        );

        let fail_resp = Err("Network Error".to_owned());
        let (_, headers, body) = get_uri(
            test_app_with_status(vec![fail_resp]),
            "/api/status/up?type=json",
        )
        .await;
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "no-store");
        assert_eq!(body, r#"{"up":false}"#);
    }

    #[tokio::test]
    async fn status_pat_info_handler_returns_pretty_json_and_error_fallback() {
        let ok_resp = Ok(HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{"data":{"rateLimit":{"remaining":4986}}}"#.to_owned(),
        });
        let (status, headers, body) =
            get_uri(test_app_with_status(vec![ok_resp]), "/api/status/pat-info").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "max-age=0, s-maxage=300");
        assert!(body.contains("  \"validPATs\": [\n    \"PAT_1\",\n    \"PAT_2\"\n  ],"));

        let fail_resp = Err("Network Error".to_owned());
        let (_, headers, body) = get_uri(
            test_app_with_status(vec![fail_resp]),
            "/api/status/pat-info",
        )
        .await;
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "no-store");
        assert_eq!(body, "Something went wrong: Network Error");
    }

    #[tokio::test]
    async fn invalid_non_bg_gradient_color_still_renders_error_svg() {
        let (status, headers, body) =
            get_uri(test_app(vec![]), "/api?username=&title_color=90,fff,000").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert!(body.contains("<svg"));
        assert!(body.contains("Missing params"));

        let (status, _, body) = get_uri(
            test_app(vec![]),
            "/api/top-langs?username=alice&layout=bad&title_color=90,fff,000",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<svg"));
        assert!(body.contains("Incorrect layout input"));
    }

    #[tokio::test]
    async fn wakatime_matches_js_raw_hide_progress_and_langs_count_coercion() {
        let waka_resp = Ok(HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{
              "data": {
                "languages": [
                  { "name": "Rust", "text": "12 hrs 30 mins", "percent": 75.5, "hours": 12, "minutes": 30, "digital": "12:30", "total_seconds": 45000.0 },
                  { "name": "TypeScript", "text": "4 hrs 5 mins", "percent": 24.5, "hours": 4, "minutes": 5, "digital": "4:05", "total_seconds": 14700.0 }
                ],
                "range": "last_7_days",
                "is_coding_activity_visible": true,
                "is_other_usage_visible": true,
                "username": "ffflabs"
              }
            }"#
            .to_owned(),
        });

        // Raw truthiness: `?hide_progress=false` is a non-empty string -> truthy -> literal `null`.
        let (_, _, body_false) = get_uri(
            test_app(vec![waka_resp.clone()]),
            "/api/wakatime?username=ffflabs&hide_progress=false",
        )
        .await;
        assert!(body_false.contains(">12 hrs 30 mins</text>\n      null\n"));

        // Raw slice: `?langs_count=abc` -> `slice(0, "abc")` -> empty language list.
        let (_, _, body_abc) = get_uri(
            test_app(vec![waka_resp]),
            "/api/wakatime?username=ffflabs&langs_count=abc",
        )
        .await;
        assert!(body_abc.contains("No coding activity this week"));
    }
}
