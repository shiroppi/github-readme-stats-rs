//! Runtime configuration, access-control guards, and HTTP cache policies.
//!
//! Centralizes environment-backed configuration (`PAT_*`, `WHITELIST`,
//! `GIST_WHITELIST`, `EXCLUDE_REPO`, `CACHE_SECONDS`, `FETCH_MULTI_PAGE_STARS`,
//! `ENABLE_STATUS_ENDPOINTS`, `WAKATIME_API_DOMAINS`, `NODE_ENV`) so library
//! functions stay free of hidden global state.

use std::collections::BTreeMap;
use std::fmt;

use crate::error::ACCESS_DENIED_SECONDARY_MESSAGE;
use crate::fmt::parse_js_int;

/// Default allowed `WakaTime` API domain when `WAKATIME_API_DOMAINS` is unset or empty.
pub(crate) const DEFAULT_WAKATIME_API_DOMAIN: &str = "wakatime.com";

/// Built-in blacklisted GitHub usernames when no `WHITELIST` is configured.
pub const DEFAULT_BLACKLIST: &[&str] = &[
    "renovate-bot",
    "technote-space",
    "sw-yx",
    "YourUsername",
    "[YourUsername]",
];

/// Common cache duration constants in seconds.
pub mod durations {
    /// 60 seconds.
    pub const ONE_MINUTE: i64 = 60;
    /// 5 minutes in seconds (status endpoint rate-limit window).
    pub const FIVE_MINUTES: i64 = 5 * ONE_MINUTE;
    /// 10 minutes in seconds (error SVG cache TTL).
    pub const TEN_MINUTES: i64 = 10 * ONE_MINUTE;
    /// 15 minutes in seconds.
    pub const FIFTEEN_MINUTES: i64 = 15 * ONE_MINUTE;
    /// 30 minutes in seconds.
    pub const THIRTY_MINUTES: i64 = 30 * ONE_MINUTE;

    /// 1 hour in seconds.
    const ONE_HOUR: i64 = 60 * ONE_MINUTE;
    /// 2 hours in seconds.
    pub const TWO_HOURS: i64 = 2 * ONE_HOUR;
    /// 4 hours in seconds.
    pub const FOUR_HOURS: i64 = 4 * ONE_HOUR;
    /// 6 hours in seconds.
    pub const SIX_HOURS: i64 = 6 * ONE_HOUR;
    /// 8 hours in seconds.
    pub const EIGHT_HOURS: i64 = 8 * ONE_HOUR;
    /// 12 hours in seconds.
    pub const TWELVE_HOURS: i64 = 12 * ONE_HOUR;

    /// 1 day in seconds.
    pub const ONE_DAY: i64 = 24 * ONE_HOUR;
    /// 2 days in seconds.
    pub const TWO_DAY: i64 = 2 * ONE_DAY;
    /// 6 days in seconds.
    pub const SIX_DAY: i64 = 6 * ONE_DAY;
    /// 10 days in seconds.
    pub const TEN_DAY: i64 = 10 * ONE_DAY;
}

/// Cache TTL bounds (`default`, `min`, `max`) for a card endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheTtlPolicy {
    /// Default cache duration in seconds.
    pub default: i64,
    /// Minimum allowed cache duration in seconds.
    pub min: i64,
    /// Maximum allowed cache duration in seconds.
    pub max: i64,
}

/// Cache TTL presets per card endpoint matching `CACHE_TTL`.
pub mod cache_ttl {
    use super::{CacheTtlPolicy, durations};

