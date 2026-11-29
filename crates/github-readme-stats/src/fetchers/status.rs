//! Status diagnostics for GitHub PATs (`api/status/up.js` and `api/status/pat-info.js`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use crate::config::AppConfig;
use crate::error::AppError;
use crate::fetchers::http::{HttpClient, github_graphql_request};
use crate::fetchers::retryer::{GithubErrorMessage, GraphqlEnvelope, retry_with_pats};
use crate::fmt::date_diff_minutes;

const UPTIME_QUERY: &str = r"
        query {
          rateLimit {
              remaining
          }
        }
        ";

const PAT_INFO_QUERY: &str = r"
        query {
          rateLimit {
            remaining
            resetAt
          },
        }";

/// Output mode for `/api/status/up`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum UptimeResponseType {
    /// Raw JSON boolean (`true` / `false`).
    #[default]
    Boolean,
    /// JSON object `{ "up": bool }`.
    Json,
    /// Shields.io endpoint badge payload.
    Shields,
}

impl UptimeResponseType {
    /// Parses query parameter `type` case-insensitively, defaulting to [`Self::Boolean`].
    pub fn from_query(raw: Option<&str>) -> Self {
        match raw.map(str::to_ascii_lowercase).as_deref() {
            Some("shields") => Self::Shields,
            Some("json") => Self::Json,
            _ => Self::Boolean,
        }
    }
}

/// Shields.io dynamic badge response (`ShieldsResponse` in `api/status/up.js`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShieldsResponse {
    /// Always `1`.
    pub schema_version: u8,
    /// Always `"Public Instance"`.
    pub label: &'static str,
    /// `"up"` or `"down"`.
    pub message: &'static str,
    /// `"brightgreen"` or `"red"`.
    pub color: &'static str,
    /// Always `true` (preserved quirk from JS source).
    pub is_error: bool,
}

/// Instance uptime state mapped into Shields.io badge colors/messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstanceHealth {
    /// At least one PAT passed the GraphQL `rateLimit` probe.
    Up,
    /// All PATs failed or no tokens were configured.
    Down,
}

/// Builds the Shields.io badge payload matching `shieldsUptimeBadge`.
pub const fn shields_uptime_badge(health: InstanceHealth) -> ShieldsResponse {
    let up = matches!(health, InstanceHealth::Up);
    ShieldsResponse {
        schema_version: 1,
        label: "Public Instance",
        message: if up { "up" } else { "down" },
        color: if up { "brightgreen" } else { "red" },
        is_error: true,
    }
}

/// Probes whether at least one configured PAT succeeds on GitHub GraphQL `rateLimit`.
pub async fn check_uptime<C: HttpClient + ?Sized>(client: &C, config: &AppConfig) -> bool {
    let variables = serde_json::json!({});
    let res = retry_with_pats(config, |token, _retries| {
        let auth = format!("bearer {}", token.unwrap_or("undefined"));
        let req = github_graphql_request(UPTIME_QUERY, &variables, &auth);
        client.send(req)
    })
    .await;

    match res {
        Ok(response) => (200..=299).contains(&response.status),
        Err(_) => false,
    }
}

/// Error details recorded when a PAT returns a non-rate-limit GraphQL error.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PatGraphqlErrorDetail {
    /// GraphQL error `type`.
    #[serde(rename = "type")]
    pub error_type: Option<String>,
    /// GraphQL error `message`.
    pub message: Option<String>,
}

/// Per-PAT diagnostic entry in [`PatInfoReport::details`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
#[non_exhaustive]
pub enum PatDetail {
    /// PAT is valid with remaining quota.
    Valid {
        /// Remaining GraphQL points.
        remaining: u64,
    },
    /// PAT is rate-limited / exhausted (`remaining == 0`).
    Exhausted {
        /// Always `0`.
        remaining: u64,
        /// Formatted reset delta (`"<N> minutes"`).
        #[serde(rename = "resetIn")]
        reset_in: String,
    },
    /// PAT returned `"Bad credentials"`.
    Expired,
    /// PAT returned `"Sorry. Your account was suspended."`.
    Suspended,
    /// PAT returned another GraphQL error.
    Error {
        /// Underlying GraphQL error metadata.
        error: PatGraphqlErrorDetail,
    },
}

