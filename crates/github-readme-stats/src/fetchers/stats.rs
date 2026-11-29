//! GitHub user stats fetcher (`src/fetchers/stats.js`).

use std::collections::HashSet;

use crate::config::AppConfig;
use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::{HttpClient, HttpRequest, github_graphql_request};
use crate::fetchers::retryer::{GraphqlEnvelope, first_line_90, retry_with_pats};
use crate::rank::{Rank, RankInput, calculate_rank};

const GRAPHQL_REPOS_QUERY: &str = r"
  query userInfo($login: String!, $after: String) {
    user(login: $login) {
      
  repositories(first: 100, ownerAffiliations: OWNER, orderBy: {direction: DESC, field: STARGAZERS}, after: $after) {
    totalCount
    nodes {
      name
      stargazers {
        totalCount
      }
    }
    pageInfo {
      hasNextPage
      endCursor
    }
  }

    }
  }
";

const GRAPHQL_STATS_QUERY: &str = r"
  query userInfo($login: String!, $after: String, $includeMergedPullRequests: Boolean!, $includeDiscussions: Boolean!, $includeDiscussionsAnswers: Boolean!, $startTime: DateTime = null) {
    user(login: $login) {
      name
      login
      commits: contributionsCollection (from: $startTime) {
        totalCommitContributions,
      }
      reviews: contributionsCollection {
        totalPullRequestReviewContributions
      }
      repositoriesContributedTo(first: 1, contributionTypes: [COMMIT, ISSUE, PULL_REQUEST, REPOSITORY]) {
        totalCount
      }
      pullRequests(first: 1) {
        totalCount
      }
      mergedPullRequests: pullRequests(states: MERGED) @include(if: $includeMergedPullRequests) {
        totalCount
      }
      openIssues: issues(states: OPEN) {
        totalCount
      }
      closedIssues: issues(states: CLOSED) {
        totalCount
      }
      followers {
        totalCount
      }
      repositoryDiscussions @include(if: $includeDiscussions) {
        totalCount
      }
      repositoryDiscussionComments(onlyAnswers: true) @include(if: $includeDiscussionsAnswers) {
        totalCount
      }
      
  repositories(first: 100, ownerAffiliations: OWNER, orderBy: {direction: DESC, field: STARGAZERS}, after: $after) {
    totalCount
    nodes {
      name
      stargazers {
        totalCount
      }
    }
    pageInfo {
      hasNextPage
      endCursor
    }
  }

    }
  }
";

/// Domain data returned by [`fetch_stats`] and consumed by `render_stats_card`.
#[derive(Debug, Clone, PartialEq)]
pub struct StatsData {
    /// User display name (or login if name is null/empty).
    pub name: String,
    /// Total pull requests count.
    pub total_prs: u64,
    /// Merged pull requests count (`0` unless requested).
    pub total_prs_merged: u64,
    /// Merged PR percentage (`0.0`..=`100.0`).
    pub merged_prs_percentage: f64,
    /// Total PR reviews count.
    pub total_reviews: u64,
    /// Total commits (last year, specified year, or all-time REST search).
    pub total_commits: u64,
    /// Sum of open + closed issues.
    pub total_issues: u64,
    /// Sum of stargazers across non-excluded owner repositories.
    pub total_stars: u64,
    /// Total repository discussions started (`0` unless requested).
    pub total_discussions_started: u64,
    /// Total repository discussion comments marked as answers (`0` unless requested).
    pub total_discussions_answered: u64,
    /// Count of repositories contributed to.
    pub contributed_to: u64,
    /// Computed rank tier and percentile.
    pub rank: Rank,
}

impl Default for StatsData {
    fn default() -> Self {
        Self {
            name: String::new(),
            total_prs: 0,
            total_prs_merged: 0,
            merged_prs_percentage: 0.0,
            total_reviews: 0,
            total_commits: 0,
            total_issues: 0,
            total_stars: 0,
            total_discussions_started: 0,
            total_discussions_answered: 0,
            contributed_to: 0,
            rank: Rank::default(),
        }
    }
}

