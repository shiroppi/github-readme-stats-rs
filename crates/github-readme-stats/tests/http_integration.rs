//! Comprehensive HTTP integration tests covering all 7 API routes and `/` redirect
//! through `github_readme_stats::build_router`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::body::to_bytes;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, EXPIRES, LOCATION, PRAGMA,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, Request, StatusCode};
use tower::ServiceExt as _;

use github_readme_stats::{
    ApiToken, AppConfig, AppState, BoxFuture, CardError, ErrorKind, HttpClient, HttpRequest,
    HttpResponse, NamedPat, ROOT_REDIRECT_URL, RuntimeMode, build_router,
};

#[derive(Debug, Clone)]
struct RecordedHttpExchange {
    url: String,
    #[expect(dead_code, reason = "kept for request debugging")]
    headers: Vec<(String, String)>,
}

struct MockHttpClient {
    responses: Mutex<VecDeque<Result<HttpResponse, String>>>,
    requests: Arc<Mutex<Vec<RecordedHttpExchange>>>,
}

impl MockHttpClient {
    fn new(
        responses: Vec<Result<HttpResponse, String>>,
    ) -> (Self, Arc<Mutex<Vec<RecordedHttpExchange>>>) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let client = Self {
            responses: Mutex::new(responses.into()),
            requests: Arc::clone(&requests),
        };
        (client, requests)
    }
}

impl HttpClient for MockHttpClient {
    fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
        if let Ok(mut guard) = self.requests.lock() {
            guard.push(RecordedHttpExchange {
                url: request.url,
                headers: request.headers,
            });
        }
        let item = match self.responses.lock() {
            Ok(mut queue) => {
                if queue.len() > 1 {
                    queue.pop_front()
                } else {
                    queue.front().cloned()
                }
            }
            Err(_) => None,
        };
        let res = match item {
            Some(Ok(resp)) => Ok(resp),
            Some(Err(msg)) => Err(CardError::custom(ErrorKind::HttpTransport, msg, None)),
            None => Ok(HttpResponse {
                status: 200,
                status_text: "OK".to_owned(),
                body: "{}".to_owned(),
            }),
        };
        Box::pin(async move { res })
    }
}

fn default_pats() -> Vec<NamedPat> {
    vec![
        NamedPat {
            name: "PAT_1".to_owned(),
            token: ApiToken::new("tok1"),
        },
        NamedPat {
            name: "PAT_2".to_owned(),
            token: ApiToken::new("tok2"),
        },
    ]
}

fn app_with_config(
    config: AppConfig,
    responses: Vec<Result<HttpResponse, String>>,
) -> (axum::Router, Arc<Mutex<Vec<RecordedHttpExchange>>>) {
    let (client, reqs) = MockHttpClient::new(responses);
    (build_router(AppState::new(config, client)), reqs)
}

fn prod_app(
    responses: Vec<Result<HttpResponse, String>>,
) -> (axum::Router, Arc<Mutex<Vec<RecordedHttpExchange>>>) {
    app_with_config(
        AppConfig {
            pats: default_pats(),
            runtime_mode: RuntimeMode::Production,
            ..AppConfig::default()
        },
        responses,
    )
}

fn prod_app_with_status(
    responses: Vec<Result<HttpResponse, String>>,
) -> (axum::Router, Arc<Mutex<Vec<RecordedHttpExchange>>>) {
    app_with_config(
        AppConfig {
            pats: default_pats(),
            enable_status_endpoints: true,
            runtime_mode: RuntimeMode::Production,
            ..AppConfig::default()
        },
        responses,
    )
}

async fn send_get(app: axum::Router, uri: &str) -> (StatusCode, HeaderMap, String) {
    let Ok(req) = Request::builder().uri(uri).body(axum::body::Body::empty()) else {
        panic!("invalid test request URI: {uri}");
    };
    let resp = match app.oneshot(req).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    let status = resp.status();
    let headers = resp.headers().clone();
    let Ok(bytes) = to_bytes(resp.into_body(), 4 * 1024 * 1024).await else {
        panic!("failed to read response body for {uri}");
    };
    let Ok(body) = String::from_utf8(bytes.to_vec()) else {
        panic!("response body was not valid UTF-8 for {uri}");
    };
    (status, headers, body)
}