/// Aggregated PAT health report matching `PATInfo` in `api/status/pat-info.js`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatInfoReport {
    /// Valid PAT environment variable names.
    #[serde(rename = "validPATs")]
    pub valid_pats: Vec<String>,
    /// Expired PAT names.
    #[serde(rename = "expiredPATs")]
    pub expired_pats: Vec<String>,
    /// Rate-limited / exhausted PAT names.
    #[serde(rename = "exhaustedPATs")]
    pub exhausted_pats: Vec<String>,
    /// Suspended PAT names.
    #[serde(rename = "suspendedPATs")]
    pub suspended_pats: Vec<String>,
    /// Errored PAT names.
    #[serde(rename = "errorPATs")]
    pub error_pats: Vec<String>,
    /// Lexicographically sorted per-PAT detail entries.
    pub details: BTreeMap<String, PatDetail>,
}

#[derive(Debug, serde::Deserialize)]
struct RateLimitNode {
    remaining: Option<u64>,
    #[serde(rename = "resetAt")]
    reset_at: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct RateLimitData {
    #[serde(rename = "rateLimit")]
    rate_limit: Option<RateLimitNode>,
}

async fn probe_single_pat<C: HttpClient + ?Sized>(
    client: &C,
    pat: &crate::config::NamedPat,
    variables: &serde_json::Value,
    now: DateTime<Utc>,
) -> Result<PatDetail, AppError> {
    let auth = format!("bearer {}", pat.token.as_str());
    let req = github_graphql_request(PAT_INFO_QUERY, variables, &auth);
    let response = client.send(req).await?;

    if !(200..=299).contains(&response.status) {
        let err_msg = serde_json::from_str::<GithubErrorMessage>(&response.body)
            .ok()
            .and_then(|m| m.message)
            .map(|m| m.to_lowercase());
        return match err_msg.as_deref() {
            Some("bad credentials") => Ok(PatDetail::Expired),
            Some("sorry. your account was suspended.") => Ok(PatDetail::Suspended),
            _ => {
                let msg = if response.status_text.is_empty() {
                    format!("Request failed with status code {}", response.status)
                } else {
                    response.status_text
                };
                Err(AppError::Transport(msg))
            }
        };
    }

    let envelope: GraphqlEnvelope<RateLimitData> =
        serde_json::from_str(&response.body).map_err(crate::error::CardError::from_json)?;
    let errors = envelope.errors.as_deref();
    let has_errors = errors.is_some_and(|e| !e.is_empty());
    let error_type = errors
        .and_then(|e| e.first())
        .and_then(|e| e.error_type.as_deref());
    let rate_limit = envelope.data.and_then(|d| d.rate_limit);
    let remaining = rate_limit.as_ref().and_then(|r| r.remaining);
    let is_rate_limited =
        (has_errors && error_type == Some("RATE_LIMITED")) || remaining == Some(0);

    if has_errors && error_type != Some("RATE_LIMITED") {
        let first = errors.and_then(|e| e.first());
        return Ok(PatDetail::Error {
            error: PatGraphqlErrorDetail {
                error_type: first.and_then(|e| e.error_type.clone()),
                message: first.and_then(|e| e.message.clone()),
            },
        });
    }

    if is_rate_limited {
        let reset_at_parsed = rate_limit
            .as_ref()
            .and_then(|r| r.reset_at.as_deref())
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|dt| dt.with_timezone(&Utc));
        let reset_in = match reset_at_parsed {
            Some(reset_dt) => format!("{} minutes", date_diff_minutes(reset_dt, now)),
            None => "NaN minutes".to_owned(),
        };
        Ok(PatDetail::Exhausted {
            remaining: 0,
            reset_in,
        })
    } else {
        Ok(PatDetail::Valid {
            remaining: remaining.unwrap_or(0),
        })
    }
}