/// Request flags passed to [`fetch_stats`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the exact 4 independent query flags passed to fetchStats"
)]
pub struct FetchStatsRequest<'a> {
    /// Target GitHub username.
    pub username: Option<&'a str>,
    /// Fetch all-time commits via REST `/search/commits` when `true`.
    pub include_all_commits: bool,
    /// Repositories to exclude from star summation.
    pub exclude_repo: &'a [String],
    /// Whether to request merged PR counts.
    pub include_merged_pull_requests: bool,
    /// Whether to request started discussions count.
    pub include_discussions: bool,
    /// Whether to request answered discussions count.
    pub include_discussions_answers: bool,
    /// Optional calendar year filter for commits (`startTime`).
    pub commits_year: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
struct TotalCountNode {
    #[serde(rename = "totalCount", default)]
    total_count: u64,
}

#[derive(Debug, serde::Deserialize)]
struct CommitsNode {
    #[serde(rename = "totalCommitContributions", default)]
    total_commit_contributions: u64,
}

#[derive(Debug, serde::Deserialize)]
struct ReviewsNode {
    #[serde(rename = "totalPullRequestReviewContributions", default)]
    total_pull_request_review_contributions: u64,
}

#[derive(Debug, serde::Deserialize)]
struct RepoNode {
    name: String,
    stargazers: TotalCountNode,
}

#[derive(Debug, serde::Deserialize)]
struct PageInfo {
    #[serde(rename = "hasNextPage", default)]
    has_next_page: bool,
    #[serde(rename = "endCursor")]
    end_cursor: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct RepositoriesPage {
    #[serde(rename = "totalCount", default)]
    total_count: u64,
    #[serde(default)]
    nodes: Vec<RepoNode>,
    #[serde(rename = "pageInfo")]
    page_info: PageInfo,
}

#[derive(Debug, serde::Deserialize)]
struct StatsUser {
    name: Option<String>,
    #[serde(default)]
    login: String,
    commits: Option<CommitsNode>,
    reviews: Option<ReviewsNode>,
    #[serde(rename = "repositoriesContributedTo")]
    repositories_contributed_to: Option<TotalCountNode>,
    #[serde(rename = "pullRequests")]
    pull_requests: Option<TotalCountNode>,
    #[serde(rename = "mergedPullRequests")]
    merged_pull_requests: Option<TotalCountNode>,
    #[serde(rename = "openIssues")]
    open_issues: Option<TotalCountNode>,
    #[serde(rename = "closedIssues")]
    closed_issues: Option<TotalCountNode>,
    followers: Option<TotalCountNode>,
    #[serde(rename = "repositoryDiscussions")]
    repository_discussions: Option<TotalCountNode>,
    #[serde(rename = "repositoryDiscussionComments")]
    repository_discussion_comments: Option<TotalCountNode>,
    repositories: RepositoriesPage,
}

#[derive(Debug, serde::Deserialize)]
struct StatsQueryData {
    user: Option<StatsUser>,
}

#[derive(Debug, serde::Deserialize)]
struct CommitSearchResponse {
    total_count: Option<u64>,
}

/// Validates a GitHub username matching `github-username-regex` (`/^[a-z\d](?:[a-z\d]|-(?=[a-z\d])){0,38}$/i`).
pub fn is_valid_github_username(username: &str) -> bool {
    let bytes = username.as_bytes();
    if bytes.is_empty() || bytes.len() > 39 {
        return false;
    }
    let mut prev_hyphen = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if b.is_ascii_alphanumeric() {
            prev_hyphen = false;
        } else if b == b'-' {
            if idx == 0 || idx == bytes.len() - 1 || prev_hyphen {
                return false;
            }
            prev_hyphen = true;
        } else {
            return false;
        }
    }
    true
}

enum StatsFetchOutcome {
    User {
        user: Box<StatsUser>,
    },
    GraphqlError {
        status_text: String,
        errors: Vec<crate::fetchers::retryer::GraphqlErrorItem>,
    },
}

