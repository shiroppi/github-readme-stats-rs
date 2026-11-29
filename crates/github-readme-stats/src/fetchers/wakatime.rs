//! `WakaTime` coding stats fetcher (`src/fetchers/wakatime.js`).

use crate::error::{CardError, ErrorKind};
use crate::fetchers::http::{HttpClient, HttpRequest};

/// Single language entry from `WakaTime` `/stats` response (`WakaTimeLang`).
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize)]
pub struct WakatimeLanguage {
    /// Language name.
    pub name: String,
    /// Human-readable time text (e.g. `"19 mins"`).
    #[serde(default)]
    pub text: String,
    /// Percentage share (`0.0..=100.0`).
    #[serde(default)]
    pub percent: f64,
    /// Whole hours component.
    #[serde(default)]
    pub hours: u64,
    /// Whole minutes component.
    #[serde(default)]
    pub minutes: u64,
    /// Digital format string (e.g. `"0:19"`).
    #[serde(default)]
    pub digital: String,
    /// Total seconds as float.
    #[serde(default)]
    pub total_seconds: f64,
}

/// Domain payload returned by [`fetch_wakatime_stats`] (`WakaTimeData`).
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize)]
pub struct WakatimeData {
    /// Per-language coding breakdown.
    #[serde(default)]
    pub languages: Vec<WakatimeLanguage>,
    /// Range string (e.g. `"last_7_days"`, `"last_year"`, `"all_time"`).
    #[serde(default)]
    pub range: String,
    /// Whether `WakaTime` profile coding activity is public.
    #[serde(default)]
    pub is_coding_activity_visible: bool,
    /// Whether `WakaTime` detailed usage is visible.
    #[serde(default)]
    pub is_other_usage_visible: bool,
    /// Username from `WakaTime` payload.
    #[serde(default)]
    pub username: String,
}

#[derive(Debug, serde::Deserialize)]
struct WakatimeEnvelope {
    data: WakatimeData,
}

