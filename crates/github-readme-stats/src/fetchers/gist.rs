//! GitHub Gist fetcher (`src/fetchers/gist.js`).

use indexmap::IndexMap;

use crate::config::AppConfig;
use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::{HttpClient, github_graphql_request};
use crate::fetchers::retryer::{GraphqlEnvelope, retry_with_pats};

const GIST_QUERY: &str = r"
query gistInfo($gistName: String!) {
    viewer {
        gist(name: $gistName) {
            description
            owner {
                login
            }
            stargazerCount
            forks {
                totalCount
            }
            files {
                name
                language {
                    name
                }
                size
            }
        }
    }
}
";

/// Domain data returned by [`fetch_gist`] (`GistData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GistData {
    /// First file name of the gist.
    pub name: String,
    /// `owner/first_file_name`.
    pub name_with_owner: String,
    /// Optional gist description.
    pub description: Option<String>,
    /// Primary language calculated by summed byte size across gist files.
    pub language: Option<String>,
    /// Gist stargazer count.
    pub stars_count: u64,
    /// Gist fork count.
    pub forks_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct GistLanguage {
    name: String,
}

#[derive(Debug, serde::Deserialize)]
struct GistFile {
    name: String,
    language: Option<GistLanguage>,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, serde::Deserialize)]
struct GistOwner {
    login: String,
}

