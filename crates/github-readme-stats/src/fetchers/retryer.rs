//! PAT rotation and rate-limit retryer (`src/common/retryer.js`).

use std::future::Future;

use crate::config::{ApiToken, AppConfig};
use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::HttpResponse;

/// GraphQL error entry inside a GitHub API response (`data.errors`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct GraphqlErrorItem {
    /// Optional GitHub error type (e.g. `"NOT_FOUND"`, `"RATE_LIMITED"`).
    #[serde(rename = "type")]
    pub(crate) error_type: Option<String>,
    /// Optional error message.
    pub(crate) message: Option<String>,
}

/// Generic GitHub GraphQL JSON envelope `{ data, errors }`.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub(crate) struct GraphqlEnvelope<T> {
    /// Parsed `data` payload when present.
    pub(crate) data: Option<T>,
    /// Optional list of GraphQL errors.
    pub(crate) errors: Option<Vec<GraphqlErrorItem>>,
}

/// REST error body (`{ message: "Bad credentials" | ... }`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct GithubErrorMessage {
    /// Error message string.
    pub(crate) message: Option<String>,
}

/// Wraps the first line of an arbitrary GraphQL error message at 90 characters,
/// matching `wrapTextMultiline(msg, 90, 1)[0]`.
pub(crate) fn first_line_90(msg: &str) -> String {
    crate::fmt::wrap_text_multiline(msg, 90, 1)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Checks whether a GraphQL response body signals rate limiting (`RATE_LIMITED`
/// or case-insensitive `"rate limit"` in `errors[0].message`).
fn is_graphql_rate_limited(body: &str) -> bool {
    let Ok(envelope) = serde_json::from_str::<GraphqlEnvelope<serde_json::Value>>(body) else {
        return false;
    };
    let Some(errors) = envelope.errors else {
        return false;
    };
    let first = errors.first();
    let error_type = first.and_then(|e| e.error_type.as_deref());
    let error_msg = first.and_then(|e| e.message.as_deref()).unwrap_or("");
    error_type == Some("RATE_LIMITED") || contains_ascii_case_insensitive(error_msg, "rate limit")
}

/// Case-insensitive substring check matching `/rate limit/i` on ASCII text.
fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let needle_bytes = needle.as_bytes();
    if needle_bytes.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle_bytes.len())
        .any(|window| window.eq_ignore_ascii_case(needle_bytes))
}

/// Checks whether a non-2xx HTTP response body represents invalid/suspended PAT credentials.
fn is_invalid_credential_response(response: &HttpResponse) -> bool {
    if (200..=299).contains(&response.status) {
        return false;
    }
    let Ok(err_body) = serde_json::from_str::<GithubErrorMessage>(&response.body) else {
        return false;
    };
    matches!(
        err_body.message.as_deref(),
        Some("Bad credentials" | "Sorry. Your account was suspended.")
    )
}