async fn fetch_stats_pages<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    req: &FetchStatsRequest<'_>,
    username: &str,
    start_time: Option<&str>,
) -> Result<StatsFetchOutcome, CardError> {
    let mut aggregated_user: Option<StatsUser> = None;
    let mut has_next_page = true;
    let mut end_cursor: Option<String> = None;

    while has_next_page {
        let query = if end_cursor.is_some() {
            GRAPHQL_REPOS_QUERY
        } else {
            GRAPHQL_STATS_QUERY
        };

        let mut variables = serde_json::Map::new();
        variables.insert(
            "login".to_owned(),
            serde_json::Value::String(username.to_owned()),
        );
        variables.insert("first".to_owned(), serde_json::json!(100));
        variables.insert(
            "after".to_owned(),
            end_cursor.as_ref().map_or(serde_json::Value::Null, |c| {
                serde_json::Value::String(c.clone())
            }),
        );
        variables.insert(
            "includeMergedPullRequests".to_owned(),
            serde_json::Value::Bool(req.include_merged_pull_requests),
        );
        variables.insert(
            "includeDiscussions".to_owned(),
            serde_json::Value::Bool(req.include_discussions),
        );
        variables.insert(
            "includeDiscussionsAnswers".to_owned(),
            serde_json::Value::Bool(req.include_discussions_answers),
        );
        if let Some(st) = start_time {
            variables.insert(
                "startTime".to_owned(),
                serde_json::Value::String(st.to_owned()),
            );
        }
        let vars_value = serde_json::Value::Object(variables);

        let response = retry_with_pats(config, |token, _retries| {
            let auth = format!("bearer {}", token.unwrap_or("undefined"));
            let http_req = github_graphql_request(query, &vars_value, &auth);
            client.send(http_req)
        })
        .await?;

        let envelope: GraphqlEnvelope<StatsQueryData> =
            serde_json::from_str(&response.body).map_err(CardError::from_json)?;
        if let Some(errors) = envelope.errors
            && !errors.is_empty()
        {
            return Ok(StatsFetchOutcome::GraphqlError {
                status_text: response.status_text,
                errors,
            });
        }

        let page_user = envelope
            .data
            .and_then(|d| d.user)
            .ok_or_else(|| {
                CardError::custom(
                    ErrorKind::GraphqlError,
                    "Something went wrong while trying to retrieve the stats data using the GraphQL API.",
                    None,
                )
            })?;

        let page_nodes_len = page_user.repositories.nodes.len();
        let non_zero_star_len = page_user
            .repositories
            .nodes
            .iter()
            .filter(|n| n.stargazers.total_count != 0)
            .count();
        let page_has_next = page_user.repositories.page_info.has_next_page;
        let next_cursor = page_user.repositories.page_info.end_cursor.clone();

        if let Some(existing) = &mut aggregated_user {
            existing
                .repositories
                .nodes
                .extend(page_user.repositories.nodes);
        } else {
            aggregated_user = Some(page_user);
        }

        has_next_page =
            config.fetch_multi_page_stars && page_nodes_len == non_zero_star_len && page_has_next;
        end_cursor = next_cursor;
    }

    let user = aggregated_user.ok_or_else(|| {
        CardError::custom(
            ErrorKind::GraphqlError,
            "Something went wrong while trying to retrieve the stats data using the GraphQL API.",
            None,
        )
    })?;

    Ok(StatsFetchOutcome::User {
        user: Box::new(user),
    })
}

fn map_graphql_errors(
    status_text: String,
    errors: &[crate::fetchers::retryer::GraphqlErrorItem],
) -> CardError {
    tracing::error!(?errors, "GraphQL error in fetch_stats");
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
            Some(status_text),
        );
    }
    CardError::custom(
        ErrorKind::GraphqlError,
        "Something went wrong while trying to retrieve the stats data using the GraphQL API.",
        None,
    )
}

async fn fetch_total_commits<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    username: &str,
) -> Result<u64, CardError> {
    if !is_valid_github_username(username) {
        tracing::info!("Invalid username provided.");
        return Err(CardError::custom(
            ErrorKind::InvalidUsername,
            "Invalid username provided.",
            None,
        ));
    }

    let url = format!("https://api.github.com/search/commits?q=author:{username}");
    let response = retry_with_pats(config, |token, _retries| {
        let auth = format!("token {}", token.unwrap_or("undefined"));
        client.send(HttpRequest {
            method: http::Method::GET,
            url: url.clone(),
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                (
                    "Accept".to_owned(),
                    "application/vnd.github.cloak-preview".to_owned(),
                ),
                ("Authorization".to_owned(), auth),
            ],
            body: None,
        })
    })
    .await?;

    let parsed: CommitSearchResponse =
        serde_json::from_str(&response.body).map_err(CardError::from_json)?;
    match parsed.total_count {
        Some(total_count) if total_count > 0 => Ok(total_count),
        _ => Err(CardError::custom(
            ErrorKind::GithubRestApiError,
            "Could not fetch total commits.",
            None,
        )),
    }
}