fn ok_json(body: &str) -> Result<HttpResponse, String> {
    if body.is_empty() {
        return Err("empty mock json".to_owned());
    }
    Ok(HttpResponse {
        status: 200,
        status_text: "OK".to_owned(),
        body: body.to_owned(),
    })
}

fn status_json(status: u16, status_text: &str, body: &str) -> Result<HttpResponse, String> {
    if status == 0 {
        return Err("invalid status".to_owned());
    }
    Ok(HttpResponse {
        status,
        status_text: status_text.to_owned(),
        body: body.to_owned(),
    })
}

fn sample_stats_graphql() -> String {
    serde_json::json!({
        "data": {
            "user": {
                "name": "Anurag Hazra",
                "login": "anuraghazra",
                "commits": { "totalCommitContributions": 200 },
                "reviews": { "totalPullRequestReviewContributions": 50 },
                "repositoriesContributedTo": { "totalCount": 50 },
                "pullRequests": { "totalCount": 400 },
                "mergedPullRequests": { "totalCount": 320 },
                "openIssues": { "totalCount": 250 },
                "closedIssues": { "totalCount": 50 },
                "followers": { "totalCount": 100 },
                "repositoryDiscussions": { "totalCount": 10 },
                "repositoryDiscussionComments": { "totalCount": 40 },
                "repositories": {
                    "totalCount": 1,
                    "nodes": [{ "name": "convoychat", "stargazers": { "totalCount": 100 } }],
                    "pageInfo": { "hasNextPage": false, "endCursor": null }
                }
            }
        }
    })
    .to_string()
}

fn sample_repo_graphql() -> String {
    serde_json::json!({
        "data": {
            "user": {
                "repository": {
                    "name": "convoychat",
                    "nameWithOwner": "anuraghazra/convoychat",
                    "isPrivate": false,
                    "isArchived": false,
                    "isTemplate": false,
                    "stargazers": { "totalCount": 38000 },
                    "description": "Help us take over the world!",
                    "primaryLanguage": { "color": "#2b7489", "id": "MDg6TGFuZ3VhZ2UyODc=", "name": "TypeScript" },
                    "forkCount": 100
                }
            },
            "organization": null
        }
    })
    .to_string()
}

fn sample_top_langs_graphql() -> String {
    serde_json::json!({
        "data": {
            "user": {
                "repositories": {
                    "nodes": [
                        {
                            "name": "repo1",
                            "languages": {
                                "edges": [
                                    { "size": 250, "node": { "color": "#0f0", "name": "HTML" } },
                                    { "size": 200, "node": { "color": "#0ff", "name": "JavaScript" } }
                                ]
                            }
                        }
                    ]
                }
            }
        }
    })
    .to_string()
}

fn sample_wakatime_json() -> String {
    serde_json::json!({
        "data": {
            "languages": [
                { "name": "Rust", "text": "12 hrs 30 mins", "percent": 75.5, "hours": 12, "minutes": 30, "digital": "12:30", "total_seconds": 45000.0 },
                { "name": "TypeScript", "text": "4 hrs 5 mins", "percent": 24.5, "hours": 4, "minutes": 5, "digital": "4:05", "total_seconds": 14700.0 }
            ],
            "range": "last_7_days",
            "is_coding_activity_visible": true,
            "is_other_usage_visible": true,
            "username": "ffflabs"
        }
    })
    .to_string()
}

fn sample_gist_graphql() -> String {
    serde_json::json!({
        "data": {
            "viewer": {
                "gist": {
                    "description": "List of countries",
                    "owner": { "login": "Yizack" },
                    "stargazerCount": 33,
                    "forks": { "totalCount": 11 },
                    "files": [
                        { "name": "countries.json", "language": { "name": "JSON" }, "size": 85858 }
                    ]
                }
            }
        }
    })
    .to_string()
}

#[tokio::test]
async fn root_route_redirects_temporarily_to_upstream_repo() {
    let (app, _) = prod_app(vec![]);
    let (status, headers, _) = send_get(app, "/").await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers[LOCATION], ROOT_REDIRECT_URL);
}