    /// Cache bounds for `/api` (stats card).
    pub const STATS_CARD: CacheTtlPolicy = CacheTtlPolicy {
        default: durations::ONE_DAY,
        min: durations::TWELVE_HOURS,
        max: durations::TWO_DAY,
    };
    /// Cache bounds for `/api/top-langs`.
    pub const TOP_LANGS_CARD: CacheTtlPolicy = CacheTtlPolicy {
        default: durations::SIX_DAY,
        min: durations::TWO_DAY,
        max: durations::TEN_DAY,
    };
    /// Cache bounds for `/api/pin`.
    pub const PIN_CARD: CacheTtlPolicy = CacheTtlPolicy {
        default: durations::TEN_DAY,
        min: durations::ONE_DAY,
        max: durations::TEN_DAY,
    };
    /// Cache bounds for `/api/gist`.
    pub const GIST_CARD: CacheTtlPolicy = CacheTtlPolicy {
        default: durations::TWO_DAY,
        min: durations::ONE_DAY,
        max: durations::TEN_DAY,
    };
    /// Cache bounds for `/api/wakatime`.
    pub const WAKATIME_CARD: CacheTtlPolicy = CacheTtlPolicy {
        default: durations::ONE_DAY,
        min: durations::TWELVE_HOURS,
        max: durations::TWO_DAY,
    };
    /// Cache duration for rendered error SVG responses.
    pub const ERROR: i64 = durations::TEN_MINUTES;
    /// Cache duration for status endpoints (`/api/status/up`, `/api/status/pat-info`).
    pub const STATUS_RATE_LIMIT_SECONDS: i64 = durations::FIVE_MINUTES;
}

/// Secret-redacting wrapper around a GitHub Personal Access Token.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiToken(String);

impl ApiToken {
    /// Wraps a raw token string.
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// Exposes the raw token string for constructing `Authorization` headers.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiToken([redacted])")
    }
}

/// A named GitHub PAT entry discovered from environment variables (`PAT_1`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPat {
    /// Environment variable name (e.g. `"PAT_1"`).
    pub name: String,
    /// Token value (redacted in `Debug`).
    pub token: ApiToken,
}

/// Controls whether SVG CSS `@keyframes` animations are emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum AnimationPolicy {
    /// Emit `@keyframes` animations (standard production behavior).
    #[default]
    IncludeKeyframes,
    /// Omit `@keyframes` blocks (matches `NODE_ENV=test` in Jest snapshots).
    OmitKeyframesForTest,
}

/// Environment runtime mode corresponding to `NODE_ENV`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RuntimeMode {
    /// Production or unspecified `NODE_ENV`.
    #[default]
    Production,
    /// `NODE_ENV=development` (disables HTTP caching).
    Development,
    /// `NODE_ENV=test` (enables test retry limit `7` and omits keyframe CSS).
    Test,
}

/// Application configuration loaded once at startup or supplied in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    /// Numbered PAT entries sorted or stored by name (`PAT_*`).
    pub pats: Vec<NamedPat>,
    /// Optional `WHITELIST` username allowlist.
    pub whitelist: Option<Vec<String>>,
    /// Optional `GIST_WHITELIST` gist ID allowlist.
    pub gist_whitelist: Option<Vec<String>>,
    /// Global `EXCLUDE_REPO` repository names.
    pub exclude_repositories: Vec<String>,
    /// Optional global `CACHE_SECONDS` override.
    pub cache_seconds_override: Option<i64>,
    /// Whether `FETCH_MULTI_PAGE_STARS` is `"true"`.
    pub fetch_multi_page_stars: bool,
    /// Whether `ENABLE_STATUS_ENDPOINTS` is `"true"` (exposes `/api/status/*`).
    pub enable_status_endpoints: bool,
    /// Allowed `WakaTime` API domains (`WAKATIME_API_DOMAINS`), defaulting to `["wakatime.com"]`.
    pub wakatime_api_domains: Vec<String>,
    /// Runtime environment (`NODE_ENV`).
    pub runtime_mode: RuntimeMode,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            pats: Vec::new(),
            whitelist: None,
            gist_whitelist: None,
            exclude_repositories: Vec::new(),
            cache_seconds_override: None,
            fetch_multi_page_stars: false,
            enable_status_endpoints: false,
            wakatime_api_domains: vec![DEFAULT_WAKATIME_API_DOMAIN.to_owned()],
            runtime_mode: RuntimeMode::default(),
        }
    }
}

impl AppConfig {
    /// Loads configuration from process environment variables.
    ///
    /// Mirrors `src/common/envs.js`, `src/common/retryer.js`,
    /// `src/common/cache.js`, `src/fetchers/stats.js`, and
    /// `api/status/pat-info.js`.
    pub fn from_env() -> Self {
        Self::from_env_iter(std::env::vars())
    }