fn compute_total_stars(nodes: &[RepoNode], exclude_repo: &[String], config: &AppConfig) -> u64 {
    let hidden: HashSet<&str> = exclude_repo
        .iter()
        .chain(config.exclude_repositories.iter())
        .map(String::as_str)
        .collect();

    nodes
        .iter()
        .filter(|repo| !hidden.contains(repo.name.as_str()))
        .map(|repo| repo.stargazers.total_count)
        .sum()
}

/// Fetches GitHub user statistics matching `src/fetchers/stats.js`.
///
/// # Errors
/// Returns [`CardError`] on missing username, invalid username when `include_all_commits`
/// is set, GraphQL/REST errors, or PAT exhaustion.
pub async fn fetch_stats<C: HttpClient + ?Sized>(
    client: &C,
    config: &AppConfig,
    req: &FetchStatsRequest<'_>,
) -> Result<StatsData, CardError> {
    let Some(username) = req.username.filter(|u| !u.is_empty()) else {
        return Err(CardError::missing_params(["username"], None));
    };

    let start_time = req
        .commits_year
        .filter(|&year| year != 0)
        .map(|year| format!("{year}-01-01T00:00:00Z"));

    let user = match fetch_stats_pages(client, config, req, username, start_time.as_deref()).await?
    {
        StatsFetchOutcome::User { user } => *user,
        StatsFetchOutcome::GraphqlError {
            status_text,
            errors,
        } => return Err(map_graphql_errors(status_text, &errors)),
    };

    let name = user
        .name
        .as_deref()
        .filter(|n| !n.is_empty())
        .map_or_else(|| user.login.clone(), ToOwned::to_owned);

    let total_commits = if req.include_all_commits {
        fetch_total_commits(client, config, username).await?
    } else {
        user.commits.map_or(0, |c| c.total_commit_contributions)
    };

    let total_prs = user.pull_requests.map_or(0, |p| p.total_count);
    let (total_prs_merged, merged_prs_percentage) = if req.include_merged_pull_requests {
        let merged = user.merged_pull_requests.map_or(0, |m| m.total_count);
        #[expect(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            reason = "JS number is f64; PR counts fit within exact f64 significand"
        )]
        let pct = if total_prs == 0 {
            0.0
        } else {
            (merged as f64 / total_prs as f64) * 100.0
        };
        (merged, pct)
    } else {
        (0, 0.0)
    };

    let total_reviews = user
        .reviews
        .map_or(0, |r| r.total_pull_request_review_contributions);
    let total_issues = user.open_issues.map_or(0, |o| o.total_count)
        + user.closed_issues.map_or(0, |c| c.total_count);
    let total_discussions_started = if req.include_discussions {
        user.repository_discussions.map_or(0, |d| d.total_count)
    } else {
        0
    };
    let total_discussions_answered = if req.include_discussions_answers {
        user.repository_discussion_comments
            .map_or(0, |d| d.total_count)
    } else {
        0
    };
    let contributed_to = user
        .repositories_contributed_to
        .map_or(0, |c| c.total_count);
    let total_stars = compute_total_stars(&user.repositories.nodes, req.exclude_repo, config);
    let followers = user.followers.map_or(0, |f| f.total_count);
    let rank = calculate_rank(RankInput {
        all_commits: req.include_all_commits,
        commits: total_commits,
        prs: total_prs,
        reviews: total_reviews,
        issues: total_issues,
        repos: user.repositories.total_count,
        stars: total_stars,
        followers,
    });

    Ok(StatsData {
        name,
        total_prs,
        total_prs_merged,
        merged_prs_percentage,
        total_reviews,
        total_commits,
        total_issues,
        total_stars,
        total_discussions_started,
        total_discussions_answered,
        contributed_to,
        rank,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use crate::config::RuntimeMode;
    use crate::fetchers::http::{BoxFuture, HttpResponse};

    use super::*;

    type Responder = Box<dyn FnMut(&HttpRequest) -> HttpResponse + Send>;

    struct MockHttpClient {
        requests: Mutex<Vec<HttpRequest>>,
        responders: Mutex<VecDeque<Responder>>,
    }

    impl MockHttpClient {
        fn new() -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                responders: Mutex::new(VecDeque::new()),
            }
        }

        fn push_responder(
            &self,
            responder: impl FnMut(&HttpRequest) -> HttpResponse + Send + 'static,
        ) {
            self.responders
                .lock()
                .unwrap()
                .push_back(Box::new(responder));
        }

        fn default_stats_mock() -> Self {
            let client = Self::new();
            client.push_responder(|req| {
                if req.url == "https://api.github.com/graphql" {
                    let parsed: serde_json::Value =
                        serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
                    let start_time = parsed["variables"]["startTime"].as_str();
                    if start_time.is_some_and(|s| s.starts_with("2003")) {
                        return HttpResponse {
                            status: 200,
                            status_text: "OK".to_owned(),
                            body: data_stats_with_commits(428),
                        };
                    }
                    let query = parsed["query"].as_str().unwrap_or("");
                    let body = if query.contains("totalCommitContributions") {
                        data_stats_with_commits(100)
                    } else {
                        DATA_REPO.to_owned()
                    };
                    return HttpResponse {
                        status: 200,
                        status_text: "OK".to_owned(),
                        body,
                    };
                }
                HttpResponse {
                    status: 200,
                    status_text: "OK".to_owned(),
                    body: r#"{"total_count":1000}"#.to_owned(),
                }
            });
            client
        }
    }

    impl HttpClient for MockHttpClient {
        fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
            self.requests.lock().unwrap().push(request.clone());
            let response = {
                let mut queue = self.responders.lock().unwrap();
                if queue.len() > 1 {
                    let mut responder = queue.pop_front().unwrap();
                    responder(&request)
                } else {
                    queue.front_mut().unwrap()(&request)
                }
            };
            Box::pin(async move { Ok(response) })
        }
    }

    fn test_config() -> AppConfig {
        AppConfig {
            runtime_mode: RuntimeMode::Test,
            fetch_multi_page_stars: false,
            ..AppConfig::default()
        }
    }

    fn multi_page_test_config() -> AppConfig {
        AppConfig {
            runtime_mode: RuntimeMode::Test,
            fetch_multi_page_stars: true,
            ..AppConfig::default()
        }
    }

    fn data_stats_with_commits(commits: u64) -> String {
        format!(
            r#"{{
              "data": {{
                "user": {{
                  "name": "Anurag Hazra",
                  "login": "anuraghazra",
                  "repositoriesContributedTo": {{ "totalCount": 61 }},
                  "commits": {{ "totalCommitContributions": {commits} }},
                  "reviews": {{ "totalPullRequestReviewContributions": 50 }},
                  "pullRequests": {{ "totalCount": 300 }},
                  "mergedPullRequests": {{ "totalCount": 240 }},
                  "openIssues": {{ "totalCount": 100 }},
                  "closedIssues": {{ "totalCount": 100 }},
                  "followers": {{ "totalCount": 100 }},
                  "repositoryDiscussions": {{ "totalCount": 10 }},
                  "repositoryDiscussionComments": {{ "totalCount": 40 }},
                  "repositories": {{
                    "totalCount": 5,
                    "nodes": [
                      {{ "name": "test-repo-1", "stargazers": {{ "totalCount": 100 }} }},
                      {{ "name": "test-repo-2", "stargazers": {{ "totalCount": 100 }} }},
                      {{ "name": "test-repo-3", "stargazers": {{ "totalCount": 100 }} }}
                    ],
                    "pageInfo": {{
                      "hasNextPage": true,
                      "endCursor": "cursor"
                    }}
                  }}
                }}
              }}
            }}"#
        )
    }

    const DATA_REPO: &str = r#"{
      "data": {
        "user": {
          "repositories": {
            "nodes": [
              { "name": "test-repo-4", "stargazers": { "totalCount": 50 } },
              { "name": "test-repo-5", "stargazers": { "totalCount": 50 } }
            ],
            "pageInfo": {
              "hasNextPage": false,
              "endCursor": "cursor"
            }
          }
        }
      }
    }"#;

    const DATA_REPO_ZERO_STARS: &str = r#"{
      "data": {
        "user": {
          "repositories": {
            "nodes": [
              { "name": "test-repo-1", "stargazers": { "totalCount": 100 } },
              { "name": "test-repo-2", "stargazers": { "totalCount": 100 } },
              { "name": "test-repo-3", "stargazers": { "totalCount": 100 } },
              { "name": "test-repo-4", "stargazers": { "totalCount": 0 } },
              { "name": "test-repo-5", "stargazers": { "totalCount": 0 } }
            ],
            "pageInfo": {
              "hasNextPage": true,
              "endCursor": "cursor"
            }
          }
        }
      }
    }"#;

    #[test]
    fn valid_github_usernames_match_github_username_regex() {
        assert!(is_valid_github_username("a"));
        assert!(is_valid_github_username("anuraghazra"));
        assert!(is_valid_github_username("a-b-c123"));
        assert!(is_valid_github_username(&"a".repeat(39)));

        assert!(!is_valid_github_username(""));
        assert!(!is_valid_github_username(&"a".repeat(40)));
        assert!(!is_valid_github_username("-abc"));
        assert!(!is_valid_github_username("abc-"));
        assert!(!is_valid_github_username("ab--cd"));
        assert!(!is_valid_github_username("asdf///---"));
    }

    #[tokio::test]
    async fn fetches_correct_stats() {
        let client = MockHttpClient::default_stats_mock();
        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 100,
            prs: 300,
            reviews: 50,
            issues: 200,
            repos: 5,
            stars: 300,
            followers: 100,
        });

        assert_eq!(
            stats,
            StatsData {
                contributed_to: 61,
                name: "Anurag Hazra".to_owned(),
                total_commits: 100,
                total_issues: 200,
                total_prs: 300,
                total_prs_merged: 0,
                merged_prs_percentage: 0.0,
                total_reviews: 50,
                total_stars: 300,
                total_discussions_started: 0,
                total_discussions_answered: 0,
                rank,
            }
        );
    }

    #[tokio::test]
    async fn stops_fetching_when_repos_have_zero_stars() {
        let client = MockHttpClient::new();
        client.push_responder(|_| HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: data_stats_with_commits(100),
        });
        client.push_responder(|_| HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: DATA_REPO_ZERO_STARS.to_owned(),
        });

        let stats = fetch_stats(
            &client,
            &multi_page_test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        // Page 1 has 3 repos (all > 0 stars) + hasNextPage -> fetches page 2 (300 stars + 0 + 0).
        // Page 2 has zero-star repos so loop terminates after page 2 (total 600 stars).
        assert_eq!(client.requests.lock().unwrap().len(), 2);
        assert_eq!(stats.total_stars, 600);
    }

    #[tokio::test]
    async fn errors_on_user_not_found_graphql_error() {
        let client = MockHttpClient::new();
        client.push_responder(|_| HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{"data":{"user":null},"errors":[{"type":"NOT_FOUND","path":["user"],"locations":[],"message":"Could not resolve to a User with the login of 'noname'."}]}"#.to_owned(),
        });

        let err = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                ..FetchStatsRequest::default()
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
    async fn keeps_empty_secondary_message_when_graphql_message_error_has_empty_status_text() {
        let client = MockHttpClient::new();
        client.push_responder(|_| HttpResponse {
            status: 200,
            status_text: String::new(),
            body: r#"{"errors":[{"type":"SOME_ERROR","message":"Some GraphQL error"}]}"#.to_owned(),
        });

        let err = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::GraphqlError);
        assert_eq!(err.message(), "Some GraphQL error");
        assert_eq!(err.secondary_message(), Some(""));
    }

    #[tokio::test]
    async fn fetches_total_commits_via_rest_when_include_all_commits() {
        let client = MockHttpClient::default_stats_mock();
        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                include_all_commits: true,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        let rank = calculate_rank(RankInput {
            all_commits: true,
            commits: 1000,
            prs: 300,
            reviews: 50,
            issues: 200,
            repos: 5,
            stars: 300,
            followers: 100,
        });

        assert_eq!(stats.total_commits, 1000);
        assert_eq!(stats.rank, rank);
    }

    #[tokio::test]
    async fn errors_when_include_all_commits_and_invalid_username() {
        let client = MockHttpClient::default_stats_mock();
        let err = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("asdf///---"),
                include_all_commits: true,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidUsername);
        assert_eq!(err.message(), "Invalid username provided.");
    }

    #[tokio::test]
    async fn errors_when_include_all_commits_and_rest_api_fails() {
        let client = MockHttpClient::new();
        client.push_responder(|req| {
            if req.url == "https://api.github.com/graphql" {
                HttpResponse {
                    status: 200,
                    status_text: "OK".to_owned(),
                    body: data_stats_with_commits(100),
                }
            } else {
                HttpResponse {
                    status: 200,
                    status_text: "OK".to_owned(),
                    body: r#"{"error":"Some test error message"}"#.to_owned(),
                }
            }
        });

        let err = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                include_all_commits: true,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::GithubRestApiError);
        assert_eq!(err.message(), "Could not fetch total commits.");
    }

    #[tokio::test]
    async fn excludes_stars_of_excluded_repos() {
        let client = MockHttpClient::default_stats_mock();
        let excluded = vec!["test-repo-1".to_owned()];
        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                include_all_commits: true,
                exclude_repo: &excluded,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(stats.total_stars, 200);
        assert_eq!(stats.total_commits, 1000);
    }

    #[tokio::test]
    async fn fetches_two_pages_of_stars_when_multi_page_enabled() {
        let client = MockHttpClient::default_stats_mock();
        let stats = fetch_stats(
            &client,
            &multi_page_test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(stats.total_stars, 400);
    }

    #[tokio::test]
    async fn fetches_additional_stats_when_requested() {
        let client = MockHttpClient::default_stats_mock();
        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                include_merged_pull_requests: true,
                include_discussions: true,
                include_discussions_answers: true,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(stats.total_prs_merged, 240);
        assert!((stats.merged_prs_percentage - 80.0).abs() <= f64::EPSILON);
        assert_eq!(stats.total_discussions_started, 10);
        assert_eq!(stats.total_discussions_answered, 40);
    }

    #[tokio::test]
    async fn gets_commits_of_provided_year() {
        let client = MockHttpClient::default_stats_mock();
        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                commits_year: Some(2003),
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(stats.total_commits, 428);
    }

    #[tokio::test]
    async fn handles_zero_pull_requests_without_nan_percentage() {
        let client = MockHttpClient::new();
        client.push_responder(|_| HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: r#"{
              "data": {
                "user": {
                  "name": "Anurag Hazra",
                  "login": "anuraghazra",
                  "repositoriesContributedTo": { "totalCount": 61 },
                  "commits": { "totalCommitContributions": 100 },
                  "reviews": { "totalPullRequestReviewContributions": 50 },
                  "pullRequests": { "totalCount": 0 },
                  "mergedPullRequests": { "totalCount": 0 },
                  "openIssues": { "totalCount": 100 },
                  "closedIssues": { "totalCount": 100 },
                  "followers": { "totalCount": 100 },
                  "repositories": {
                    "totalCount": 5,
                    "nodes": [
                      { "name": "test-repo-1", "stargazers": { "totalCount": 100 } },
                      { "name": "test-repo-2", "stargazers": { "totalCount": 100 } },
                      { "name": "test-repo-3", "stargazers": { "totalCount": 100 } }
                    ],
                    "pageInfo": { "hasNextPage": false, "endCursor": "cursor" }
                  }
                }
              }
            }"#
            .to_owned(),
        });

        let stats = fetch_stats(
            &client,
            &test_config(),
            &FetchStatsRequest {
                username: Some("anuraghazra"),
                include_merged_pull_requests: true,
                ..FetchStatsRequest::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(stats.total_prs, 0);
        assert_eq!(stats.total_prs_merged, 0);
        assert!((stats.merged_prs_percentage - 0.0).abs() <= f64::EPSILON);
    }
}
