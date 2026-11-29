//! GitHub README Stats library crate.
//!
//! Provides SVG card renderers, rank calculation, color/locale/formatting helpers,
//! async GitHub/`WakaTime` fetchers, and an [`axum::Router`] builder for serving
//! the HTTP API endpoints.

#![forbid(unsafe_code)]

mod assets;
mod cards;
mod config;
mod error;
mod fetchers;
mod fmt;
mod http;
mod rank;
mod svg;

pub use crate::assets::i18n::{
    AVAILABLE_LOCALES, FALLBACK_LOCALE, LONG_LOCALES, TranslationKey, Translator,
    is_locale_available, is_long_locale,
};
pub use crate::assets::languages::{
    DEFAULT_LANGUAGE_COLOR, language_color, language_color_or_default,
};
pub use crate::assets::themes::{ThemePalette, default_theme, find_theme, theme_names};
pub use crate::cards::gist::{GistCardOptions, HEADER_MAX_LENGTH, render_gist_card};
pub use crate::cards::repo::{RepoCardOptions, render_repo_card};
pub use crate::cards::stats::{StatsCardOptions, render_stats_card};
pub use crate::cards::top_languages::{
    ProgressVisibility, TopLanguagesCardOptions, TrimmedLanguages, default_langs_count_by_layout,
    render_top_languages, trim_top_languages,
};
pub use crate::cards::wakatime::{WakatimeCardOptions, render_wakatime_card};
pub use crate::cards::{
    CommonCardOptions, NumberFormat, RankIconStyle, TopLangLayout, TopLangStatsFormat,
    WakatimeDisplayFormat, WakatimeLayout,
};
pub use crate::config::{
    AccessDecision, AccessTarget, AnimationPolicy, ApiToken, AppConfig, CacheHeaders,
    CacheTtlPolicy, DEFAULT_BLACKLIST, NamedPat, RuntimeMode, StatusCacheOutcome, cache_ttl,
    card_cache_headers, durations, error_cache_headers, guard_access, resolve_cache_seconds,
    status_cache_headers,
};
pub use crate::error::{AppError, CardError, ErrorKind};
pub use crate::fetchers::gist::{GistData, fetch_gist};
pub use crate::fetchers::http::{
    BoxFuture, HttpClient, HttpRequest, HttpResponse, ReqwestHttpClient,
};
pub use crate::fetchers::repo::{RepoPrimaryLanguage, RepositoryData, fetch_repo};
pub use crate::fetchers::stats::{
    FetchStatsRequest, StatsData, fetch_stats, is_valid_github_username,
};
pub use crate::fetchers::status::{
    InstanceHealth, PatDetail, PatGraphqlErrorDetail, PatInfoReport, ShieldsResponse,
    UptimeResponseType, check_uptime, collect_pat_info, shields_uptime_badge,
};
pub use crate::fetchers::top_languages::{
    FetchTopLanguagesRequest, LanguageStat, TopLanguagesMap, fetch_top_languages,
};
pub use crate::fetchers::wakatime::{WakatimeData, WakatimeLanguage, fetch_wakatime_stats};
pub use crate::fmt::{
    Background, CardColors, ColorOverrides, chunk_array, clamp_value, date_diff_minutes,
    encode_attribute, encode_html, format_bytes, format_js_number, is_valid_gradient,
    is_valid_hex_color, js_to_fixed, k_formatter, lowercase_trim, measure_text, parse_array,
    parse_boolean, parse_emojis, parse_js_int, resolve_card_colors, wrap_text_multiline,
};
pub use crate::http::{AppState, ROOT_REDIRECT_URL, build_router};
pub use crate::rank::{Rank, RankInput, calculate_rank};
pub use crate::svg::{
    Card, ERROR_CARD_WIDTH, ErrorRenderOptions, FlexDirection, FlexLayoutArgs, ProgressNodeArgs,
    create_language_node, create_progress_node, flex_layout, icon_with_label, render_card_error,
    render_error,
};