    /// Loads configuration from an arbitrary `(key, value)` iterator (for tests).
    pub fn from_env_iter<I, K, V>(vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut raw_pats: BTreeMap<String, String> = BTreeMap::new();
        let mut whitelist = None;
        let mut gist_whitelist = None;
        let mut exclude_repositories = Vec::new();
        let mut cache_seconds_override = None;
        let mut fetch_multi_page_stars = false;
        let mut enable_status_endpoints = false;
        let mut wakatime_api_domains = vec![DEFAULT_WAKATIME_API_DOMAIN.to_owned()];
        let mut runtime_mode = RuntimeMode::Production;

        for (k, v) in vars {
            let key = k.into();
            let val = v.into();
            if is_pat_env_key(&key) {
                raw_pats.insert(key, val);
                continue;
            }
            match key.as_str() {
                "WHITELIST" if !val.is_empty() => {
                    whitelist = Some(val.split(',').map(ToOwned::to_owned).collect());
                }
                "GIST_WHITELIST" if !val.is_empty() => {
                    gist_whitelist = Some(val.split(',').map(ToOwned::to_owned).collect());
                }
                "EXCLUDE_REPO" if !val.is_empty() => {
                    exclude_repositories = val.split(',').map(ToOwned::to_owned).collect();
                }
                "CACHE_SECONDS" if !val.is_empty() => {
                    cache_seconds_override = parse_js_int(&val);
                }
                "FETCH_MULTI_PAGE_STARS" => {
                    fetch_multi_page_stars = val == "true";
                }
                "ENABLE_STATUS_ENDPOINTS" => {
                    enable_status_endpoints = val == "true";
                }
                "WAKATIME_API_DOMAINS" => {
                    wakatime_api_domains = if val.is_empty() {
                        vec![DEFAULT_WAKATIME_API_DOMAIN.to_owned()]
                    } else {
                        val.split(',').map(ToOwned::to_owned).collect()
                    };
                }
                "NODE_ENV" => {
                    runtime_mode = match val.as_str() {
                        "development" => RuntimeMode::Development,
                        "test" => RuntimeMode::Test,
                        _ => RuntimeMode::Production,
                    };
                }
                _ => {}
            }
        }

        let pats = raw_pats
            .into_iter()
            .map(|(name, token)| NamedPat {
                name,
                token: ApiToken::new(token),
            })
            .collect();

        Self {
            pats,
            whitelist,
            gist_whitelist,
            exclude_repositories,
            cache_seconds_override,
            fetch_multi_page_stars,
            enable_status_endpoints,
            wakatime_api_domains,
            runtime_mode,
        }
    }

    /// Returns the retry ceiling (`RETRIES`) for GitHub API PAT rotation.
    pub fn retry_limit(&self) -> usize {
        if self.runtime_mode == RuntimeMode::Test {
            7
        } else {
            self.pats.len()
        }
    }

    /// Looks up token for 0-based retry index `retries` (`PAT_${retries + 1}`).
    pub fn pat_for_retry(&self, retry_index: usize) -> Option<&ApiToken> {
        let key = format!("PAT_{}", retry_index + 1);
        self.pats.iter().find(|p| p.name == key).map(|p| &p.token)
    }

    /// Returns the animation policy implied by `runtime_mode`.
    pub const fn animation_policy(&self) -> AnimationPolicy {
        match self.runtime_mode {
            RuntimeMode::Test => AnimationPolicy::OmitKeyframesForTest,
            RuntimeMode::Production | RuntimeMode::Development => AnimationPolicy::IncludeKeyframes,
        }
    }
}

/// Checks `^PAT_\d+$` semantics: starts with `"PAT_"` followed by a non-empty ASCII digit suffix.
///
/// Intentionally stricter than the upstream JS `/PAT_\d*$/` regex for operator-env hygiene.
fn is_pat_env_key(key: &str) -> bool {
    key.strip_prefix("PAT_")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

/// Target resource category checked by [`guard_access`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessTarget {
    /// GitHub username (`/api`, `/api/pin`, `/api/top-langs`).
    Username,
    /// GitHub gist ID (`/api/gist`).
    Gist,
    /// `WakaTime` username (`/api/wakatime`).
    Wakatime,
}