/// Collects per-PAT health information using `now` for deterministic `resetIn` calculation.
///
/// # Errors
/// Returns [`AppError`] on unexpected HTTP/network errors.
pub async fn collect_pat_info<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<PatInfoReport, AppError> {
    let mut details: BTreeMap<String, PatDetail> = BTreeMap::new();
    let variables = serde_json::json!({});

    for pat in &config.pats {
        let detail = probe_single_pat(client, pat, &variables, now).await?;
        details.insert(pat.name.clone(), detail);
    }

    let mut valid_pats = Vec::new();
    let mut expired_pats = Vec::new();
    let mut exhausted_pats = Vec::new();
    let mut suspended_pats = Vec::new();
    let mut error_pats = Vec::new();

    for (name, detail) in &details {
        match detail {
            PatDetail::Valid { .. } => valid_pats.push(name.clone()),
            PatDetail::Expired => expired_pats.push(name.clone()),
            PatDetail::Exhausted { .. } => exhausted_pats.push(name.clone()),
            PatDetail::Suspended => suspended_pats.push(name.clone()),
            PatDetail::Error { .. } => error_pats.push(name.clone()),
        }
    }

    Ok(PatInfoReport {
        valid_pats,
        expired_pats,
        exhausted_pats,
        suspended_pats,
        error_pats,
        details,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use crate::config::{ApiToken, NamedPat, RuntimeMode};
    use crate::error::{CardError, ErrorKind};
    use crate::fetchers::http::{BoxFuture, HttpRequest, HttpResponse};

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
                } else {
                    queue.front().unwrap().clone()
                }
            };
            let res = item.map_err(|msg| CardError::custom(ErrorKind::HttpTransport, msg, None));
            Box::pin(async move { res })
        }
    }

    fn test_config() -> AppConfig {
        AppConfig {
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        }
    }

    fn pat_config(names: &[&str]) -> AppConfig {
        AppConfig {
            pats: names
                .iter()
                .map(|&name| NamedPat {
                    name: name.to_owned(),
                    token: ApiToken::new(format!("token-{name}")),
                })
                .collect(),
            ..AppConfig::default()
        }
    }

    fn ok_rate_limit(remaining: u64) -> HttpResponse {
        HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: format!(r#"{{"data":{{"rateLimit":{{"remaining":{remaining}}}}}}}"#),
        }
    }

    fn rate_limit_err_with_reset(reset_at: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: format!(
                r#"{{"errors":[{{"type":"RATE_LIMITED","message":"API rate limit exceeded for user ID."}}],"data":{{"rateLimit":{{"resetAt":"{reset_at}"}}}}}}"#
            ),
        }
    }

    #[tokio::test]
    async fn uptime_returns_true_when_request_succeeds() {
        let client = MockHttpClient::new(vec![Ok(ok_rate_limit(4986))]);
        assert!(check_uptime(&client, &test_config()).await);
    }

    #[tokio::test]
    async fn uptime_returns_false_when_all_pats_rate_limited() {
        let client = MockHttpClient::new(vec![Ok(HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{"errors":[{"type":"RATE_LIMITED"}]}"#.to_owned(),
        })]);
        assert!(!check_uptime(&client, &test_config()).await);
    }

    #[tokio::test]
    async fn uptime_returns_true_when_first_pat_rate_limited_or_bad_credentials_and_second_works() {
        let client = MockHttpClient::new(vec![
            Ok(HttpResponse {
                status: 200,
                status_text: "OK".to_owned(),
                body: r#"{"errors":[{"type":"RATE_LIMITED"}]}"#.to_owned(),
            }),
            Ok(ok_rate_limit(4986)),
        ]);
        assert!(check_uptime(&client, &test_config()).await);

        let client_bad_cred = MockHttpClient::new(vec![
            Ok(HttpResponse {
                status: 404,
                status_text: "Not Found".to_owned(),
                body: r#"{"message":"Bad credentials"}"#.to_owned(),
            }),
            Ok(ok_rate_limit(4986)),
        ]);
        assert!(check_uptime(&client_bad_cred, &test_config()).await);
    }

    #[tokio::test]
    async fn uptime_returns_false_when_all_bad_credentials_or_network_error() {
        let client_bad = MockHttpClient::new(vec![Ok(HttpResponse {
            status: 404,
            status_text: "Not Found".to_owned(),
            body: r#"{"message":"Bad credentials"}"#.to_owned(),
        })]);
        assert!(!check_uptime(&client_bad, &test_config()).await);

        let client_net = MockHttpClient::new(vec![Err("Network Error".to_owned())]);
        assert!(!check_uptime(&client_net, &test_config()).await);
    }

    #[test]
    fn shields_uptime_badge_and_query_type_match_contract() {
        assert_eq!(
            UptimeResponseType::from_query(None),
            UptimeResponseType::Boolean
        );
        assert_eq!(
            UptimeResponseType::from_query(Some("JSON")),
            UptimeResponseType::Json
        );
        assert_eq!(
            UptimeResponseType::from_query(Some("shields")),
            UptimeResponseType::Shields
        );
        assert_eq!(
            shields_uptime_badge(InstanceHealth::Up),
            ShieldsResponse {
                schema_version: 1,
                label: "Public Instance",
                message: "up",
                color: "brightgreen",
                is_error: true,
            }
        );
        assert_eq!(
            shields_uptime_badge(InstanceHealth::Down),
            ShieldsResponse {
                schema_version: 1,
                label: "Public Instance",
                message: "down",
                color: "red",
                is_error: true,
            }
        );
    }

    #[tokio::test]
    async fn pat_info_reports_valid_and_exhausted_pats() {
        let now = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cfg = pat_config(&["PAT_1", "PAT_2", "PAT_3", "PAT_4"]);
        let client = MockHttpClient::new(vec![
            Ok(rate_limit_err_with_reset("2026-01-01T00:00:00Z")),
            Ok(ok_rate_limit(4986)),
        ]);

        let report = collect_pat_info(&client, &cfg, now).await.unwrap();
        let json = serde_json::to_string_pretty(&report).unwrap();
        let expected = r#"{
  "validPATs": [
    "PAT_2",
    "PAT_3",
    "PAT_4"
  ],
  "expiredPATs": [],
  "exhaustedPATs": [
    "PAT_1"
  ],
  "suspendedPATs": [],
  "errorPATs": [],
  "details": {
    "PAT_1": {
      "status": "exhausted",
      "remaining": 0,
      "resetIn": "0 minutes"
    },
    "PAT_2": {
      "status": "valid",
      "remaining": 4986
    },
    "PAT_3": {
      "status": "valid",
      "remaining": 4986
    },
    "PAT_4": {
      "status": "valid",
      "remaining": 4986
    }
  }
}"#;
        assert_eq!(json, expected);
    }

    #[tokio::test]
    async fn pat_info_reports_error_expired_and_suspended_pats_and_sorts_keys_lexicographically() {
        let now = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        // AppConfig sorts keys in BTreeMap, so PAT_1, PAT_10, PAT_2, PAT_3
        let cfg = pat_config(&["PAT_1", "PAT_10", "PAT_2", "PAT_3"]);
        let client = MockHttpClient::new(vec![
            Ok(HttpResponse {
                status: 200,
                status_text: "OK".to_owned(),
                body: r#"{"errors":[{"type":"SOME_ERROR","message":"This is a error"}]}"#
                    .to_owned(),
            }),
            Ok(HttpResponse {
                status: 403,
                status_text: "Forbidden".to_owned(),
                body: r#"{"message":"SORRY. YOUR ACCOUNT WAS SUSPENDED."}"#.to_owned(),
            }),
            Ok(HttpResponse {
                status: 401,
                status_text: "Unauthorized".to_owned(),
                body: r#"{"message":"BAD CREDENTIALS"}"#.to_owned(),
            }),
            Ok(ok_rate_limit(4986)),
        ]);

        let report = collect_pat_info(&client, &cfg, now).await.unwrap();
        let detail_keys: Vec<&str> = report.details.keys().map(String::as_str).collect();
        assert_eq!(detail_keys, vec!["PAT_1", "PAT_10", "PAT_2", "PAT_3"]);
        assert_eq!(report.error_pats, vec!["PAT_1"]);
        assert_eq!(report.suspended_pats, vec!["PAT_10"]);
        assert_eq!(report.expired_pats, vec!["PAT_2"]);
        assert_eq!(report.valid_pats, vec!["PAT_3"]);
    }

    #[tokio::test]
    async fn pat_info_propagates_network_error() {
        let now = Utc::now();
        let cfg = pat_config(&["PAT_1"]);
        let client = MockHttpClient::new(vec![Err("Network Error".to_owned())]);

        let err = collect_pat_info(&client, &cfg, now).await.unwrap_err();
        assert_eq!(
            err.into_status_message(),
            "Something went wrong: Network Error"
        );
    }
}