#[tokio::test]
async fn happy_paths_and_options_across_all_five_card_endpoints() {
    // /api (stats)
    let (app, _) = prod_app(vec![ok_json(&sample_stats_graphql())]);
    let (status, headers, body) = send_get(
        app,
        "/api?username=anuraghazra&show_icons=true&theme=radical&show=reviews,prs_merged&number_format=long&rank_icon=percentile",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=86400, s-maxage=86400, stale-while-revalidate=86400"
    );
    assert!(body.contains("Anurag Hazra's GitHub Stats"));
    assert!(body.contains("Total PRs Merged:"));
    assert!(body.contains("Total PRs Reviewed:"));
    assert!(body.contains("@keyframes rankAnimation"));

    // /api/pin
    let (app, _) = prod_app(vec![ok_json(&sample_repo_graphql())]);
    let (status, headers, body) = send_get(
        app,
        "/api/pin?username=anuraghazra&repo=convoychat&show_owner=true",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=864000, s-maxage=864000, stale-while-revalidate=86400"
    );
    assert!(body.contains("anuraghazra/convoychat"));
    assert!(body.contains("38k"));

    // /api/top-langs
    let (app, _) = prod_app(vec![ok_json(&sample_top_langs_graphql())]);
    let (status, headers, body) = send_get(
        app,
        "/api/top-langs?username=anuraghazra&layout=donut&stats_format=bytes",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=518400, s-maxage=518400, stale-while-revalidate=86400"
    );
    assert!(body.contains("Most Used Languages"));
    assert!(body.contains("250.0 B"));

    // /api/wakatime
    let (app, reqs) = app_with_config(
        AppConfig {
            pats: default_pats(),
            wakatime_api_domains: vec!["wakatime.com".to_owned(), "custom.waka.dev".to_owned()],
            runtime_mode: RuntimeMode::Production,
            ..AppConfig::default()
        },
        vec![ok_json(&sample_wakatime_json())],
    );
    let (status, headers, body) = send_get(
        app,
        "/api/wakatime?username=ffflabs&layout=compact&display_format=percent&api_domain=custom.waka.dev/",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=86400, s-maxage=86400, stale-while-revalidate=86400"
    );
    assert!(body.contains("WakaTime Stats"));
    assert!(body.contains("75.50 %"));
    {
        let recorded = reqs.lock().expect("reqs lock");
        assert_eq!(
            recorded[0].url,
            "https://custom.waka.dev/api/v1/users/ffflabs/stats?is_including_today=true"
        );
    }

    // /api/gist
    let (app, _) = prod_app(vec![ok_json(&sample_gist_graphql())]);
    let (status, headers, body) = send_get(
        app,
        "/api/gist?id=bbfce31e0217a3689c8d961a356cb10d&show_owner=true",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=172800, s-maxage=172800, stale-while-revalidate=86400"
    );
    assert!(body.contains("Yizack/countries.json"));
}

#[tokio::test]
async fn cache_header_modes_cover_clamping_zero_env_override_dev_and_error() {
    // 1. Clamped cache_seconds=50000 on /api
    let (app, _) = prod_app(vec![ok_json(&sample_stats_graphql())]);
    let (_, headers, _) = send_get(app, "/api?username=anuraghazra&cache_seconds=50000").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=50000, s-maxage=50000, stale-while-revalidate=86400"
    );
    assert!(headers.get(PRAGMA).is_none());

    // 2. cache_seconds=0 on /api is clamped to STATS_CARD.MIN (43200) — does NOT disable cache!
    let (app, _) = prod_app(vec![ok_json(&sample_stats_graphql())]);
    let (_, headers, _) = send_get(app, "/api?username=anuraghazra&cache_seconds=0").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=43200, s-maxage=43200, stale-while-revalidate=86400"
    );

    // 3. CACHE_SECONDS=10000 env override bypasses card bounds
    let (app, _) = app_with_config(
        AppConfig {
            pats: default_pats(),
            cache_seconds_override: Some(10_000),
            ..AppConfig::default()
        },
        vec![ok_json(&sample_stats_graphql())],
    );
    let (_, headers, _) = send_get(app, "/api?username=anuraghazra").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=10000, s-maxage=10000, stale-while-revalidate=86400"
    );

    // 4. CACHE_SECONDS=0 disables caching on both success and error responses
    let (app, _) = app_with_config(
        AppConfig {
            pats: default_pats(),
            cache_seconds_override: Some(0),
            ..AppConfig::default()
        },
        vec![ok_json(&sample_stats_graphql())],
    );
    let (_, headers, _) = send_get(app, "/api?username=anuraghazra").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0"
    );
    assert_eq!(headers[PRAGMA], "no-cache");
    assert_eq!(headers[EXPIRES], "0");

    let (app_err, _) = app_with_config(
        AppConfig {
            pats: default_pats(),
            cache_seconds_override: Some(0),
            ..AppConfig::default()
        },
        vec![],
    );
    let (_, err_headers, _) = send_get(app_err, "/api").await;
    assert_eq!(
        err_headers[CACHE_CONTROL],
        "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0"
    );
    assert_eq!(err_headers[PRAGMA], "no-cache");
    assert_eq!(err_headers[EXPIRES], "0");

    // 5. NODE_ENV=development disables caching
    let (app, _) = app_with_config(
        AppConfig {
            pats: default_pats(),
            runtime_mode: RuntimeMode::Development,
            ..AppConfig::default()
        },
        vec![ok_json(&sample_stats_graphql())],
    );
    let (_, headers, _) = send_get(app, "/api?username=anuraghazra").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "no-cache, no-store, must-revalidate, max-age=0, s-maxage=0"
    );
    assert_eq!(headers[PRAGMA], "no-cache");
    assert_eq!(headers[EXPIRES], "0");

    // 6. Error response uses 600s cache in production
    let (app, _) = prod_app(vec![]);
    let (_, headers, _) = send_get(app, "/api").await;
    assert_eq!(
        headers[CACHE_CONTROL],
        "max-age=600, s-maxage=600, stale-while-revalidate=86400"
    );
}