#[derive(Debug, serde::Deserialize)]
struct GistForks {
    #[serde(rename = "totalCount", default)]
    total_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct RawGist {
    description: Option<String>,
    owner: GistOwner,
    #[serde(rename = "stargazerCount", default)]
    stargazer_count: u64,
    forks: GistForks,
    #[serde(default)]
    files: Vec<GistFile>,
}

#[derive(Debug, serde::Deserialize)]
struct GistViewer {
    gist: Option<RawGist>,
}

#[derive(Debug, serde::Deserialize)]
struct GistQueryData {
    viewer: Option<GistViewer>,
}

/// Calculates the primary language of a gist by summed file sizes, preserving
/// JS insertion-order strict-`>` tie-breaking.
fn calculate_primary_language(files: &[GistFile]) -> Option<String> {
    let mut languages: IndexMap<&str, u64> = IndexMap::new();

    for file in files {
        if let Some(lang) = &file.language {
            if let Some(total) = languages.get_mut(lang.name.as_str()) {
                // JS checks `if (languages[name])` (truthy, i.e. != 0),
                // and `else { languages[name] = file.size }`. When existing
                // size is 0, `0 + file.size == file.size` either way.
                *total += file.size;
            } else {
                languages.insert(lang.name.as_str(), file.size);
            }
        }
    }

    let mut primary: Option<(&str, u64)> = None;
    for (lang, size) in languages {
        match primary {
            None => primary = Some((lang, size)),
            Some((_, best_size)) if size > best_size => {
                primary = Some((lang, size));
            }
            Some(_) => {}
        }
    }

    primary.map(|(lang, _)| lang.to_owned())
}

/// Fetches a GitHub Gist by ID matching `src/fetchers/gist.js`.
///
/// # Errors
/// Returns [`CardError`] when `id` is missing, GraphQL returns errors, gist is
/// `null` (`"Gist not found"`), or PAT retry fails.
pub async fn fetch_gist<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    id: Option<&str>,
) -> Result<GistData, CardError> {
    let Some(id) = id.filter(|s| !s.is_empty()) else {
        return Err(CardError::missing_params(
            ["id"],
            Some("/api/gist?id=GIST_ID"),
        ));
    };

    let variables = serde_json::json!({ "gistName": id });
    let response = retry_with_pats(config, |token, _retries| {
        let req = token.map(|tok| {
            let auth = format!("token {tok}");
            github_graphql_request(GIST_QUERY, &variables, &auth)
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

    let envelope: GraphqlEnvelope<GistQueryData> =
        serde_json::from_str(&response.body).map_err(CardError::from_json)?;
    if let Some(errors) = envelope.errors {
        let msg = errors
            .first()
            .and_then(|e| e.message.clone())
            .unwrap_or_else(|| "Unknown GraphQL error".to_owned());
        return Err(CardError::custom(
            ErrorKind::GraphqlError,
            msg,
            Some(String::new()),
        ));
    }

    let Some(gist) = envelope.data.and_then(|d| d.viewer).and_then(|v| v.gist) else {
        return Err(CardError::custom(
            ErrorKind::NotFound,
            "Gist not found",
            None,
        ));
    };

    let first_file_name = gist
        .files
        .first()
        .map(|f| f.name.clone())
        .ok_or_else(|| CardError::custom(ErrorKind::NotFound, "Gist has no files", None))?;
    let name_with_owner = format!("{}/{first_file_name}", gist.owner.login);
    let language = calculate_primary_language(&gist.files);

    Ok(GistData {
        name: first_file_name,
        name_with_owner,
        description: gist.description,
        language,
        stars_count: gist.stargazer_count,
        forks_count: gist.forks.total_count,
    })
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

    const GIST_DATA_JSON: &str = r#"{
      "data": {
        "viewer": {
          "gist": {
            "description": "List of countries and territories in English and Spanish: name, continent, capital, dial code, country codes, TLD, and area in sq km. Lista de países y territorios en Inglés y Español: nombre, continente, capital, código de teléfono, códigos de país, dominio y área en km cuadrados. Updated 2023",
            "owner": {
              "login": "Yizack"
            },
            "stargazerCount": 33,
            "forks": {
              "totalCount": 11
            },
            "files": [
              {
                "name": "countries.json",
                "language": {
                  "name": "JSON"
                },
                "size": 85858
              },
              {
                "name": "territories.txt",
                "language": {
                  "name": "Text"
                },
                "size": 87858
              },
              {
                "name": "countries_spanish.json",
                "language": {
                  "name": "JSON"
                },
                "size": 85858
              },
              {
                "name": "territories_spanish.txt",
                "language": {
                  "name": "Text"
                },
                "size": 87858
              }
            ]
          }
        }
      }
    }"#;

    #[tokio::test]
    async fn fetches_gist_correctly() {
        let client = MockHttpClient::with_body(GIST_DATA_JSON);
        let gist = fetch_gist(
            &client,
            &test_config(),
            Some("bbfce31e0217a3689c8d961a356cb10d"),
        )
        .await
        .unwrap();

        assert_eq!(
            gist,
            GistData {
                name: "countries.json".to_owned(),
                name_with_owner: "Yizack/countries.json".to_owned(),
                description: Some(
                    "List of countries and territories in English and Spanish: name, continent, capital, dial code, country codes, TLD, and area in sq km. Lista de países y territorios en Inglés y Español: nombre, continente, capital, código de teléfono, códigos de país, dominio y área en km cuadrados. Updated 2023".to_owned()
                ),
                language: Some("Text".to_owned()),
                stars_count: 33,
                forks_count: 11,
            }
        );
    }

    #[tokio::test]
    async fn errors_if_gist_not_found() {
        let client = MockHttpClient::with_body(r#"{"data":{"viewer":{"gist":null}}}"#);
        let err = fetch_gist(
            &client,
            &test_config(),
            Some("bbfce31e0217a3689c8d961a356cb10d"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.message(), "Gist not found");
    }

    #[tokio::test]
    async fn errors_if_response_contains_graphql_errors() {
        let client =
            MockHttpClient::with_body(r#"{"errors":[{"message":"Some test GraphQL error"}]}"#);
        let err = fetch_gist(
            &client,
            &test_config(),
            Some("bbfce31e0217a3689c8d961a356cb10d"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message(), "Some test GraphQL error");
        assert_eq!(err.secondary_message(), Some(""));
        assert!(err.show_repo_link());
    }

    #[tokio::test]
    async fn errors_if_id_not_provided() {
        let client = MockHttpClient::with_body(GIST_DATA_JSON);
        let err = fetch_gist(&client, &test_config(), None).await.unwrap_err();
        assert_eq!(err.kind(), ErrorKind::MissingParam);
        assert_eq!(
            err.message(),
            "Missing params \"id\" make sure you pass the parameters in URL"
        );
        assert_eq!(err.secondary_message(), Some("/api/gist?id=GIST_ID"));
    }

    #[tokio::test]
    async fn errors_without_http_request_when_no_token_configured() {
        let client = MockHttpClient::with_body(GIST_DATA_JSON);
        let test_mode_no_pats = AppConfig {
            runtime_mode: RuntimeMode::Test,
            ..AppConfig::default()
        };
        let err = fetch_gist(
            &client,
            &test_mode_no_pats,
            Some("bbfce31e0217a3689c8d961a356cb10d"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NoTokens);
        assert_eq!(err.message(), "No GitHub API tokens found");
        assert!(client.requests.lock().unwrap().is_empty());

        let prod_mode_no_pats = AppConfig::default();
        let err = fetch_gist(
            &client,
            &prod_mode_no_pats,
            Some("bbfce31e0217a3689c8d961a356cb10d"),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NoTokens);
        assert!(client.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn calculate_primary_language_tie_breaks_by_first_inserted() {
        let files = vec![
            GistFile {
                name: "a.rs".to_owned(),
                language: Some(GistLanguage {
                    name: "Rust".to_owned(),
                }),
                size: 100,
            },
            GistFile {
                name: "b.py".to_owned(),
                language: Some(GistLanguage {
                    name: "Python".to_owned(),
                }),
                size: 100,
            },
            GistFile {
                name: "no_lang".to_owned(),
                language: None,
                size: 500,
            },
        ];

        assert_eq!(calculate_primary_language(&files).as_deref(), Some("Rust"));
        assert_eq!(calculate_primary_language(&[]), None);
    }
}
