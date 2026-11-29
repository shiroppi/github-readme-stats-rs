//! Transport-agnostic async HTTP client abstraction (`src/common/http.js` + `axios`).

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::error::{CardError, ErrorKind};

/// Canonical GitHub GraphQL API endpoint.
pub(crate) const GITHUB_GRAPHQL_URL: &str = "https://api.github.com/graphql";

/// Connect timeout enforced on upstream HTTP requests (2 seconds).
const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Overall per-request timeout enforced on upstream HTTP requests (5 seconds).
const UPSTREAM_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Maximum upstream HTTP response body size read into memory (5 MiB).
const MAX_UPSTREAM_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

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
    /// Creates a new client with bounded timeouts, redirects disabled,
    /// default `reqwest` TLS configuration, and User-Agent.
    ///
    /// # Errors
    /// Returns [`CardError`] if building the underlying `reqwest::Client` fails.
    pub fn new() -> Result<Self, CardError> {
        let client = reqwest::Client::builder()
            .user_agent("github-readme-stats-rs")
            .connect_timeout(UPSTREAM_CONNECT_TIMEOUT)
            .timeout(UPSTREAM_REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(CardError::from_reqwest)?;
        Ok(Self { client })
    }

    /// Wraps an already-configured [`reqwest::Client`].
    pub fn from_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

/// Builds a transport [`CardError`] when an upstream response body exceeds `max_bytes`.
fn response_too_large_error(max_bytes: usize) -> CardError {
    CardError::custom(
        ErrorKind::HttpTransport,
        format!("upstream response body exceeds maximum size of {max_bytes} bytes"),
        None,
    )
}

/// Async source of response body chunks for [`read_body_capped`].
trait BodyChunkSource {
    /// Advertised `Content-Length`, if present.
    fn content_length(&self) -> Option<u64>;

    /// Reads the next chunk and passes its slice to `on_chunk`.
    /// Returns `Ok(true)` when a chunk was yielded, or `Ok(false)` at EOF.
    fn next_chunk_with<F>(
        &mut self,
        on_chunk: F,
    ) -> impl Future<Output = Result<bool, CardError>> + Send
    where
        F: FnOnce(&[u8]) -> Result<(), CardError> + Send;
}

impl BodyChunkSource for reqwest::Response {
    fn content_length(&self) -> Option<u64> {
        Self::content_length(self)
    }

    async fn next_chunk_with<F>(&mut self, on_chunk: F) -> Result<bool, CardError>
    where
        F: FnOnce(&[u8]) -> Result<(), CardError> + Send,
    {
        let Some(chunk) = self.chunk().await.map_err(CardError::from_reqwest)? else {
            return Ok(false);
        };
        on_chunk(&chunk)?;
        Ok(true)
    }
}

/// Reads an async sequence of byte chunks into a UTF-8 [`String`], enforcing
/// `max_bytes` both upfront (via optional `content_length`) and incrementally
/// per chunk.
async fn read_body_capped<S: BodyChunkSource>(
    mut source: S,
    max_bytes: usize,
) -> Result<String, CardError> {
    let max_bytes_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    if let Some(len) = source.content_length()
        && len > max_bytes_u64
    {
        return Err(response_too_large_error(max_bytes));
    }

    let mut buf = Vec::new();
    while source
        .next_chunk_with(|chunk| {
            if chunk.len() > max_bytes.saturating_sub(buf.len()) {
                return Err(response_too_large_error(max_bytes));
            }
            buf.extend_from_slice(chunk);
            Ok(())
        })
        .await?
    {}

    String::from_utf8(buf).map_err(|err| {
        CardError::with_source(
            ErrorKind::UpstreamDecode,
            format!("upstream response body is not valid UTF-8: {err}"),
            None,
            err,
        )
    })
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
            let body = read_body_capped(response, MAX_UPSTREAM_RESPONSE_BYTES).await?;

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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    struct InMemoryChunks {
        content_length: Option<u64>,
        chunks: std::vec::IntoIter<Vec<u8>>,
        reads: Arc<AtomicUsize>,
    }

    impl InMemoryChunks {
        fn new(content_length: Option<u64>, chunks: Vec<Vec<u8>>) -> (Self, Arc<AtomicUsize>) {
            let reads = Arc::new(AtomicUsize::new(0));
            (
                Self {
                    content_length,
                    chunks: chunks.into_iter(),
                    reads: Arc::clone(&reads),
                },
                reads,
            )
        }
    }

    impl BodyChunkSource for InMemoryChunks {
        fn content_length(&self) -> Option<u64> {
            self.content_length
        }

        async fn next_chunk_with<F>(&mut self, on_chunk: F) -> Result<bool, CardError>
        where
            F: FnOnce(&[u8]) -> Result<(), CardError> + Send,
        {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let Some(chunk) = self.chunks.next() else {
                return Ok(false);
            };
            on_chunk(&chunk)?;
            Ok(true)
        }
    }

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

    #[tokio::test]
    async fn read_body_capped_accepts_body_at_exact_cap() {
        let (source, _) = InMemoryChunks::new(Some(11), vec![b"hello ".to_vec(), b"world".to_vec()]);
        let body = read_body_capped(source, 11).await.unwrap();
        assert_eq!(body, "hello world");
    }

    #[tokio::test]
    async fn read_body_capped_errors_when_chunks_exceed_cap_and_stops_reading() {
        let (source, reads) = InMemoryChunks::new(
            None,
            vec![b"abcd".to_vec(), b"efgh".to_vec(), b"ijkl".to_vec()],
        );
        let err = read_body_capped(source, 7).await.unwrap_err();

        assert_eq!(err.kind(), ErrorKind::HttpTransport);
        assert!(err.message().contains("exceeds maximum size of 7 bytes"));
        assert_eq!(reads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn read_body_capped_short_circuits_when_content_length_exceeds_cap() {
        let (source, reads) = InMemoryChunks::new(Some(8), vec![b"a".to_vec()]);
        let err = read_body_capped(source, 7).await.unwrap_err();

        assert_eq!(err.kind(), ErrorKind::HttpTransport);
        assert!(err.message().contains("exceeds maximum size of 7 bytes"));
        assert_eq!(reads.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn read_body_capped_errors_on_invalid_utf8() {
        let (source, _) = InMemoryChunks::new(Some(2), vec![vec![0xFF, 0xFE]]);
        let err = read_body_capped(source, 16).await.unwrap_err();

        assert_eq!(err.kind(), ErrorKind::UpstreamDecode);
        assert!(err.message().contains("not valid UTF-8"));
    }

    #[tokio::test]
    async fn reqwest_http_client_rejects_response_exceeding_cap_via_content_length() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0_u8; 2048];
            let _ = socket.read(&mut buf).await;

            let advertised_len = MAX_UPSTREAM_RESPONSE_BYTES + 1;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {advertised_len}\r\nConnection: close\r\n\r\n"
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        });

        let client = ReqwestHttpClient::new().unwrap();
        let err = client
            .send(HttpRequest {
                method: http::Method::GET,
                url: format!("http://{addr}/oversized"),
                headers: Vec::new(),
                body: None,
            })
            .await
            .unwrap_err();

        server.await.unwrap();
        assert_eq!(err.kind(), ErrorKind::HttpTransport);
        assert!(err.message().contains("exceeds maximum size"));
    }

    #[tokio::test]
    async fn reqwest_http_client_rejects_chunked_response_exceeding_cap() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0_u8; 2048];
            let _ = socket.read(&mut buf).await;

            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
            if socket.write_all(headers.as_bytes()).await.is_err() {
                return;
            }

            let chunk_size = 64 * 1024;
            let chunk_header = format!("{chunk_size:x}\r\n");
            let chunk_payload = vec![b'a'; chunk_size];
            let chunks_needed = (MAX_UPSTREAM_RESPONSE_BYTES / chunk_size) + 2;
            for _ in 0..chunks_needed {
                if socket.write_all(chunk_header.as_bytes()).await.is_err()
                    || socket.write_all(&chunk_payload).await.is_err()
                    || socket.write_all(b"\r\n").await.is_err()
                {
                    return;
                }
            }
            let _ = socket.write_all(b"0\r\n\r\n").await;
        });

        let client = ReqwestHttpClient::new().unwrap();
        let err = client
            .send(HttpRequest {
                method: http::Method::GET,
                url: format!("http://{addr}/chunked-oversized"),
                headers: Vec::new(),
                body: None,
            })
            .await
            .unwrap_err();

        server.await.unwrap();
        assert_eq!(err.kind(), ErrorKind::HttpTransport);
        assert!(err.message().contains("exceeds maximum size"));
    }

    #[tokio::test]
    async fn reqwest_http_client_does_not_follow_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0_u8; 2048];
            let _ = socket.read(&mut buf).await;

            let reply = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{addr}/target\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });

        let client = ReqwestHttpClient::new().unwrap();
        let res = client
            .send(HttpRequest {
                method: http::Method::GET,
                url: format!("http://{addr}/start"),
                headers: Vec::new(),
                body: None,
            })
            .await
            .unwrap();

        server.await.unwrap();
        assert_eq!(res.status, 302);
        assert_eq!(res.status_text, "Found");
        assert_eq!(res.body, "");
    }
}
