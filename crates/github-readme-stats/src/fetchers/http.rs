//! Transport-agnostic async HTTP client abstraction (`src/common/http.js` + `axios`).

use std::future::Future;
use std::pin::Pin;

use crate::error::CardError;

/// Canonical GitHub GraphQL API endpoint.
pub(crate) const GITHUB_GRAPHQL_URL: &str = "https://api.github.com/graphql";

/// Outgoing HTTP request descriptor passed through [`HttpClient::send`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// HTTP method (`GET` or `POST`).
    pub method: http::Method,
    /// Full destination URL.
    pub url: String,
    /// Request headers (`(name, value)` pairs).
    pub headers: Vec<(String, String)>,
    /// Optional UTF-8 JSON body payload.
    pub body: Option<String>,
}

/// Incoming HTTP response returned by [`HttpClient::send`].
///
/// Mirrors Axios behavior where non-2xx HTTP responses still carry status and
/// body for caller inspection (`retryer.js` checks `"Bad credentials"` /
/// `"Sorry. Your account was suspended."` and `wakatime.js` checks `200..=299`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code (e.g. `200`, `404`).
    pub status: u16,
    /// Canonical HTTP reason phrase / status text (e.g. `"OK"`, `"Not Found"`).
    pub status_text: String,
    /// Raw UTF-8 response body text.
    pub body: String,
}

/// Boxed `Send` future returned by [`HttpClient::send`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Async HTTP transport interface allowing live `reqwest` execution and
/// deterministic mocked responses in unit/differential tests.
pub trait HttpClient: Send + Sync {
    /// Executes an HTTP request and returns the raw status and body.
    fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>>;
}

/// Production [`HttpClient`] implementation backed by [`reqwest::Client`].
#[derive(Debug, Clone)]
pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    /// Creates a new client with default `reqwest` TLS configuration and User-Agent.
    ///
    /// # Errors
    /// Returns [`CardError`] if building the underlying `reqwest::Client` fails.
    pub fn new() -> Result<Self, CardError> {
        let client = reqwest::Client::builder()
            .user_agent("github-readme-stats-rs")
            .build()
            .map_err(CardError::from_reqwest)?;
        Ok(Self { client })
    }

    /// Wraps an already-configured [`reqwest::Client`].
    pub fn from_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl HttpClient for ReqwestHttpClient {
    fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
        Box::pin(async move {
            let mut builder = self.client.request(request.method, &request.url);
            for (name, value) in request.headers {
                builder = builder.header(name, value);
            }
            if let Some(body) = request.body {
                builder = builder.body(body);
            }

            let response = builder.send().await.map_err(CardError::from_reqwest)?;
            let status = response.status();
            let status_text = status.canonical_reason().unwrap_or("").to_owned();
            let body = response.text().await.map_err(CardError::from_reqwest)?;

            Ok(HttpResponse {
                status: status.as_u16(),
                status_text,
                body,
            })
        })
    }
}

/// Helper building a GitHub GraphQL `POST` request (`src/common/http.js`).
pub(crate) fn github_graphql_request(
    query: &str,
    variables: &serde_json::Value,
    authorization_header: &str,
) -> HttpRequest {
    let payload = serde_json::json!({
        "query": query,
        "variables": variables,
    });
    HttpRequest {
        method: http::Method::POST,
        url: GITHUB_GRAPHQL_URL.to_owned(),
        headers: vec![
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("Authorization".to_owned(), authorization_header.to_owned()),
        ],
        body: Some(payload.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn github_graphql_request_builds_expected_post_request() {
        let vars = serde_json::json!({ "login": "anuraghazra" });
        let req = github_graphql_request("query { viewer { login } }", &vars, "token abc");

        assert_eq!(req.method, http::Method::POST);
        assert_eq!(req.url, GITHUB_GRAPHQL_URL);
        assert_eq!(
            req.headers,
            vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                ("Authorization".to_owned(), "token abc".to_owned()),
            ]
        );
        let parsed: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(
            parsed,
            serde_json::json!({
                "query": "query { viewer { login } }",
                "variables": { "login": "anuraghazra" },
            })
        );
    }

    #[tokio::test]
    async fn reqwest_http_client_returns_non_2xx_response_without_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0_u8; 2048];
            let n = socket.read(&mut buf).await.unwrap();
            let raw_req = String::from_utf8_lossy(&buf[..n]).to_string();

            let body = r#"{"message":"Bad credentials"}"#;
            let reply = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
            raw_req
        });

        let client = ReqwestHttpClient::new().unwrap();
        let res = client
            .send(HttpRequest {
                method: http::Method::POST,
                url: format!("http://{addr}/graphql"),
                headers: vec![
                    ("Content-Type".to_owned(), "application/json".to_owned()),
                    ("Authorization".to_owned(), "bearer bad".to_owned()),
                ],
                body: Some(r#"{"query":"{}"}"#.to_owned()),
            })
            .await
            .unwrap();

        let raw_req = server.await.unwrap();
        assert!(raw_req.starts_with("POST /graphql HTTP/1.1"));
        assert!(raw_req.contains("authorization: bearer bad"));
        assert_eq!(res.status, 401);
        assert_eq!(res.status_text, "Unauthorized");
        assert_eq!(res.body, r#"{"message":"Bad credentials"}"#);
    }
}
