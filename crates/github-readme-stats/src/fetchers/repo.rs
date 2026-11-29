//! GitHub pinned repository fetcher (`src/fetchers/repo.js`).

use crate::config::AppConfig;
use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::{HttpClient, github_graphql_request};
use crate::fetchers::retryer::{GraphqlEnvelope, retry_with_pats};

const REPO_QUERY: &str = r"
      fragment RepoInfo on Repository {
        name
        nameWithOwner
        isPrivate
        isArchived
        isTemplate
        stargazers {
          totalCount
        }
        description
        primaryLanguage {
          color
          id
          name
        }
        forkCount
      }
      query getRepo($login: String!, $repo: String!) {
        user(login: $login) {
          repository(name: $repo) {
            ...RepoInfo
          }
        }
        organization(login: $login) {
          repository(name: $repo) {
            ...RepoInfo
          }
        }
      }
    ";

const URL_EXAMPLE: &str = "/api/pin?username=USERNAME&amp;repo=REPO_NAME";

/// Primary language sub-object on [`RepositoryData`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RepoPrimaryLanguage {
    /// Optional hex color string (e.g. `"#2b7489"`).
    pub color: Option<String>,
    /// Optional GraphQL node ID.
    pub id: Option<String>,
    /// Optional language name.
    pub name: Option<String>,
}