#[tokio::test]
async fn access_control_covers_whitelist_gist_whitelist_and_blacklist() {
    // Default blacklist blocks renovate-bot on /api, /api/pin, /api/top-langs, NOT /api/wakatime
    for route in [
        "/api?username=renovate-bot",
        "/api/pin?username=renovate-bot&repo=r",
        "/api/top-langs?username=renovate-bot",
    ] {
        let (app, _) = prod_app(vec![]);
        let (status, headers, body) = send_get(app, route).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert!(body.contains("This username is blacklisted"));
        assert!(body.contains("Please deploy your own instance"));
        assert!(!body.contains("https://tiny.one/readme-stats"));
    }

    // WakaTime does NOT apply username blacklist when whitelist is None
    let (app, _) = prod_app(vec![ok_json(&sample_wakatime_json())]);
    let (_, _, body) = send_get(app, "/api/wakatime?username=renovate-bot").await;
    assert!(body.contains("WakaTime Stats"));

    // WHITELIST blocks non-whitelisted usernames (including wakatime) and overrides blacklist
    let cfg = AppConfig {
        pats: default_pats(),
        whitelist: Some(vec!["renovate-bot".to_owned(), "alice".to_owned()]),
        gist_whitelist: Some(vec!["gist-ok".to_owned()]),
        ..AppConfig::default()
    };
    let (app, _) = app_with_config(cfg.clone(), vec![]);
    let (_, _, body) = send_get(app, "/api?username=bob").await;
    assert!(body.contains("This username is not whitelisted"));

    let (app, _) = app_with_config(cfg.clone(), vec![ok_json(&sample_stats_graphql())]);
    let (_, _, body) = send_get(app, "/api?username=renovate-bot").await;
    assert!(body.contains("Anurag Hazra's GitHub Stats"));

    let (app, _) = app_with_config(cfg.clone(), vec![]);
    let (_, _, body) = send_get(app, "/api/wakatime?username=bob").await;
    assert!(body.contains("This username is not whitelisted"));

    // GIST_WHITELIST blocks non-whitelisted gist IDs and allows whitelisted ones
    let (app, _) = app_with_config(cfg.clone(), vec![]);
    let (_, _, body) = send_get(app, "/api/gist?id=other-gist").await;
    assert!(body.contains("This gist ID is not whitelisted"));

    let (app, _) = app_with_config(cfg, vec![ok_json(&sample_gist_graphql())]);
    let (_, _, body) = send_get(app, "/api/gist?id=gist-ok").await;
    assert!(body.contains("countries.json"));
}