/// Fetches `WakaTime` stats for `username` matching `src/fetchers/wakatime.js`.
///
/// # Errors
/// Returns [`CardError`] when `username` is missing or `WakaTime` responds outside `200..=299`.
pub async fn fetch_wakatime_stats<C: HttpClient + ?Sized>(
    client: &C,
    username: Option<&str>,
    api_domain: Option<&str>,
) -> Result<WakatimeData, CardError> {
    let Some(username) = username.filter(|u| !u.is_empty()) else {
        return Err(CardError::missing_params(["username"], None));
    };

    let domain = api_domain
        .filter(|d| !d.is_empty())
        .map_or("wakatime.com", |d| d.strip_suffix('/').unwrap_or(d));
    let url = format!("https://{domain}/api/v1/users/{username}/stats?is_including_today=true");

    let response = client
        .send(HttpRequest {
            method: http::Method::GET,
            url,
            headers: Vec::new(),
            body: None,
        })
        .await?;

    if !(200..=299).contains(&response.status) {
        return Err(CardError::custom(
            ErrorKind::WakatimeUserNotFound,
            format!("Could not resolve to a User with the login of '{username}'"),
            None,
        ));
    }

    let envelope: WakatimeEnvelope =
        serde_json::from_str(&response.body).map_err(CardError::from_json)?;
    Ok(envelope.data)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::fetchers::http::{BoxFuture, HttpResponse};

    use super::*;

    struct MockHttpClient {
        requests: Mutex<Vec<HttpRequest>>,
        response: Result<HttpResponse, String>,
    }

    impl MockHttpClient {
        fn returning(status: u16, body: &str) -> Self {
            Self {
                requests: Mutex::new(Vec::new()),
                response: Ok(HttpResponse {
                    status,
                    status_text: String::new(),
                    body: body.to_owned(),
                }),
            }
        }
    }

    impl HttpClient for MockHttpClient {
        fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
            self.requests.lock().unwrap().push(request);
            let res = match &self.response {
                Ok(r) => Ok(r.clone()),
                Err(msg) => Err(CardError::custom(
                    ErrorKind::HttpTransport,
                    msg.clone(),
                    None,
                )),
            };
            Box::pin(async move { res })
        }
    }

    const WAKATIME_PAYLOAD: &str = r#"{
      "data": {
        "categories": [
          {
            "digital": "22:40",
            "hours": 22,
            "minutes": 40,
            "name": "Coding",
            "percent": 100,
            "text": "22 hrs 40 mins",
            "total_seconds": 81643.570077
          }
        ],
        "daily_average": 16095,
        "id": "random hash",
        "is_already_updating": false,
        "is_coding_activity_visible": true,
        "is_including_today": false,
        "is_other_usage_visible": true,
        "is_stuck": false,
        "is_up_to_date": true,
        "languages": [
          {
            "digital": "0:19",
            "hours": 0,
            "minutes": 19,
            "name": "Other",
            "percent": 1.43,
            "text": "19 mins",
            "total_seconds": 1170.434361
          },
          {
            "digital": "0:01",
            "hours": 0,
            "minutes": 1,
            "name": "TypeScript",
            "percent": 0.1,
            "text": "1 min",
            "total_seconds": 83.293809
          },
          {
            "digital": "0:00",
            "hours": 0,
            "minutes": 0,
            "name": "YAML",
            "percent": 0.07,
            "text": "0 secs",
            "total_seconds": 54.975151
          }
        ],
        "range": "last_7_days",
        "status": "ok",
        "username": "anuraghazra"
      }
    }"#;

    #[tokio::test]
    async fn fetches_correct_wakatime_data() {
        let client = MockHttpClient::returning(200, WAKATIME_PAYLOAD);
        let data = fetch_wakatime_stats(&client, Some("anuraghazra"), None)
            .await
            .unwrap();

        let requests = client.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, http::Method::GET);
        assert_eq!(
            requests[0].url,
            "https://wakatime.com/api/v1/users/anuraghazra/stats?is_including_today=true"
        );

        assert_eq!(data.username, "anuraghazra");
        assert_eq!(data.range, "last_7_days");
        assert!(data.is_coding_activity_visible);
        assert!(data.is_other_usage_visible);
        assert_eq!(data.languages.len(), 3);
        assert_eq!(data.languages[0].name, "Other");
        assert_eq!(data.languages[0].minutes, 19);
        assert!((data.languages[0].percent - 1.43).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn strips_single_trailing_slash_from_custom_api_domain() {
        let client = MockHttpClient::returning(200, WAKATIME_PAYLOAD);
        let _ = fetch_wakatime_stats(&client, Some("anuraghazra"), Some("wakapi.dev/"))
            .await
            .unwrap();

        let requests = client.requests.lock().unwrap();
        assert_eq!(
            requests[0].url,
            "https://wakapi.dev/api/v1/users/anuraghazra/stats?is_including_today=true"
        );
    }

    #[tokio::test]
    async fn empty_api_domain_falls_back_to_wakatime_com() {
        let client = MockHttpClient::returning(200, WAKATIME_PAYLOAD);
        let _ = fetch_wakatime_stats(&client, Some("anuraghazra"), Some(""))
            .await
            .unwrap();

        let requests = client.requests.lock().unwrap();
        assert_eq!(
            requests[0].url,
            "https://wakatime.com/api/v1/users/anuraghazra/stats?is_including_today=true"
        );
    }

    #[tokio::test]
    async fn throws_missing_param_error_if_username_missing() {
        let client = MockHttpClient::returning(404, WAKATIME_PAYLOAD);

        for missing in [None, Some("")] {
            let err = fetch_wakatime_stats(&client, missing, None)
                .await
                .unwrap_err();
            assert_eq!(err.kind(), ErrorKind::MissingParam);
            assert_eq!(
                err.message(),
                "Missing params \"username\" make sure you pass the parameters in URL"
            );
        }
    }

    #[tokio::test]
    async fn throws_wakatime_user_not_found_on_non_2xx() {
        let client = MockHttpClient::returning(404, WAKATIME_PAYLOAD);
        let err = fetch_wakatime_stats(&client, Some("noone"), None)
            .await
            .unwrap_err();

        assert_eq!(err.kind(), ErrorKind::WakatimeUserNotFound);
        assert_eq!(
            err.message(),
            "Could not resolve to a User with the login of 'noone'"
        );
        assert_eq!(
            err.secondary_message(),
            Some("Make sure you have a public WakaTime profile")
        );
    }
}