/// Outcome of an access-control check (`guardAccess`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessDecision {
    /// Request is allowed to proceed.
    Allowed,
    /// Request is blocked; includes primary and secondary error card messages.
    Denied {
        /// Primary error message (`"This username is blacklisted"`, etc.).
        message: &'static str,
        /// Secondary error message (`"Please deploy your own instance"`).
        secondary_message: &'static str,
    },
}

const NOT_WHITELISTED_USERNAME_MESSAGE: &str = "This username is not whitelisted";
const NOT_WHITELISTED_GIST_MESSAGE: &str = "This gist ID is not whitelisted";
const BLACKLISTED_MESSAGE: &str = "This username is blacklisted";

/// Evaluates `WHITELIST`, `GIST_WHITELIST`, and `DEFAULT_BLACKLIST` access rules.
pub fn guard_access(config: &AppConfig, id: Option<&str>, target: AccessTarget) -> AccessDecision {
    let current_whitelist = match target {
        AccessTarget::Gist => config.gist_whitelist.as_deref(),
        AccessTarget::Username | AccessTarget::Wakatime => config.whitelist.as_deref(),
    };
    let not_whitelisted_msg = match target {
        AccessTarget::Gist => NOT_WHITELISTED_GIST_MESSAGE,
        AccessTarget::Username | AccessTarget::Wakatime => NOT_WHITELISTED_USERNAME_MESSAGE,
    };

    if let Some(allowlist) = current_whitelist {
        let is_allowed = id.is_some_and(|value| allowlist.iter().any(|entry| entry == value));
        if !is_allowed {
            return AccessDecision::Denied {
                message: not_whitelisted_msg,
                secondary_message: ACCESS_DENIED_SECONDARY_MESSAGE,
            };
        }
    }

    if target == AccessTarget::Username
        && current_whitelist.is_none()
        && id.is_some_and(|value| DEFAULT_BLACKLIST.contains(&value))
    {
        return AccessDecision::Denied {
            message: BLACKLISTED_MESSAGE,
            secondary_message: ACCESS_DENIED_SECONDARY_MESSAGE,
        };
    }

    AccessDecision::Allowed
}

/// Computed HTTP cache headers matching `setCacheHeaders` / `setErrorCacheHeaders`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheHeaders {
    /// `Cache-Control` header value.
    pub cache_control: String,
    /// Optional `Pragma` header value (`"no-cache"` when disabled).
    pub pragma: Option<&'static str>,
    /// Optional `Expires` header value (`"0"` when disabled).
    pub expires: Option<&'static str>,
}

/// Resolves cache TTL seconds from requested query value, policy bounds, and `CACHE_SECONDS`.
pub fn resolve_cache_seconds(
    requested: Option<i64>,
    policy: CacheTtlPolicy,
    env_override: Option<i64>,
) -> i64 {
    let clamped = requested
        .unwrap_or(policy.default)
        .clamp(policy.min, policy.max);
    env_override.unwrap_or(clamped)
}

/// Returns cache-disabling headers matching `disableCaching` in `src/common/cache.js`.
fn disabled_cache_headers() -> CacheHeaders {
    CacheHeaders {
        cache_control: "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0".to_owned(),
        pragma: Some("no-cache"),
        expires: Some("0"),
    }
}

/// Builds cache headers for a successful card response.
pub fn card_cache_headers(cache_seconds: i64, runtime_mode: RuntimeMode) -> CacheHeaders {
    if cache_seconds < 1 || runtime_mode == RuntimeMode::Development {
        return disabled_cache_headers();
    }

    CacheHeaders {
        cache_control: format!(
            "max-age={cache_seconds}, s-maxage={cache_seconds}, stale-while-revalidate={}",
            durations::ONE_DAY
        ),
        pragma: None,
        expires: None,
    }
}

