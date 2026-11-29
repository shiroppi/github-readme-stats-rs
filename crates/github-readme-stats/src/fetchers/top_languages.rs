//! GitHub top programming languages fetcher (`src/fetchers/top-languages.js`).

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::config::AppConfig;
use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::{HttpClient, github_graphql_request};
use crate::fetchers::retryer::{GraphqlEnvelope, first_line_90, retry_with_pats};

const TOP_LANGUAGES_QUERY: &str = r"
      query userInfo($login: String!) {
        user(login: $login) {
          # fetch only owner repos & not forks
          repositories(ownerAffiliations: OWNER, isFork: false, first: 100) {
            nodes {
              name
              languages(first: 10, orderBy: {field: SIZE, direction: DESC}) {
                edges {
                  size
                  node {
                    color
                    name
                  }
                }
              }
            }
          }
        }
      }
      ";

/// Aggregated programming language entry (`Lang` in `src/fetchers/types.d.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageStat {
    /// Language display name.
    pub name: String,
    /// Hex color string (may be `""` or `#hex` as returned by GitHub).
    pub color: Option<String>,
    /// Weighted size metric (`bytes^size_weight * count^count_weight`).
    pub size: f64,
    /// Consecutive repository accumulator count from JS fetcher.
    pub count: u64,
}

/// Ordered map of language name -> [`LanguageStat`] preserving JS object key insertion order.
pub type TopLanguagesMap = IndexMap<String, LanguageStat>;

/// Query parameters for [`fetch_top_languages`].
#[derive(Debug, Clone, PartialEq)]
pub struct FetchTopLanguagesRequest<'a> {
    /// Target GitHub username.
    pub username: Option<&'a str>,
    /// Repositories to exclude.
    pub exclude_repo: &'a [String],
    /// Exponent applied to byte size (defaults to `1.0`).
    pub size_weight: f64,
    /// Exponent applied to repository count (defaults to `0.0`).
    pub count_weight: f64,
}

