//! Error types for `github-readme-stats`.
//!
//! Covers domain failures, missing query parameters, upstream GitHub/`WakaTime`
//! API errors, color/theme resolution errors, and HTTP route error mapping.

/// Default secondary error message asking callers to try again later.
pub(crate) const TRY_AGAIN_LATER: &str = "Please try again later";

/// Secondary message when rate-limit retries across all PATs are exhausted.
pub(crate) const MAX_RETRY_SECONDARY_MESSAGE: &str =
    "You can deploy own instance or wait until public will be no longer limited";

/// Secondary message when no GitHub PAT environment variables are configured.
pub(crate) const NO_TOKENS_SECONDARY_MESSAGE: &str =
    "Please add an env variable called PAT_1 with your GitHub API token in vercel";

/// Secondary message when a requested GitHub user is not found.
pub(crate) const USER_NOT_FOUND_SECONDARY_MESSAGE: &str =
    "Make sure the provided username is not an organization";

/// Secondary message when a requested `WakaTime` profile is not found.
pub(crate) const WAKATIME_USER_NOT_FOUND_SECONDARY_MESSAGE: &str =
    "Make sure you have a public WakaTime profile";

/// Secondary message shown when access is denied by whitelist/blacklist.
pub(crate) const ACCESS_DENIED_SECONDARY_MESSAGE: &str = "Please deploy your own instance";

/// Semantic classification of [`CardError`] failures.
///
/// Mirrors the `CustomError` error types and missing-parameter/domain error
/// kinds from the source implementation so callers and error renderers can
/// distinguish upstream rate limits, missing parameters, and configuration
/// failures without string-matching messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Missing required query/fetcher parameters (`MissingParamError`).
    MissingParam,
    /// Exhausted all configured GitHub PATs due to rate limits (`MAX_RETRY`).
    MaxRetry,
    /// No GitHub PAT tokens (`PAT_1`, ...) configured (`NO_TOKENS`).
    NoTokens,
    /// GitHub GraphQL returned `NOT_FOUND` for user (`USER_NOT_FOUND`).
    UserNotFound,
    /// GitHub GraphQL returned an error without a more specific class (`GRAPHQL_ERROR`).
    GraphqlError,
    /// GitHub REST commit search failed or returned invalid data (`GITHUB_REST_API_ERROR`).
    GithubRestApiError,
    /// `WakaTime` API returned a non-2xx HTTP status (`WAKATIME_USER_NOT_FOUND`).
    WakatimeUserNotFound,
    /// Translation key or locale missing in `I18n`.
    TranslationNotFound,
    /// Unknown theme name or invalid non-background gradient color.
    InvalidColorOrTheme,
    /// Card rendering preconditions failed (e.g. all stats and rank hidden).
    Render,
    /// Repository or Gist lookup failed (not found / private / unexpected shape).
    NotFound,
    /// Username validation failed (`github-username-regex`).
    InvalidUsername,
    /// Empty input passed to `parse_emojis`.
    EmptyEmojiInput,
    /// Negative or out-of-range byte size passed to `format_bytes`.
    InvalidByteSize,
    /// Requested `WakaTime` `api_domain` is not in the configured allowlist.
    InvalidApiDomain,
    /// Network or transport error from upstream HTTP client.
    HttpTransport,
    /// Response JSON deserialization error from upstream API.
    UpstreamDecode,
}

/// Primary library error type returned by fetchers, renderers, and helpers.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct CardError {
    kind: ErrorKind,
    message: String,
    secondary_message: Option<String>,
    show_repo_link: bool,
    #[source]
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl CardError {
    /// Creates a missing-parameter error matching `MissingParamError`.
    pub fn missing_params<I, S>(missed_params: I, secondary_message: Option<&str>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let joined = missed_params
            .into_iter()
            .map(|p| format!("\"{}\"", p.as_ref()))
            .collect::<Vec<_>>()
            .join(", ");
        Self {
            kind: ErrorKind::MissingParam,
            message: format!("Missing params {joined} make sure you pass the parameters in URL"),
            secondary_message: secondary_message.map(ToOwned::to_owned),
            show_repo_link: false,
            source: None,
        }
    }

    /// Creates a custom error matching `CustomError(message, type)` semantics.
    pub fn custom(
        kind: ErrorKind,
        message: impl Into<String>,
        secondary_override: Option<String>,
    ) -> Self {
        let secondary_message = secondary_override.or_else(|| default_secondary_message(kind));
        Self {
            kind,
            message: message.into(),
            secondary_message,
            show_repo_link: !matches!(kind, ErrorKind::MissingParam),
            source: None,
        }
    }

    /// Creates a custom error preserving an underlying source error.
    pub fn with_source(
        kind: ErrorKind,
        message: impl Into<String>,
        secondary_override: Option<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        let mut err = Self::custom(kind, message, secondary_override);
        err.source = Some(Box::new(source));
        err
    }

    /// Returns the semantic [`ErrorKind`].
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Returns the primary error message displayed on error cards.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the secondary error message, if any.
    pub fn secondary_message(&self) -> Option<&str> {
        self.secondary_message.as_deref()
    }

    /// Returns whether the rendered error card should include the GitHub issue link.
    pub const fn show_repo_link(&self) -> bool {
        self.show_repo_link
    }

    /// Returns `true` if the error represents an upstream rate-limit exhaustion.
    pub const fn is_retryable(&self) -> bool {
        matches!(self.kind, ErrorKind::MaxRetry | ErrorKind::HttpTransport)
    }

    /// Converts an upstream [`reqwest::Error`] into a [`CardError`].
    pub(crate) fn from_reqwest(err: reqwest::Error) -> Self {
        let msg = err.to_string();
        Self::with_source(ErrorKind::HttpTransport, msg, None, err)
    }

    /// Converts an upstream [`serde_json::Error`] into a [`CardError`].
    pub(crate) fn from_json(err: serde_json::Error) -> Self {
        let msg = err.to_string();
        Self::with_source(ErrorKind::UpstreamDecode, msg, None, err)
    }
}

/// Maps an [`ErrorKind`] to the source `SECONDARY_ERROR_MESSAGES` default.
fn default_secondary_message(kind: ErrorKind) -> Option<String> {
    match kind {
        ErrorKind::MaxRetry => Some(MAX_RETRY_SECONDARY_MESSAGE.to_owned()),
        ErrorKind::NoTokens => Some(NO_TOKENS_SECONDARY_MESSAGE.to_owned()),
        ErrorKind::UserNotFound => Some(USER_NOT_FOUND_SECONDARY_MESSAGE.to_owned()),
        ErrorKind::GraphqlError | ErrorKind::GithubRestApiError => Some(TRY_AGAIN_LATER.to_owned()),
        ErrorKind::WakatimeUserNotFound => {
            Some(WAKATIME_USER_NOT_FOUND_SECONDARY_MESSAGE.to_owned())
        }
        _ => None,
    }
}

/// Top-level error for HTTP transport and status probe failures.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AppError {
    /// Card domain or upstream fetcher failure.
    #[error(transparent)]
    Card(#[from] CardError),
    /// Network/transport failure before an HTTP response was received.
    #[error("{0}")]
    Transport(String),
}

impl AppError {
    /// Formats a terse error message suitable for status endpoint fallback text.
    pub fn into_status_message(self) -> String {
        format!("Something went wrong: {self}")
    }
}