/// Builds cache headers for an error SVG card response.
pub fn error_cache_headers(config: &AppConfig) -> CacheHeaders {
    if config.cache_seconds_override.is_some_and(|s| s < 1)
        || config.runtime_mode == RuntimeMode::Development
    {
        return disabled_cache_headers();
    }

    CacheHeaders {
        cache_control: format!(
            "max-age={}, s-maxage={}, stale-while-revalidate={}",
            cache_ttl::ERROR,
            cache_ttl::ERROR,
            durations::ONE_DAY
        ),
        pragma: None,
        expires: None,
    }
}

/// Probe outcome for status endpoint cache header selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StatusCacheOutcome {
    /// Upstream probe succeeded; cache for 5 minutes.
    Cacheable,
    /// Upstream probe failed; emit `no-store`.
    NoStore,
}

/// Builds cache headers for status endpoints (`/api/status/up`, `/api/status/pat-info`).
pub fn status_cache_headers(outcome: StatusCacheOutcome) -> CacheHeaders {
    match outcome {
        StatusCacheOutcome::Cacheable => CacheHeaders {
            cache_control: format!(
                "max-age=0, s-maxage={}",
                cache_ttl::STATUS_RATE_LIMIT_SECONDS
            ),
            pragma: None,
            expires: None,
        },
        StatusCacheOutcome::NoStore => CacheHeaders {
            cache_control: "no-store".to_owned(),
            pragma: None,
            expires: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_access_blacklist_applies_only_to_username_when_whitelist_is_none() {
        let cfg = AppConfig::default();

        for blocked in DEFAULT_BLACKLIST {
            assert_eq!(
                guard_access(&cfg, Some(blocked), AccessTarget::Username),
                AccessDecision::Denied {
                    message: "This username is blacklisted",
                    secondary_message: "Please deploy your own instance",
                }
            );
            assert_eq!(
                guard_access(&cfg, Some(blocked), AccessTarget::Wakatime),
                AccessDecision::Allowed
            );
            assert_eq!(
                guard_access(&cfg, Some(blocked), AccessTarget::Gist),
                AccessDecision::Allowed
            );
        }

        assert_eq!(
            guard_access(&cfg, Some("anuraghazra"), AccessTarget::Username),
            AccessDecision::Allowed
        );
        assert_eq!(
            guard_access(&cfg, None, AccessTarget::Username),
            AccessDecision::Allowed
        );
    }

    #[test]
    fn guard_access_whitelist_overrides_blacklist_and_blocks_missing_or_empty_ids() {
        let cfg = AppConfig {
            whitelist: Some(vec!["anuraghazra".to_owned(), "renovate-bot".to_owned()]),
            gist_whitelist: Some(vec!["bbfce31e0217a3689c8d961a356cb10d".to_owned()]),
            ..AppConfig::default()
        };

        assert_eq!(
            guard_access(&cfg, Some("renovate-bot"), AccessTarget::Username),
            AccessDecision::Allowed
        );
        assert_eq!(
            guard_access(&cfg, Some("anuraghazra"), AccessTarget::Wakatime),
            AccessDecision::Allowed
        );
        assert_eq!(
            guard_access(&cfg, Some("other"), AccessTarget::Username),
            AccessDecision::Denied {
                message: "This username is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );
        assert_eq!(
            guard_access(&cfg, Some(""), AccessTarget::Username),
            AccessDecision::Denied {
                message: "This username is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );
        assert_eq!(
            guard_access(&cfg, None, AccessTarget::Wakatime),
            AccessDecision::Denied {
                message: "This username is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );

        assert_eq!(
            guard_access(
                &cfg,
                Some("bbfce31e0217a3689c8d961a356cb10d"),
                AccessTarget::Gist
            ),
            AccessDecision::Allowed
        );
        assert_eq!(
            guard_access(&cfg, Some("wrong-gist"), AccessTarget::Gist),
            AccessDecision::Denied {
                message: "This gist ID is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );
        assert_eq!(
            guard_access(&cfg, None, AccessTarget::Gist),
            AccessDecision::Denied {
                message: "This gist ID is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );
    }

    #[test]
    fn guard_access_empty_whitelist_blocks_everything() {
        let cfg = AppConfig {
            whitelist: Some(Vec::new()),
            ..AppConfig::default()
        };
        assert_eq!(
            guard_access(&cfg, Some("anuraghazra"), AccessTarget::Username),
            AccessDecision::Denied {
                message: "This username is not whitelisted",
                secondary_message: "Please deploy your own instance",
            }
        );
    }

    #[test]
    fn resolve_cache_seconds_matches_api_test_cases() {
        assert_eq!(
            resolve_cache_seconds(None, cache_ttl::STATS_CARD, None),
            durations::ONE_DAY
        );
        assert_eq!(
            resolve_cache_seconds(Some(durations::TWELVE_HOURS), cache_ttl::STATS_CARD, None),
            durations::TWELVE_HOURS
        );
        assert_eq!(
            resolve_cache_seconds(Some(200_000), cache_ttl::STATS_CARD, None),
            cache_ttl::STATS_CARD.max
        );
        assert_eq!(
            resolve_cache_seconds(Some(0), cache_ttl::STATS_CARD, None),
            cache_ttl::STATS_CARD.min
        );
        assert_eq!(
            resolve_cache_seconds(Some(-10_000), cache_ttl::STATS_CARD, None),
            cache_ttl::STATS_CARD.min
        );
        assert_eq!(
            resolve_cache_seconds(Some(200_000), cache_ttl::STATS_CARD, Some(10_000)),
            10_000
        );
        assert_eq!(
            resolve_cache_seconds(Some(200_000), cache_ttl::STATS_CARD, Some(0)),
            0
        );
    }

    #[test]
    fn card_cache_headers_match_js_contract() {
        let headers = card_cache_headers(durations::ONE_DAY, RuntimeMode::Production);
        assert_eq!(
            headers,
            CacheHeaders {
                cache_control: "max-age=86400, s-maxage=86400, stale-while-revalidate=86400"
                    .to_owned(),
                pragma: None,
                expires: None,
            }
        );

        let zero_headers = card_cache_headers(0, RuntimeMode::Production);
        assert_eq!(
            zero_headers,
            CacheHeaders {
                cache_control: "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0"
                    .to_owned(),
                pragma: Some("no-cache"),
                expires: Some("0"),
            }
        );

        let negative_headers = card_cache_headers(-5, RuntimeMode::Test);
        assert_eq!(negative_headers, zero_headers);

        let dev_headers = card_cache_headers(durations::ONE_DAY, RuntimeMode::Development);
        assert_eq!(dev_headers, zero_headers);
    }

    #[test]
    fn error_cache_headers_match_js_contract() {
        let prod_cfg = AppConfig::default();
        assert_eq!(
            error_cache_headers(&prod_cfg),
            CacheHeaders {
                cache_control: "max-age=600, s-maxage=600, stale-while-revalidate=86400".to_owned(),
                pragma: None,
                expires: None,
            }
        );

        let positive_override = AppConfig {
            cache_seconds_override: Some(10_000),
            ..AppConfig::default()
        };
        assert_eq!(
            error_cache_headers(&positive_override),
            error_cache_headers(&prod_cfg)
        );

        let zero_override = AppConfig {
            cache_seconds_override: Some(0),
            ..AppConfig::default()
        };
        assert_eq!(
            error_cache_headers(&zero_override),
            CacheHeaders {
                cache_control: "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0"
                    .to_owned(),
                pragma: Some("no-cache"),
                expires: Some("0"),
            }
        );

        let dev_cfg = AppConfig {
            runtime_mode: RuntimeMode::Development,
            ..AppConfig::default()
        };
        assert_eq!(
            error_cache_headers(&dev_cfg),
            error_cache_headers(&zero_override)
        );
    }

    #[test]
    fn is_pat_env_key_matches_strict_prefix_and_digits() {
        assert!(is_pat_env_key("PAT_1"));
        assert!(is_pat_env_key("PAT_12"));

        assert!(!is_pat_env_key("PAT_"));
        assert!(!is_pat_env_key("FOO_PAT_1"));
        assert!(!is_pat_env_key("PAT_A"));
        assert!(!is_pat_env_key("PAT_1A"));
    }

    #[test]
    fn app_config_from_env_iter_parses_all_fields() {
        let cfg = AppConfig::from_env_iter([
            ("PAT_1", "tok1"),
            ("PAT_2", "tok2"),
            ("PAT_", "tok0"),
            ("FOO_PAT_1", "ignored_prefix"),
            ("PAT_A", "ignored_alpha"),
            ("PAT_1A", "ignored_alnum"),
            ("PAT_NOT_A_NUM", "ignored"),
            ("WHITELIST", "alice,bob"),
            ("GIST_WHITELIST", "g1"),
            ("EXCLUDE_REPO", "r1,r2"),
            ("CACHE_SECONDS", "123px"),
            ("FETCH_MULTI_PAGE_STARS", "true"),
            ("ENABLE_STATUS_ENDPOINTS", "true"),
            ("WAKATIME_API_DOMAINS", "wakatime.com,wakapi.dev"),
            ("NODE_ENV", "development"),
        ]);

        assert_eq!(cfg.pats.len(), 2);
        assert_eq!(cfg.retry_limit(), 2);
        assert_eq!(cfg.pat_for_retry(0).map(ApiToken::as_str), Some("tok1"));
        assert_eq!(cfg.pat_for_retry(1).map(ApiToken::as_str), Some("tok2"));
        assert_eq!(cfg.pat_for_retry(2), None);
        assert_eq!(
            cfg.whitelist,
            Some(vec!["alice".to_owned(), "bob".to_owned()])
        );
        assert_eq!(cfg.gist_whitelist, Some(vec!["g1".to_owned()]));
        assert_eq!(
            cfg.exclude_repositories,
            vec!["r1".to_owned(), "r2".to_owned()]
        );
        assert_eq!(cfg.cache_seconds_override, Some(123));
        assert!(cfg.fetch_multi_page_stars);
        assert!(cfg.enable_status_endpoints);
        assert_eq!(
            cfg.wakatime_api_domains,
            vec!["wakatime.com".to_owned(), "wakapi.dev".to_owned()]
        );
        assert_eq!(cfg.runtime_mode, RuntimeMode::Development);
        assert_eq!(cfg.animation_policy(), AnimationPolicy::IncludeKeyframes);
    }

    #[test]
    fn enable_status_endpoints_defaults_false_and_requires_exact_true() {
        assert!(!AppConfig::default().enable_status_endpoints);
        assert!(
            !AppConfig::from_env_iter(std::iter::empty::<(&str, &str)>()).enable_status_endpoints
        );

        for val in ["false", "0", "1", "TRUE", "True", "yes", ""] {
            let cfg = AppConfig::from_env_iter([("ENABLE_STATUS_ENDPOINTS", val)]);
            assert!(
                !cfg.enable_status_endpoints,
                "expected ENABLE_STATUS_ENDPOINTS={val:?} to keep status endpoints disabled"
            );
        }

        let enabled = AppConfig::from_env_iter([("ENABLE_STATUS_ENDPOINTS", "true")]);
        assert!(enabled.enable_status_endpoints);
    }

    #[test]
    fn wakatime_api_domains_defaults_and_parses_csv_override() {
        assert_eq!(
            AppConfig::default().wakatime_api_domains,
            vec!["wakatime.com".to_owned()]
        );

        let unset = AppConfig::from_env_iter(std::iter::empty::<(&str, &str)>());
        assert_eq!(unset.wakatime_api_domains, vec!["wakatime.com".to_owned()]);

        let empty = AppConfig::from_env_iter([("WAKATIME_API_DOMAINS", "")]);
        assert_eq!(empty.wakatime_api_domains, vec!["wakatime.com".to_owned()]);

        let custom = AppConfig::from_env_iter([(
            "WAKATIME_API_DOMAINS",
            "wakatime.com,wakapi.dev,waka.internal:8443",
        )]);
        assert_eq!(
            custom.wakatime_api_domains,
            vec![
                "wakatime.com".to_owned(),
                "wakapi.dev".to_owned(),
                "waka.internal:8443".to_owned(),
            ]
        );
    }
}