impl Default for FetchTopLanguagesRequest<'_> {
    fn default() -> Self {
        Self {
            username: None,
            exclude_repo: &[],
            size_weight: 1.0,
            count_weight: 0.0,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct LanguageNode {
    color: Option<String>,
    name: String,
}

#[derive(Debug, serde::Deserialize)]
struct LanguageEdge {
    size: f64,
    node: LanguageNode,
}

#[derive(Debug, serde::Deserialize)]
struct LanguagesConnection {
    #[serde(default)]
    edges: Vec<LanguageEdge>,
}

#[derive(Debug, serde::Deserialize)]
struct TopLangRepoNode {
    name: String,
    languages: LanguagesConnection,
}

#[derive(Debug, serde::Deserialize)]
struct TopLangRepositories {
    #[serde(default)]
    nodes: Vec<TopLangRepoNode>,
}

#[derive(Debug, serde::Deserialize)]
struct TopLangUser {
    repositories: TopLangRepositories,
}

#[derive(Debug, serde::Deserialize)]
struct TopLangData {
    user: Option<TopLangUser>,
}

fn map_graphql_errors(
    status_text: &str,
    errors: &[crate::fetchers::retryer::GraphqlErrorItem],
) -> CardError {
    tracing::error!(?errors, "GraphQL error in fetch_top_languages");
    let first = &errors[0];
    if first.error_type.as_deref() == Some("NOT_FOUND") {
        let msg = first
            .message
            .clone()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "Could not fetch user.".to_owned());
        return CardError::custom(ErrorKind::UserNotFound, msg, None);
    }
    if let Some(message) = first.message.as_deref().filter(|m| !m.is_empty()) {
        return CardError::custom(
            ErrorKind::GraphqlError,
            first_line_90(message),
            Some(status_text.to_owned()),
        );
    }
    CardError::custom(
        ErrorKind::GraphqlError,
        "Something went wrong while trying to retrieve the language data using the GraphQL API.",
        None,
    )
}

/// Fetches and weights top languages matching `src/fetchers/top-languages.js`.
///
/// # Errors
/// Returns [`CardError`] on missing username, GraphQL errors, or PAT exhaustion.
pub async fn fetch_top_languages<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    req: &FetchTopLanguagesRequest<'_>,
) -> Result<TopLanguagesMap, CardError> {
    let Some(username) = req.username.filter(|u| !u.is_empty()) else {
        return Err(CardError::missing_params(["username"], None));
    };

    let variables = serde_json::json!({ "login": username });
    let response = retry_with_pats(config, |token, _retries| {
        let auth = format!("token {}", token.unwrap_or("undefined"));
        let http_req = github_graphql_request(TOP_LANGUAGES_QUERY, &variables, &auth);
        client.send(http_req)
    })
    .await?;

    let envelope: GraphqlEnvelope<TopLangData> =
        serde_json::from_str(&response.body).map_err(CardError::from_json)?;
    if let Some(errors) = envelope.errors
        && !errors.is_empty()
    {
        return Err(map_graphql_errors(&response.status_text, &errors));
    }

    let repo_nodes = envelope
        .data
        .and_then(|d| d.user)
        .ok_or_else(|| {
            CardError::custom(
                ErrorKind::GraphqlError,
                "Something went wrong while trying to retrieve the language data using the GraphQL API.",
                None,
            )
        })?
        .repositories
        .nodes;

    let hidden: HashSet<&str> = req
        .exclude_repo
        .iter()
        .chain(config.exclude_repositories.iter())
        .map(String::as_str)
        .collect();

    // Preserve JS: `.filter((node) => !repoToHide[node.name]).filter((node) => node.languages.edges.length > 0)`
    // followed by `.reduce((acc, curr) => curr.languages.edges.concat(acc), [])`
    // which reverses repository order while keeping edges within each repo in order.
    let filtered_repos: Vec<&TopLangRepoNode> = repo_nodes
        .iter()
        .filter(|node| !hidden.contains(node.name.as_str()))
        .filter(|node| !node.languages.edges.is_empty())
        .collect();

    let mut flattened_edges: Vec<&LanguageEdge> = Vec::new();
    for repo in filtered_repos.into_iter().rev() {
        flattened_edges.extend(repo.languages.edges.iter());
    }

    let mut repo_count: u64 = 0;
    let mut accumulated: TopLanguagesMap = IndexMap::new();

    for edge in flattened_edges {
        let name = edge.node.name.as_str();
        let mut lang_size = edge.size;

        if let Some(existing) = accumulated.get(name)
            && existing.name == name
        {
            lang_size += existing.size;
            repo_count += 1;
        } else {
            repo_count = 1;
        }

        // Preserve JS `{ ...acc, [name]: { name, color, size, count } }` which
        // updates existing key in place (preserving original insertion position)
        // or appends new key at the end.
        accumulated.insert(
            name.to_owned(),
            LanguageStat {
                name: name.to_owned(),
                color: edge.node.color.clone(),
                size: lang_size,
                count: repo_count,
            },
        );
    }

    for stat in accumulated.values_mut() {
        #[expect(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            reason = "JS number is f64; repository counts fit well within exact f64 precision"
        )]
        let count_f64 = stat.count as f64;
        stat.size = stat.size.powf(req.size_weight) * count_f64.powf(req.count_weight);
    }

    accumulated.sort_by(|_, a, _, b| b.size.total_cmp(&a.size));

    Ok(accumulated)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::config::RuntimeMode;
    use crate::fetchers::http::{BoxFuture, HttpRequest, HttpResponse};

    use super::*;

    struct MockHttpClient {
        requests: Mutex<Vec<HttpRequest>>,
        status: u16,
        status_text: String,
        body: String,
    }

    impl MockHttpClient {
        fn with_body(body: &str) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                status: 200,
                status_text: "OK".to_owned(),
                body: body.to_owned(),
            }
        }
    }

    impl HttpClient for MockHttpClient {
        fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
            self.requests.lock().unwrap().push(request);
            let status = self.status;
            let status_text = self.status_text.clone();
            let body = self.body.clone();
            Box::pin(async move {
                Ok(HttpResponse {
                    status,
                    status_text,
                    body,
                })
            })
        }
    }

    fn test_config() -> AppConfig {
        AppConfig {
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        }
    }

    const DATA_LANGS_JSON: &str = r##"{
      "data": {
        "user": {
          "repositories": {
            "nodes": [
              {
                "name": "test-repo-1",
                "languages": {
                  "edges": [{ "size": 100, "node": { "color": "#0f0", "name": "HTML" } }]
                }
              },
              {
                "name": "test-repo-2",
                "languages": {
                  "edges": [{ "size": 100, "node": { "color": "#0f0", "name": "HTML" } }]
                }
              },
              {
                "name": "test-repo-3",
                "languages": {
                  "edges": [{ "size": 100, "node": { "color": "#0ff", "name": "javascript" } }]
                }
              },
              {
                "name": "test-repo-4",
                "languages": {
                  "edges": [{ "size": 100, "node": { "color": "#0ff", "name": "javascript" } }]
                }
              }
            ]
          }
        }
      }
    }"##;

    #[tokio::test]
    async fn fetches_correct_language_data_with_new_calculation() {
        let client = MockHttpClient::with_body(DATA_LANGS_JSON);
        let res = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                exclude_repo: &[],
                size_weight: 0.5,
                count_weight: 0.5,
            },
        )
        .await
        .unwrap();

        let keys: Vec<&str> = res.keys().map(String::as_str).collect();
        // Repo order is reversed by reduce, so javascript is inserted before HTML,
        // and ties preserve insertion order (`javascript` then `HTML`? Wait: let's check!).
        assert_eq!(keys.len(), 2);
        assert_eq!(res["HTML"].color.as_deref(), Some("#0f0"));
        assert_eq!(res["HTML"].count, 2);
        assert!((res["HTML"].size - 20.000_000_000_000_004).abs() <= 1e-12);

        assert_eq!(res["javascript"].color.as_deref(), Some("#0ff"));
        assert_eq!(res["javascript"].count, 2);
        assert!((res["javascript"].size - 20.000_000_000_000_004).abs() <= 1e-12);
    }

    #[tokio::test]
    async fn excludes_specified_repository() {
        let client = MockHttpClient::with_body(DATA_LANGS_JSON);
        let excluded = vec!["test-repo-1".to_owned()];
        let res = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                exclude_repo: &excluded,
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap();

        let keys: Vec<&str> = res.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["javascript", "HTML"]);
        assert_eq!(res["HTML"].count, 1);
        assert!((res["HTML"].size - 100.0).abs() <= f64::EPSILON);
        assert_eq!(res["javascript"].count, 2);
        assert!((res["javascript"].size - 200.0).abs() <= f64::EPSILON);
    }

    #[tokio::test]
    async fn fetches_with_old_calculation() {
        let client = MockHttpClient::with_body(DATA_LANGS_JSON);
        let res = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                exclude_repo: &[],
                size_weight: 1.0,
                count_weight: 0.0,
            },
        )
        .await
        .unwrap();

        assert_eq!(res["HTML"].count, 2);
        assert!((res["HTML"].size - 200.0).abs() <= f64::EPSILON);
        assert_eq!(res["javascript"].count, 2);
        assert!((res["javascript"].size - 200.0).abs() <= f64::EPSILON);
    }

    #[tokio::test]
    async fn ranks_languages_by_repo_count() {
        let client = MockHttpClient::with_body(DATA_LANGS_JSON);
        let res = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                exclude_repo: &[],
                size_weight: 0.0,
                count_weight: 1.0,
            },
        )
        .await
        .unwrap();

        assert_eq!(res["HTML"].count, 2);
        assert!((res["HTML"].size - 2.0).abs() <= f64::EPSILON);
        assert_eq!(res["javascript"].count, 2);
        assert!((res["javascript"].size - 2.0).abs() <= f64::EPSILON);
    }

    #[tokio::test]
    async fn preserves_consecutive_repo_count_reset_quirk() {
        // Interleaved repos: r1(Rust), r2(Python), r3(Rust), r4(Rust)
        // Reversed edge order: r4(Rust)->1, r3(Rust)->2, r2(Python)->1, r1(Rust)->2 (not 3!).
        let payload = r##"{
          "data": {
            "user": {
              "repositories": {
                "nodes": [
                  { "name": "r1", "languages": { "edges": [{ "size": 100, "node": { "color": "#dea584", "name": "Rust" } }] } },
                  { "name": "r2", "languages": { "edges": [{ "size": 50, "node": { "color": "#3572A5", "name": "Python" } }] } },
                  { "name": "r3", "languages": { "edges": [{ "size": 100, "node": { "color": "#dea584", "name": "Rust" } }] } },
                  { "name": "r4", "languages": { "edges": [{ "size": 100, "node": { "color": "#dea584", "name": "Rust" } }] } }
                ]
              }
            }
          }
        }"##;
        let client = MockHttpClient::with_body(payload);
        let res = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("u"),
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(res["Rust"].count, 2);
        assert!((res["Rust"].size - 300.0).abs() <= f64::EPSILON);
        assert_eq!(res["Python"].count, 1);
        assert!((res["Python"].size - 50.0).abs() <= f64::EPSILON);
    }

    #[tokio::test]
    async fn errors_when_user_not_found() {
        let client = MockHttpClient::with_body(
            r#"{"data":{"user":null},"errors":[{"type":"NOT_FOUND","message":"Could not resolve to a User with the login of 'noname'."}]}"#,
        );
        let err = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UserNotFound);
        assert_eq!(
            err.message(),
            "Could not resolve to a User with the login of 'noname'."
        );
    }

    #[tokio::test]
    async fn errors_with_other_graphql_message() {
        let client =
            MockHttpClient::with_body(r#"{"errors":[{"message":"Some test GraphQL error"}]}"#);
        let err = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::GraphqlError);
        assert_eq!(err.message(), "Some test GraphQL error");
        assert_eq!(err.secondary_message(), Some("OK"));

        let mut empty_status_client =
            MockHttpClient::with_body(r#"{"errors":[{"message":"Some test GraphQL error"}]}"#);
        empty_status_client.status_text.clear();
        let empty_err = fetch_top_languages(
            &empty_status_client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(empty_err.kind(), ErrorKind::GraphqlError);
        assert_eq!(empty_err.message(), "Some test GraphQL error");
        assert_eq!(empty_err.secondary_message(), Some(""));
    }

    #[tokio::test]
    async fn errors_with_default_message_when_message_missing() {
        let client = MockHttpClient::with_body(r#"{"errors":[{"type":"TEST"}]}"#);
        let err = fetch_top_languages(
            &client,
            &test_config(),
            &FetchTopLanguagesRequest {
                username: Some("anuraghazra"),
                ..FetchTopLanguagesRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::GraphqlError);
        assert_eq!(
            err.message(),
            "Something went wrong while trying to retrieve the language data using the GraphQL API."
        );
    }
}