/// Domain data returned by [`fetch_repo`] (`RepositoryData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryData {
    /// Repository short name.
    pub name: String,
    /// Full `owner/name` slug.
    pub name_with_owner: String,
    /// Whether repository is private.
    pub is_private: bool,
    /// Whether repository is archived.
    pub is_archived: bool,
    /// Whether repository is a template.
    pub is_template: bool,
    /// Optional repository description.
    pub description: Option<String>,
    /// Optional primary language object.
    pub primary_language: Option<RepoPrimaryLanguage>,
    /// Total fork count.
    pub fork_count: u64,
    /// Total stargazer count (`stargazers.totalCount`).
    pub star_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct StargazersCount {
    #[serde(rename = "totalCount", default)]
    total_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct RawRepository {
    #[serde(default)]
    name: String,
    #[serde(rename = "nameWithOwner", default)]
    name_with_owner: String,
    #[serde(rename = "isPrivate", default)]
    is_private: bool,
    #[serde(rename = "isArchived", default)]
    is_archived: bool,
    #[serde(rename = "isTemplate", default)]
    is_template: bool,
    stargazers: Option<StargazersCount>,
    description: Option<String>,
    #[serde(rename = "primaryLanguage")]
    primary_language: Option<RepoPrimaryLanguage>,
    #[serde(rename = "forkCount", default)]
    fork_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct RepoHolder {
    repository: Option<RawRepository>,
}

#[derive(Debug, serde::Deserialize)]
struct GetRepoData {
    user: Option<RepoHolder>,
    organization: Option<RepoHolder>,
}

impl RawRepository {
    fn into_repository_data(self) -> RepositoryData {
        RepositoryData {
            name: self.name,
            name_with_owner: self.name_with_owner,
            is_private: self.is_private,
            is_archived: self.is_archived,
            is_template: self.is_template,
            description: self.description,
            primary_language: self.primary_language,
            fork_count: self.fork_count,
            star_count: self.stargazers.map_or(0, |s| s.total_count),
        }
    }
}

/// Fetches a user or organization repository matching `src/fetchers/repo.js`.
///
/// # Errors
/// Returns [`CardError`] when `username` or `repo` is missing, neither user nor
/// org matches (`"Not found"`), repository is missing/private, or PAT retry fails.
pub async fn fetch_repo<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    username: Option<&str>,
    repo_name: Option<&str>,
) -> Result<RepositoryData, CardError> {
    let username = username.filter(|u| !u.is_empty());
    let repo_name = repo_name.filter(|r| !r.is_empty());

    match (username, repo_name) {
        (None, None) => {
            return Err(CardError::missing_params(
                ["username", "repo"],
                Some(URL_EXAMPLE),
            ));
        }
        (None, Some(_)) => {
            return Err(CardError::missing_params(["username"], Some(URL_EXAMPLE)));
        }
        (Some(_), None) => {
            return Err(CardError::missing_params(["repo"], Some(URL_EXAMPLE)));
        }
        (Some(_), Some(_)) => {}
    }

    let variables = serde_json::json!({
        "login": username,
        "repo": repo_name,
    });

    let response = retry_with_pats(config, |token, _retries| {
        let req = token.map(|tok| {
            let auth = format!("token {tok}");
            github_graphql_request(REPO_QUERY, &variables, &auth)
        });
        async move {
            let Some(req) = req else {
                return Err(CardError::custom(
                    ErrorKind::NoTokens,
                    "No GitHub API tokens found",
                    None,
                ));
            };
            client.send(req).await
        }
    })
    .await?;

    let envelope: GraphqlEnvelope<GetRepoData> =
        serde_json::from_str(&response.body).map_err(CardError::from_json)?;
    let Some(data) = envelope.data else {
        return Err(CardError::custom(
            ErrorKind::NotFound,
            "Unexpected behavior",
            None,
        ));
    };

    match (data.user, data.organization) {
        (None, None) => Err(CardError::custom(ErrorKind::NotFound, "Not found", None)),
        (Some(user), None) => match user.repository {
            Some(repo) if !repo.is_private => Ok(repo.into_repository_data()),
            _ => Err(CardError::custom(
                ErrorKind::NotFound,
                "User Repository Not found",
                None,
            )),
        },
        (None, Some(org)) => match org.repository {
            Some(repo) if !repo.is_private => Ok(repo.into_repository_data()),
            _ => Err(CardError::custom(
                ErrorKind::NotFound,
                "Organization Repository Not found",
                None,
            )),
        },
        (Some(_), Some(_)) => Err(CardError::custom(
            ErrorKind::NotFound,
            "Unexpected behavior",
            None,
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::config::{ApiToken, NamedPat, RuntimeMode};
    use crate::fetchers::http::{BoxFuture, HttpRequest, HttpResponse};

    use super::*;

    struct MockHttpClient {
        requests: Mutex<Vec<HttpRequest>>,
        body: String,
    }

    impl MockHttpClient {
        fn with_body(body: &str) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                body: body.to_owned(),
            }
        }
    }

    impl HttpClient for MockHttpClient {
        fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
            self.requests.lock().unwrap().push(request);
            let body = self.body.clone();
            Box::pin(async move {
                Ok(HttpResponse {
                    status: 200,
                    status_text: "OK".to_owned(),
                    body,
                })
            })
        }
    }

    fn test_config() -> AppConfig {
        AppConfig {
            pats: vec![NamedPat {
                name: "PAT_1".to_owned(),
                token: ApiToken::new("test_token"),
            }],
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        }
    }

    const REPO_JSON: &str = r##"{
      "name": "convoychat",
      "nameWithOwner": "anuraghazra/convoychat",
      "isPrivate": false,
      "isArchived": false,
      "isTemplate": false,
      "stargazers": { "totalCount": 38000 },
      "description": "Help us take over the world! React + TS + GraphQL Chat App",
      "primaryLanguage": {
        "color": "#2b7489",
        "id": "MDg6TGFuZ3VhZ2UyODc=",
        "name": "TypeScript"
      },
      "forkCount": 100
    }"##;

    #[tokio::test]
    async fn fetches_correct_user_repo() {
        let payload =
            format!(r#"{{"data":{{"user":{{"repository":{REPO_JSON}}},"organization":null}}}}"#);
        let client = MockHttpClient::with_body(&payload);
        let repo = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap();

        assert_eq!(repo.name, "convoychat");
        assert_eq!(repo.name_with_owner, "anuraghazra/convoychat");
        assert!(!repo.is_private);
        assert_eq!(repo.star_count, 38000);
        assert_eq!(repo.fork_count, 100);
        assert_eq!(
            repo.description.as_deref(),
            Some("Help us take over the world! React + TS + GraphQL Chat App")
        );
        assert_eq!(
            repo.primary_language,
            Some(RepoPrimaryLanguage {
                color: Some("#2b7489".to_owned()),
                id: Some("MDg6TGFuZ3VhZ2UyODc=".to_owned()),
                name: Some("TypeScript".to_owned()),
            })
        );

        let requests = client.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .headers
                .iter()
                .any(|(k, v)| k == "Authorization" && v.starts_with("token "))
        );
    }

    #[tokio::test]
    async fn fetches_correct_org_repo() {
        let payload =
            format!(r#"{{"data":{{"user":null,"organization":{{"repository":{REPO_JSON}}}}}}}"#);
        let client = MockHttpClient::with_body(&payload);
        let repo = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap();

        assert_eq!(repo.name, "convoychat");
        assert_eq!(repo.star_count, 38000);
        assert_eq!(repo.fork_count, 100);
    }

    #[tokio::test]
    async fn errors_when_user_found_but_repo_null() {
        let client = MockHttpClient::with_body(
            r#"{"data":{"user":{"repository":null},"organization":null}}"#,
        );
        let err = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "User Repository Not found");
    }

    #[tokio::test]
    async fn errors_when_org_found_but_repo_null() {
        let client = MockHttpClient::with_body(
            r#"{"data":{"user":null,"organization":{"repository":null}}}"#,
        );
        let err = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "Organization Repository Not found");
    }

    #[tokio::test]
    async fn errors_when_both_user_and_org_null() {
        let client = MockHttpClient::with_body(r#"{"data":{"user":null,"organization":null}}"#);
        let err = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "Not found");
    }

    #[tokio::test]
    async fn errors_when_repository_is_private() {
        let client = MockHttpClient::with_body(
            r#"{"data":{"user":{"repository":{"isPrivate":true}},"organization":null}}"#,
        );
        let err = fetch_repo(
            &client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "User Repository Not found");

        let org_client = MockHttpClient::with_body(
            r#"{"data":{"user":null,"organization":{"repository":{"isPrivate":true}}}}"#,
        );
        let err = fetch_repo(
            &org_client,
            &test_config(),
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "Organization Repository Not found");
    }

    #[tokio::test]
    async fn errors_on_unexpected_both_user_and_org_non_null() {
        let client = MockHttpClient::with_body(
            r#"{"data":{"user":{"repository":null},"organization":{"repository":null}}}"#,
        );
        let err = fetch_repo(&client, &test_config(), Some("a"), Some("b"))
            .await
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "Unexpected behavior");
    }

    #[tokio::test]
    async fn missing_params_returns_expected_messages_and_secondary_example() {
        let client = MockHttpClient::with_body(r"{}");
        let cfg = test_config();

        let err_both = fetch_repo(&client, &cfg, None, None).await.unwrap_err();
        assert_eq!(err_both.kind(), ErrorKind::MissingParam);
        assert_eq!(
            err_both.message(),
            "Missing params \"username\", \"repo\" make sure you pass the parameters in URL"
        );
        assert_eq!(err_both.secondary_message(), Some(URL_EXAMPLE));

        let err_user = fetch_repo(&client, &cfg, Some(""), Some("r"))
            .await
            .unwrap_err();
        assert_eq!(err_user.kind(), ErrorKind::MissingParam);
        assert_eq!(
            err_user.message(),
            "Missing params \"username\" make sure you pass the parameters in URL"
        );

        let err_repo = fetch_repo(&client, &cfg, Some("u"), None)
            .await
            .unwrap_err();
        assert_eq!(err_repo.kind(), ErrorKind::MissingParam);
        assert_eq!(
            err_repo.message(),
            "Missing params \"repo\" make sure you pass the parameters in URL"
        );
    }

    #[tokio::test]
    async fn errors_without_http_request_when_no_token_configured() {
        let client = MockHttpClient::with_body(r"{}");
        let test_mode_no_pats = AppConfig {
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        };
        let err = fetch_repo(
            &client,
            &test_mode_no_pats,
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NoTokens);
        assert_eq!(err.message(), "No GitHub API tokens found");
        assert!(client.requests.lock().unwrap().is_empty());

        let prod_mode_no_pats = AppConfig::default();
        let err = fetch_repo(
            &client,
            &prod_mode_no_pats,
            Some("anuraghazra"),
            Some("convoychat"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NoTokens);
        assert!(client.requests.lock().unwrap().is_empty());
    }
}