/// Executes `fetcher` iteratively across configured PATs (`PAT_1`, `PAT_2`, ...)
/// until a non-rate-limited, non-invalid-credential response is obtained or retries
/// exceed `config.retry_limit()`.
///
/// # Errors
/// Returns [`CardError`] with:
/// - [`ErrorKind::NoTokens`](crate::error::ErrorKind::NoTokens) when `retry_limit() == 0`
/// - [`ErrorKind::MaxRetry`](crate::error::ErrorKind::MaxRetry) when retries exceed `retry_limit()`
/// - Underlying transport errors directly.
pub(crate) async fn retry_with_pats<F, Fut>(
    config: &AppConfig,
    mut fetcher: F,
) -> Result<HttpResponse, CardError>
where
    F: FnMut(Option<&str>, usize) -> Fut,
    Fut: Future<Output = Result<HttpResponse, CardError>>,
{
    let retry_limit = config.retry_limit();
    if retry_limit == 0 {
        return Err(CardError::custom(
            ErrorKind::NoTokens,
            "No GitHub API tokens found",
            None,
        ));
    }

    let mut retries = 0;
    loop {
        if retries > retry_limit {
            return Err(CardError::custom(
                ErrorKind::MaxRetry,
                "Downtime due to GitHub API rate limiting",
                None,
            ));
        }

        let token = config.pat_for_retry(retries).map(ApiToken::as_str);
        let response = fetcher(token, retries).await?;

        if (200..=299).contains(&response.status) {
            if is_graphql_rate_limited(&response.body) {
                tracing::info!(pat_index = retries + 1, "PAT failed");
                retries += 1;
                continue;
            }
            return Ok(response);
        }

        if is_invalid_credential_response(&response) {
            tracing::info!(pat_index = retries + 1, "PAT failed");
            retries += 1;
            continue;
        }

        return Ok(response);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::config::{NamedPat, RuntimeMode};

    use super::*;

    fn test_config() -> AppConfig {
        AppConfig {
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        }
    }

    fn ok_response() -> HttpResponse {
        HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{"data":"ok"}"#.to_owned(),
        }
    }

    #[tokio::test]
    async fn retryer_returns_value_and_has_zero_retries_on_first_try() {
        let cfg = test_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);

        let res = retry_with_pats(&cfg, |_token, _retries| {
            let calls_ref = Arc::clone(&calls_ref);
            async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                Ok(ok_response())
            }
        })
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(res, ok_response());
    }

    #[tokio::test]
    async fn retryer_returns_value_after_one_rate_limit_retry() {
        let cfg = test_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);

        let res = retry_with_pats(&cfg, |_token, retries| {
            let calls_ref = Arc::clone(&calls_ref);
            async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                if retries < 1 {
                    return Ok(HttpResponse {
                        status: 200,
                        status_text: "OK".to_owned(),
                        body: r#"{"errors":[{"type":"RATE_LIMITED"}]}"#.to_owned(),
                    });
                }
                Ok(ok_response())
            }
        })
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(res, ok_response());
    }

    #[tokio::test]
    async fn retryer_retries_on_message_based_rate_limit_error() {
        let cfg = test_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);

        let res = retry_with_pats(&cfg, |_token, retries| {
            let calls_ref = Arc::clone(&calls_ref);
            async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                if retries < 1 {
                    return Ok(HttpResponse {
                        status: 200,
                        status_text: "OK".to_owned(),
                        body: r#"{"errors":[{"type":"ASDF","message":"API rate limit already exceeded for user ID 11111111"}]}"#.to_owned(),
                    });
                }
                Ok(ok_response())
            }
        })
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(res, ok_response());
    }

    #[tokio::test]
    async fn retryer_returns_max_retry_when_exhausted() {
        let cfg = test_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);

        let err = retry_with_pats(&cfg, |_token, _retries| {
            let calls_ref = Arc::clone(&calls_ref);
            async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                Ok(HttpResponse {
                    status: 200,
                    status_text: "OK".to_owned(),
                    body: r#"{"errors":[{"type":"RATE_LIMITED"}]}"#.to_owned(),
                })
            }
        })
        .await
        .unwrap_err();

        assert_eq!(calls.load(Ordering::SeqCst), cfg.retry_limit() + 1);
        assert_eq!(err.kind(), ErrorKind::MaxRetry);
        assert_eq!(err.message(), "Downtime due to GitHub API rate limiting");
    }

    #[tokio::test]
    async fn retryer_returns_no_tokens_when_no_pats_configured_in_production() {
        let cfg = AppConfig::default();
        let err = retry_with_pats(&cfg, |_token, _retries| async { Ok(ok_response()) })
            .await
            .unwrap_err();

        assert_eq!(err.kind(), ErrorKind::NoTokens);
        assert_eq!(err.message(), "No GitHub API tokens found");
        assert_eq!(
            err.secondary_message(),
            Some("Please add an env variable called PAT_1 with your GitHub API token in vercel")
        );
    }

    #[tokio::test]
    async fn retryer_retries_on_bad_credentials_and_suspended_account_and_rotates_tokens() {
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
                NamedPat {
                    name: "PAT_3".to_owned(),
                    token: ApiToken::new("tok3"),
                },
            ],
            ..AppConfig::default()
        };

        let seen_tokens = std::sync::Mutex::new(Vec::new());
        let res = retry_with_pats(&cfg, |token, retries| {
            seen_tokens
                .lock()
                .unwrap()
                .push(token.map(ToOwned::to_owned));
            async move {
                match retries {
                    0 => Ok(HttpResponse {
                        status: 401,
                        status_text: "Unauthorized".to_owned(),
                        body: r#"{"message":"Bad credentials"}"#.to_owned(),
                    }),
                    1 => Ok(HttpResponse {
                        status: 403,
                        status_text: "Forbidden".to_owned(),
                        body: r#"{"message":"Sorry. Your account was suspended."}"#.to_owned(),
                    }),
                    _ => Ok(ok_response()),
                }
            }
        })
        .await
        .unwrap();

        assert_eq!(res, ok_response());
        assert_eq!(
            *seen_tokens.lock().unwrap(),
            vec![
                Some("tok1".to_owned()),
                Some("tok2".to_owned()),
                Some("tok3".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn retryer_returns_non_retryable_http_error_response_without_retrying() {
        let cfg = test_config();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);

        let not_found = HttpResponse {
            status: 404,
            status_text: "Not Found".to_owned(),
            body: r#"{"message":"Not Found"}"#.to_owned(),
        };
        let expected = not_found.clone();

        let res = retry_with_pats(&cfg, |_token, _retries| {
            let calls_ref = Arc::clone(&calls_ref);
            let resp = not_found.clone();
            async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                Ok(resp)
            }
        })
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(res, expected);
    }

    #[tokio::test]
    async fn retryer_propagates_transport_error_immediately() {
        let cfg = test_config();
        let err = retry_with_pats(&cfg, |_token, _retries| async {
            Err(CardError::custom(
                ErrorKind::HttpTransport,
                "Network Error",
                None,
            ))
        })
        .await
        .unwrap_err();

        assert_eq!(err.kind(), ErrorKind::HttpTransport);
        assert_eq!(err.message(), "Network Error");
    }
}