#[tokio::test]
async fn error_paths_across_all_endpoints_match_parity_contract() {
    // 1. MissingParam errors
    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api").await;
    assert!(body.contains("Missing params \"username\""));
    assert!(body.contains("<tspan x=\"25\" dy=\"18\" class=\"gray\"></tspan>"));
    assert!(!body.contains("https://tiny.one/readme-stats"));

    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/pin").await;
    assert!(body.contains("Missing params \"username\", \"repo\""));
    assert!(body.contains("/api/pin?username=USERNAME&amp;repo=REPO_NAME"));

    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/top-langs").await;
    assert!(body.contains("Missing params \"username\""));

    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/wakatime").await;
    assert!(body.contains("Missing params \"username\""));

    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/gist").await;
    assert!(body.contains("Missing params \"id\""));
    assert!(body.contains("/api/gist?id=GIST_ID"));

    // 2. NO_TOKENS
    let (app, _) = app_with_config(
        AppConfig {
            pats: Vec::new(),
            runtime_mode: RuntimeMode::Production,
            ..AppConfig::default()
        },
        vec![],
    );
    let (_, _, body) = send_get(app, "/api?username=alice").await;
    assert!(body.contains("No GitHub API tokens found"));
    assert!(body.contains("PAT_1"));
    assert!(body.contains("https://tiny.one/readme-stats"));

    // 3. MAX_RETRY after exhausting PATs on RATE_LIMITED
    let rate_limit_body = serde_json::json!({
        "errors": [{ "type": "RATE_LIMITED", "message": "API rate limit exceeded" }]
    })
    .to_string();
    let (app, _) = prod_app(vec![ok_json(&rate_limit_body)]);
    let (_, _, body) = send_get(app, "/api?username=alice").await;
    assert!(body.contains("Downtime due to GitHub API rate limiting"));
    assert!(body.contains("You can deploy own instance"));

    // 4. USER_NOT_FOUND
    let not_found_body = serde_json::json!({
        "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve to a User with the login of 'nobody'." }]
    })
    .to_string();
    let (app, _) = prod_app(vec![ok_json(&not_found_body)]);
    let (_, _, body) = send_get(app, "/api?username=nobody").await;
    assert!(body.contains("Could not resolve to a User"));
    assert!(body.contains("Make sure the provided username is not an organization"));

    // 5. Invalid locale wording: "Language not found" on 4 routes vs "Locale not found" on /api/top-langs
    for route in [
        "/api?username=alice&locale=xx",
        "/api/pin?username=alice&repo=r&locale=xx",
        "/api/wakatime?username=alice&locale=xx",
        "/api/gist?id=123&locale=xx",
    ] {
        let (app, _) = prod_app(vec![]);
        let (_, _, body) = send_get(app, route).await;
        assert!(
            body.contains("Language not found"),
            "route {route} body={body}"
        );
    }
    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/top-langs?username=alice&locale=xx").await;
    assert!(body.contains("Locale not found"));

    // 6. Invalid / duplicate layout & stats_format on /api/top-langs
    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/top-langs?username=alice&layout=pie&layout=donut").await;
    assert!(body.contains("Incorrect layout input"));

    let (app, _) = prod_app(vec![]);
    let (_, _, body) = send_get(app, "/api/top-langs?username=alice&stats_format=lines").await;
    assert!(body.contains("Incorrect stats_format input"));

    // 7. WakaTime 404
    let (app, _) = prod_app(vec![status_json(404, "Not Found", "{}")]);
    let (_, _, body) = send_get(app, "/api/wakatime?username=nobody").await;
    assert!(body.contains("Could not resolve to a User with the login of 'nobody'"));
    assert!(body.contains("Make sure you have a public WakaTime profile"));

    // 8. Repo not found (user vs org vs private)
    let (app, _) = prod_app(vec![ok_json(
        r#"{"data":{"user":{"repository":null},"organization":null}}"#,
    )]);
    let (_, _, body) = send_get(app, "/api/pin?username=alice&repo=missing").await;
    assert!(body.contains("User Repository Not found"));

    let (app, _) = prod_app(vec![ok_json(
        r#"{"data":{"user":null,"organization":{"repository":null}}}"#,
    )]);
    let (_, _, body) = send_get(app, "/api/pin?username=org&repo=missing").await;
    assert!(body.contains("Organization Repository Not found"));

    let (app, _) = prod_app(vec![ok_json(
        r#"{"data":{"user":{"repository":{"name":"secret","nameWithOwner":"alice/secret","isPrivate":true,"isArchived":false,"isTemplate":false,"stargazers":{"totalCount":0},"description":null,"primaryLanguage":null,"forkCount":0}},"organization":null}}"#,
    )]);
    let (_, _, body) = send_get(app, "/api/pin?username=alice&repo=secret").await;
    assert!(body.contains("User Repository Not found"));

    // 9. Gist not found
    let (app, _) = prod_app(vec![ok_json(r#"{"data":{"viewer":{"gist":null}}}"#)]);
    let (_, _, body) = send_get(app, "/api/gist?id=missing").await;
    assert!(body.contains("Gist not found"));
}

#[tokio::test]
async fn status_endpoints_disabled_by_default_return_404_while_cards_work() {
    for uri in [
        "/api/status/up",
        "/api/status/up/",
        "/api/status/pat-info",
        "/api/status/pat-info/",
    ] {
        let (app, _) = prod_app(vec![]);
        let (status, _, _) = send_get(app, uri).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "expected 404 for disabled status route {uri}"
        );
    }

    // Card routes still respond normally when status endpoints are disabled.
    let (app, _) = prod_app(vec![ok_json(&sample_stats_graphql())]);
    let (status, headers, body) = send_get(app, "/api?username=anuraghazra").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert!(body.contains("Anurag Hazra's GitHub Stats"));
}

#[tokio::test]
async fn status_endpoints_cover_up_and_pat_info_with_sorted_details() {
    // /api/status/up: boolean, json, shields, failure no-store
    let up_ok = ok_json(r#"{"data":{"rateLimit":{"remaining":4986}}}"#);
    for (uri, expected) in [
        ("/api/status/up", "true"),
        ("/api/status/up/", "true"),
        ("/api/status/up?type=boolean", "true"),
        ("/api/status/up?type=json", r#"{"up":true}"#),
        (
            "/api/status/up?type=shields",
            r#"{"schemaVersion":1,"label":"Public Instance","message":"up","color":"brightgreen","isError":true}"#,
        ),
    ] {
        let (app, _) = prod_app_with_status(vec![up_ok.clone()]);
        let (status, headers, body) = send_get(app, uri).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "max-age=0, s-maxage=300");
        assert_eq!(body, expected);
    }

    let (app, _) = prod_app_with_status(vec![Err("Network Error".to_owned())]);
    let (status, headers, body) = send_get(app, "/api/status/up?type=shields").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).expect("json"),
        serde_json::json!({
            "schemaVersion": 1,
            "label": "Public Instance",
            "message": "down",
            "color": "red",
            "isError": true
        })
    );

    // /api/status/pat-info: valid, exhausted, expired, suspended, error PATs + lexicographical key sorting (PAT_1, PAT_10, PAT_2)
    let cfg = AppConfig {
        pats: vec![
            NamedPat {
                name: "PAT_2".to_owned(),
                token: ApiToken::new("t2"),
            },
            NamedPat {
                name: "PAT_10".to_owned(),
                token: ApiToken::new("t10"),
            },
            NamedPat {
                name: "PAT_1".to_owned(),
                token: ApiToken::new("t1"),
            },
            NamedPat {
                name: "PAT_3".to_owned(),
                token: ApiToken::new("t3"),
            },
            NamedPat {
                name: "PAT_4".to_owned(),
                token: ApiToken::new("t4"),
            },
        ],
        enable_status_endpoints: true,
        runtime_mode: RuntimeMode::Production,
        ..AppConfig::default()
    };
    let future_reset = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
    let responses = vec![
        // AppConfig::from_env_iter sorts by BTreeMap, while explicit vec order in AppConfig is preserved for pat probing,
        // and PatInfoReport::details uses BTreeMap so keys are ALWAYS sorted lexicographically: PAT_1, PAT_10, PAT_2, PAT_3, PAT_4!
        ok_json(r#"{"data":{"rateLimit":{"remaining":4500}}}"#),
        ok_json(&format!(
            r#"{{"errors":[{{"type":"RATE_LIMITED","message":"limit"}}],"data":{{"rateLimit":{{"resetAt":"{future_reset}"}}}}}}"#
        )),
        status_json(401, "Unauthorized", r#"{"message":"Bad credentials"}"#),
        status_json(
            403,
            "Forbidden",
            r#"{"message":"Sorry. Your account was suspended."}"#,
        ),
        ok_json(r#"{"errors":[{"type":"SOME_ERROR","message":"boom"}]}"#),
    ];
    let (app, _) = app_with_config(cfg, responses);
    let (status, headers, body) = send_get(app, "/api/status/pat-info").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(headers[CACHE_CONTROL], "max-age=0, s-maxage=300");
    // Pretty-printed with 2 spaces
    assert!(body.contains("\n  \"validPATs\": [\n"));

    let parsed: serde_json::Value = serde_json::from_str(&body).expect("valid pat-info json");
    assert_eq!(parsed["validPATs"], serde_json::json!(["PAT_2"]));
    assert_eq!(parsed["exhaustedPATs"], serde_json::json!(["PAT_10"]));
    assert_eq!(parsed["expiredPATs"], serde_json::json!(["PAT_1"]));
    assert_eq!(parsed["suspendedPATs"], serde_json::json!(["PAT_3"]));
    assert_eq!(parsed["errorPATs"], serde_json::json!(["PAT_4"]));

    // Verify lexicographical order of details keys in serialized JSON
    let details_start = body.find("\"details\":").expect("details section");
    let details_slice = &body[details_start..];
    let idx_1 = details_slice.find("\"PAT_1\"").expect("PAT_1");
    let idx_10 = details_slice.find("\"PAT_10\"").expect("PAT_10");
    let idx_2 = details_slice.find("\"PAT_2\"").expect("PAT_2");
    assert!(
        idx_1 < idx_10 && idx_10 < idx_2,
        "expected lexicographical key order in details"
    );

    // /api/status/pat-info network error fallback -> no-store + "Something went wrong: ..."
    let (app, _) = prod_app_with_status(vec![Err("Network Error".to_owned())]);
    let (status, headers, body) = send_get(app, "/api/status/pat-info").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(headers[CACHE_CONTROL], "no-store");
    assert_eq!(body, "Something went wrong: Network Error");
}

const EXPECTED_SVG_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

#[tokio::test]
async fn svg_responses_include_csp_and_nosniff_headers_and_neutralize_query_payloads() {
    // 1. Happy-path SVG card responses carry CSP and X-Content-Type-Options headers.
    let (app, _) = prod_app(vec![ok_json(&sample_stats_graphql())]);
    let (status, headers, body) = send_get(
        app,
        "/api?username=anuraghazra&border_radius=4.5%22%2F%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E&bg_color=%22%2F%3E%3Cscript%3Ealert(2)%3C%2Fscript%3E,ff0000,00ff00",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(headers[CONTENT_SECURITY_POLICY], EXPECTED_SVG_CSP);
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(body.contains(r#"rx="4.5""#));
    assert!(!body.contains("<script>"));

    // 2. Error SVG responses also carry CSP and X-Content-Type-Options headers and neutralize bg_color angle.
    let (app, _) = prod_app(vec![]);
    let (status, headers, body) = send_get(
        app,
        "/api?bg_color=%22%2F%3E%3Cscript%3Ealert(2)%3C%2Fscript%3E,ff0000,00ff00",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
    assert_eq!(headers[CONTENT_SECURITY_POLICY], EXPECTED_SVG_CSP);
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(!body.contains("<script>"));
    assert!(body.contains("Missing params"));

    // 3. Other card endpoints (pin, top-langs, wakatime, gist) also carry the security headers.
    for (route, resp) in [
        (
            "/api/pin?username=anuraghazra&repo=convoychat",
            ok_json(&sample_repo_graphql()),
        ),
        (
            "/api/top-langs?username=anuraghazra",
            ok_json(&sample_top_langs_graphql()),
        ),
        (
            "/api/wakatime?username=ffflabs",
            ok_json(&sample_wakatime_json()),
        ),
        (
            "/api/gist?id=bbfce31e0217a3689c8d961a356cb10d",
            ok_json(&sample_gist_graphql()),
        ),
    ] {
        let (app, _) = prod_app(vec![resp]);
        let (status, headers, _) = send_get(app, route).await;
        assert_eq!(status, StatusCode::OK, "route {route}");
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml", "route {route}");
        assert_eq!(
            headers[CONTENT_SECURITY_POLICY], EXPECTED_SVG_CSP,
            "route {route}"
        );
        assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff", "route {route}");
    }
}

#[tokio::test]
async fn wakatime_api_domain_allowlist_blocks_disallowed_and_allows_configured_domains() {
    // 1. Default config rejects non-allowlisted domains with an error card and zero upstream calls.
    for disallowed in [
        "evil.example",
        "169.254.169.254",
        "wakatime.com//",
        "wakatime.com:8443",
        "wakatime.com/path",
        "/",
    ] {
        let (app, reqs) = prod_app(vec![ok_json(&sample_wakatime_json())]);
        let (status, headers, body) = send_get(
            app,
            &format!("/api/wakatime?username=ffflabs&api_domain={disallowed}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert_eq!(
            headers[CACHE_CONTROL],
            "max-age=600, s-maxage=600, stale-while-revalidate=86400"
        );
        assert!(body.contains("api_domain is not allowed"));
        let recorded = reqs.lock().expect("reqs lock");
        assert!(
            recorded.is_empty(),
            "disallowed api_domain {disallowed:?} must not trigger any upstream request"
        );
    }

    // 2. Default config allows wakatime.com, WAKATIME.COM (hostnames are case-insensitive),
    //    wakatime.com/ (single trailing slash), and empty api_domain.
    for (allowed_query, expected_url) in [
        (
            "/api/wakatime?username=ffflabs&api_domain=wakatime.com",
            "https://wakatime.com/api/v1/users/ffflabs/stats?is_including_today=true",
        ),
        (
            "/api/wakatime?username=ffflabs&api_domain=WAKATIME.COM",
            "https://WAKATIME.COM/api/v1/users/ffflabs/stats?is_including_today=true",
        ),
        (
            "/api/wakatime?username=ffflabs&api_domain=wakatime.com/",
            "https://wakatime.com/api/v1/users/ffflabs/stats?is_including_today=true",
        ),
        (
            "/api/wakatime?username=ffflabs&api_domain=",
            "https://wakatime.com/api/v1/users/ffflabs/stats?is_including_today=true",
        ),
    ] {
        let (app, reqs) = prod_app(vec![ok_json(&sample_wakatime_json())]);
        let (status, headers, body) = send_get(app, allowed_query).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "image/svg+xml");
        assert!(body.contains("WakaTime Stats"));
        let recorded = reqs.lock().expect("reqs lock");
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].url, expected_url);
    }

    // 3. Operator-added domains via WAKATIME_API_DOMAINS work (including host:port and trailing slash)
    //    while unlisted domains remain blocked without making upstream calls.
    let custom_cfg = AppConfig::from_env_iter([(
        "WAKATIME_API_DOMAINS",
        "wakatime.com,wakapi.dev,waka.internal:8443",
    )]);

    let (app, reqs) = app_with_config(custom_cfg.clone(), vec![ok_json(&sample_wakatime_json())]);
    let (status, _, body) = send_get(app, "/api/wakatime?username=ffflabs&api_domain=wakapi.dev").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("WakaTime Stats"));
    {
        let recorded = reqs.lock().expect("reqs lock");
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            recorded[0].url,
            "https://wakapi.dev/api/v1/users/ffflabs/stats?is_including_today=true"
        );
    }

    let (app, reqs) = app_with_config(custom_cfg.clone(), vec![ok_json(&sample_wakatime_json())]);
    let (status, _, body) = send_get(
        app,
        "/api/wakatime?username=ffflabs&api_domain=waka.internal:8443/",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("WakaTime Stats"));
    {
        let recorded = reqs.lock().expect("reqs lock");
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            recorded[0].url,
            "https://waka.internal:8443/api/v1/users/ffflabs/stats?is_including_today=true"
        );
    }

    let (app, reqs) = app_with_config(custom_cfg, vec![ok_json(&sample_wakatime_json())]);
    let (status, _, body) =
        send_get(app, "/api/wakatime?username=ffflabs&api_domain=not-listed.dev").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("api_domain is not allowed"));
    assert!(reqs.lock().expect("reqs lock").is_empty());

    // 4. Operator allowlist omitting wakatime.com also blocks omitted api_domain (which normalizes to wakatime.com).
    let custom_only_cfg = AppConfig::from_env_iter([("WAKATIME_API_DOMAINS", "wakapi.dev")]);
    let (app, reqs) = app_with_config(custom_only_cfg, vec![ok_json(&sample_wakatime_json())]);
    let (status, _, body) = send_get(app, "/api/wakatime?username=ffflabs").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("api_domain is not allowed"));
    assert!(reqs.lock().expect("reqs lock").is_empty());
}
