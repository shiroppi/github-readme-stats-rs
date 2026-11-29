//! Differential parity tests comparing Rust output against the recorded Node.js corpus
//! (`tests/fixtures/diff-corpus/*.json`) and, when the Node.js source tree is still on
//! disk, live side-by-side execution.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use axum::body::to_bytes;
use axum::http::Request;
use serde::Deserialize;
use tower::ServiceExt as _;

use github_readme_stats::{
    AnimationPolicy, ApiToken, AppConfig, AppState, Background, BoxFuture, CacheTtlPolicy,
    CardError, ColorOverrides, CommonCardOptions, ErrorKind, ErrorRenderOptions, GistCardOptions,
    GistData, HttpClient, HttpRequest, HttpResponse, LanguageStat, NamedPat, NumberFormat, Rank,
    RankIconStyle, RankInput, RepoCardOptions, RepoPrimaryLanguage, RepositoryData, RuntimeMode,
    StatsCardOptions, StatsData, TopLangLayout, TopLangStatsFormat, TopLanguagesCardOptions,
    TopLanguagesMap, WakatimeCardOptions, WakatimeData, WakatimeDisplayFormat, WakatimeLanguage,
    WakatimeLayout, build_router, calculate_rank, chunk_array, clamp_value, date_diff_minutes,
    encode_html, format_bytes, is_valid_gradient, is_valid_hex_color, k_formatter, lowercase_trim,
    measure_text, parse_array, parse_boolean, parse_emojis, parse_js_int, render_error,
    render_gist_card, render_repo_card, render_stats_card, render_top_languages,
    render_wakatime_card, resolve_cache_seconds, resolve_card_colors, wrap_text_multiline,
};

const CORPUS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/diff-corpus");

fn load_fixture<T: serde::de::DeserializeOwned>(name: &str) -> T {
    let path = Path::new(CORPUS_DIR).join(name);
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(err) => panic!("failed to read fixture {}: {err}", path.display()),
    };
    match serde_json::from_str(&raw) {
        Ok(parsed) => parsed,
        Err(err) => panic!("failed to parse fixture {}: {err}", path.display()),
    }
}

/// Compares two SVG strings verbatim, falling back ONLY to the explicit
/// `PARITY-CONTRACT.md` §2.4 allowance (<= 1e-12 IEEE-754 transcendental float ULP
/// difference on unrounded floats) if exact equality fails.
/// Returns `(equal, used_float_ulp, mismatch_detail)`.
fn compare_svg_with_contract(
    label: &str,
    rust_svg: &str,
    node_svg: &str,
) -> (bool, bool, Option<String>) {
    if rust_svg == node_svg {
        return (true, false, None);
    }

    let rust_tokens = split_numeric_tokens(rust_svg);
    let node_tokens = split_numeric_tokens(node_svg);
    if rust_tokens.len() != node_tokens.len() {
        return (
            false,
            false,
            Some(format!(
                "SVG mismatch on {label} (token length {} vs {}):\n--- RUST ---\n{rust_svg}\n--- NODE ---\n{node_svg}",
                rust_tokens.len(),
                node_tokens.len()
            )),
        );
    }

    let mut used_float_ulp = false;
    for (rt, nt) in rust_tokens.iter().zip(node_tokens.iter()) {
        if rt == nt {
            continue;
        }
        if let (Ok(rf), Ok(nf)) = (rt.parse::<f64>(), nt.parse::<f64>()) {
            let is_high_prec = rt.contains('.')
                && nt.contains('.')
                && rt.split('.').nth(1).is_some_and(|d| d.len() >= 10)
                && nt.split('.').nth(1).is_some_and(|d| d.len() >= 10);
            if is_high_prec && (rf - nf).abs() <= 1e-12 {
                used_float_ulp = true;
                continue;
            }
        }
        return (
            false,
            false,
            Some(format!(
                "SVG mismatch on {label} at token rust={rt:?} vs node={nt:?}:\n--- RUST ---\n{rust_svg}\n--- NODE ---\n{node_svg}"
            )),
        );
    }
    (true, used_float_ulp, None)
}

fn split_numeric_tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    while i < bytes.len() {
        let is_num_start = bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit());
        if is_num_start {
            let prev_ok = i == 0 || (!bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'#');
            if prev_ok {
                if text_start < i {
                    out.push(&s[text_start..i]);
                }
                let num_start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                out.push(&s[num_start..i]);
                text_start = i;
                continue;
            }
        }
        i += 1;
    }
    if text_start < s.len() {
        out.push(&s[text_start..]);
    }
    out
}

#[derive(Debug, Deserialize)]
struct RankCase {
    input: RankInputJson,
    output: RankOutputJson,
}

#[derive(Debug, Deserialize)]
struct RankInputJson {
    all_commits: bool,
    commits: u64,
    prs: u64,
    issues: u64,
    reviews: u64,
    repos: u64,
    stars: u64,
    followers: u64,
}

#[derive(Debug, Deserialize)]
struct RankOutputJson {
    level: String,
    percentile: f64,
}

#[derive(Debug, Deserialize)]
struct UtilsCorpus {
    #[serde(rename = "kFormatter")]
    k_formatter: Vec<KFormatterCase>,
    #[serde(rename = "formatBytes")]
    format_bytes: Vec<FormatBytesCase>,
    #[serde(rename = "encodeHTML")]
    encode_html: Vec<StringToStringCase>,
    #[serde(rename = "wrapTextMultiline")]
    wrap_text_multiline: Vec<WrapTextCase>,
    #[serde(rename = "measureText")]
    measure_text: Vec<MeasureTextCase>,
    #[serde(rename = "parseEmojis")]
    parse_emojis: Vec<StringToStringCase>,
    #[serde(rename = "parseBoolean")]
    parse_boolean: Vec<ParseBooleanCase>,
    #[serde(rename = "parseArray")]
    parse_array: Vec<ParseArrayCase>,
    #[serde(rename = "lowercaseTrim")]
    lowercase_trim: Vec<StringToStringCase>,
    #[serde(rename = "clampValue")]
    clamp_value: Vec<ClampValueCase>,
    #[serde(rename = "chunkArray")]
    chunk_array: Vec<ChunkArrayCase>,
    #[serde(rename = "dateDiff")]
    date_diff: Vec<DateDiffCase>,
    #[serde(rename = "hexAndGradient")]
    hex_and_gradient: HexAndGradientCases,
    #[serde(rename = "cardColors")]
    card_colors: Vec<CardColorsCase>,
    #[serde(rename = "resolveCacheSeconds")]
    resolve_cache_seconds: Vec<ResolveCacheCase>,
}

#[derive(Debug, Deserialize)]
struct KFormatterCase {
    num: f64,
    precision: Option<usize>,
    output: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct FormatBytesCase {
    bytes: f64,
    output: String,
}

#[derive(Debug, Deserialize)]
struct StringToStringCase {
    input: String,
    output: String,
}

#[derive(Debug, Deserialize)]
struct WrapTextCase {
    text: String,
    width: usize,
    #[serde(rename = "maxLines")]
    max_lines: usize,
    output: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MeasureTextCase {
    text: String,
    #[serde(rename = "fontSize")]
    font_size: f64,
    output: f64,
}

#[derive(Debug, Deserialize)]
struct ParseBooleanCase {
    input: Option<String>,
    output: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct ParseArrayCase {
    input: Option<String>,
    output: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ClampValueCase {
    number: serde_json::Value,
    min: f64,
    max: f64,
    output: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ChunkArrayCase {
    arr: Vec<i64>,
    #[serde(rename = "perChunk")]
    per_chunk: f64,
    output: Vec<Vec<i64>>,
}

#[derive(Debug, Deserialize)]
struct DateDiffCase {
    d1: String,
    d2: String,
    output: i64,
}

#[derive(Debug, Deserialize)]
struct HexAndGradientCases {
    hex: Vec<HexCase>,
    gradient: Vec<GradientCase>,
}

#[derive(Debug, Deserialize)]
struct HexCase {
    input: String,
    output: bool,
}

#[derive(Debug, Deserialize)]
struct GradientCase {
    input: Vec<String>,
    output: bool,
}

#[derive(Debug, Deserialize)]
struct CardColorsCase {
    input: serde_json::Value,
    output: Option<CardColorsOutput>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CardColorsOutput {
    #[serde(rename = "titleColor")]
    title: String,
    #[serde(rename = "iconColor")]
    icon: String,
    #[serde(rename = "textColor")]
    text: String,
    #[serde(rename = "bgColor")]
    bg: serde_json::Value,
    #[serde(rename = "borderColor")]
    border: String,
    #[serde(rename = "ringColor")]
    ring: String,
}

#[derive(Debug, Deserialize)]
struct ResolveCacheCase {
    requested: Option<i64>,
    def: i64,
    min: i64,
    max: i64,
    #[serde(rename = "envCacheSeconds")]
    env_cache_seconds: Option<String>,
    output: i64,
}

#[derive(Debug, Deserialize)]
struct ThemeCase {
    theme: String,
    svg: String,
}

#[derive(Debug, Deserialize)]
struct LocaleCase {
    kind: String,
    locale: String,
    name: String,
    svg: String,
}

#[derive(Debug, Deserialize)]
struct HttpCase {
    name: String,
    route: String,
    query: String,
    env: HttpCaseEnv,
    mock_responses: Vec<HttpCaseMockResponse>,
    expected_status: u16,
    expected_headers: BTreeMap<String, String>,
    expected_body: String,
}

#[derive(Debug, Deserialize)]
struct HttpCaseEnv {
    #[serde(rename = "PAT_1")]
    pat_1: Option<String>,
    #[serde(rename = "PAT_2")]
    pat_2: Option<String>,
    #[serde(rename = "NODE_ENV")]
    node_env: String,
    #[serde(rename = "CACHE_SECONDS")]
    cache_seconds: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HttpCaseMockResponse {
    status: u16,
    body: String,
}

fn json_to_common_options(
    opts: &serde_json::Value,
    node_env: &str,
    default_theme: Option<&str>,
) -> CommonCardOptions {
    let theme = opts
        .get("theme")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .or_else(|| default_theme.map(ToOwned::to_owned));
    CommonCardOptions {
        colors: ColorOverrides {
            title_color: opts
                .get("title_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            text_color: opts
                .get("text_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            icon_color: opts
                .get("icon_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            bg_color: opts
                .get("bg_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            border_color: opts
                .get("border_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            ring_color: opts
                .get("ring_color")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned),
            theme,
        },
        border_radius: opts.get("border_radius").map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }),
        locale: opts
            .get("locale")
            .and_then(|v| v.as_str())
            .map(str::to_ascii_lowercase),
        hide_border: opts
            .get("hide_border")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        animation_policy: if node_env == "test" {
            AnimationPolicy::OmitKeyframesForTest
        } else {
            AnimationPolicy::IncludeKeyframes
        },
    }
}

fn json_to_str_vec(val: Option<&serde_json::Value>) -> Vec<String> {
    val.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_stats_data(v: &serde_json::Value) -> StatsData {
    StatsData {
        name: v["name"].as_str().unwrap_or_default().to_owned(),
        total_prs: v["totalPRs"].as_u64().unwrap_or(0),
        total_prs_merged: v["totalPRsMerged"].as_u64().unwrap_or(0),
        merged_prs_percentage: v["mergedPRsPercentage"].as_f64().unwrap_or(0.0),
        total_reviews: v["totalReviews"].as_u64().unwrap_or(0),
        total_commits: v["totalCommits"].as_u64().unwrap_or(0),
        total_issues: v["totalIssues"].as_u64().unwrap_or(0),
        total_stars: v["totalStars"].as_u64().unwrap_or(0),
        total_discussions_started: v["totalDiscussionsStarted"].as_u64().unwrap_or(0),
        total_discussions_answered: v["totalDiscussionsAnswered"].as_u64().unwrap_or(0),
        contributed_to: v["contributedTo"].as_u64().unwrap_or(0),
        rank: Rank {
            level: match v["rank"]["level"].as_str().unwrap_or("C") {
                "S" => "S",
                "A+" => "A+",
                "A" => "A",
                "A-" => "A-",
                "B+" => "B+",
                "B" => "B",
                "B-" => "B-",
                "C+" => "C+",
                _ => "C",
            },
            percentile: v["rank"]["percentile"].as_f64().unwrap_or(100.0),
        },
    }
}

fn parse_top_langs(v: &serde_json::Value) -> TopLanguagesMap {
    let mut map = TopLanguagesMap::new();
    if let Some(obj) = v.as_object() {
        for (k, entry) in obj {
            map.insert(
                k.clone(),
                LanguageStat {
                    name: entry["name"].as_str().unwrap_or_default().to_owned(),
                    color: entry["color"].as_str().map(ToOwned::to_owned),
                    size: entry["size"].as_f64().unwrap_or(0.0),
                    count: entry["count"].as_u64().unwrap_or(0),
                },
            );
        }
    }
    map
}

struct MockHttpClient {
    responses: Mutex<VecDeque<HttpResponse>>,
}

impl MockHttpClient {
    fn new(responses: Vec<HttpCaseMockResponse>) -> Self {
        let q = responses
            .into_iter()
            .map(|r| HttpResponse {
                status: r.status,
                status_text: if r.status == 200 {
                    "OK".to_owned()
                } else {
                    "Error".to_owned()
                },
                body: r.body,
            })
            .collect();
        Self {
            responses: Mutex::new(q),
        }
    }
}

impl HttpClient for MockHttpClient {
    fn send(&self, _request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, CardError>> {
        let resp = match self.responses.lock() {
            Ok(mut q) => {
                if q.len() > 1 {
                    q.pop_front()
                } else {
                    q.front().cloned()
                }
            }
            Err(_) => None,
        }
        .unwrap_or_else(|| HttpResponse {
            status: 200,
            status_text: "OK".to_owned(),
            body: "{}".to_owned(),
        });
        Box::pin(async move { Ok(resp) })
    }
}

#[derive(Default)]
struct DiffReport {
    compared: usize,
    float_ulp_normalizations: usize,
    mismatches: Vec<String>,
}

impl DiffReport {
    fn record_svg(&mut self, label: &str, rust_svg: &str, node_svg: &str) {
        let (ok, used_ulp, detail) = compare_svg_with_contract(label, rust_svg, node_svg);
        if used_ulp {
            self.float_ulp_normalizations += 1;
        }
        if !ok && let Some(msg) = detail {
            self.mismatches.push(msg);
        }
    }
}

fn check_rank_corpus(report: &mut DiffReport) {
    let rank_cases: Vec<RankCase> = load_fixture("rank.json");
    for (idx, tc) in rank_cases.iter().enumerate() {
        report.compared += 1;
        let got = calculate_rank(RankInput {
            all_commits: tc.input.all_commits,
            commits: tc.input.commits,
            prs: tc.input.prs,
            issues: tc.input.issues,
            reviews: tc.input.reviews,
            repos: tc.input.repos,
            stars: tc.input.stars,
            followers: tc.input.followers,
        });
        if got.level != tc.output.level || (got.percentile - tc.output.percentile).abs() > 1e-12 {
            report.mismatches.push(format!(
                "rank[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
}

fn check_utils_formatting(utils: &UtilsCorpus, report: &mut DiffReport) {
    for (idx, tc) in utils.k_formatter.iter().enumerate() {
        report.compared += 1;
        let got = k_formatter(tc.num, tc.precision);
        let expected = match &tc.output {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            other => other.to_string(),
        };
        if got != expected {
            report.mismatches.push(format!(
                "kFormatter[{idx}] mismatch: num={} prec={:?} rust={got:?} node={expected:?}",
                tc.num, tc.precision
            ));
        }
    }
    for (idx, tc) in utils.format_bytes.iter().enumerate() {
        report.compared += 1;
        match format_bytes(tc.bytes) {
            Ok(got) if got == tc.output => {}
            other => report.mismatches.push(format!(
                "formatBytes[{idx}] mismatch: rust={other:?} node={:?}",
                tc.output
            )),
        }
    }
    for (idx, tc) in utils.encode_html.iter().enumerate() {
        report.compared += 1;
        let got = encode_html(&tc.input);
        if got != tc.output {
            report.mismatches.push(format!(
                "encodeHTML[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.wrap_text_multiline.iter().enumerate() {
        report.compared += 1;
        let got = wrap_text_multiline(&tc.text, tc.width, tc.max_lines);
        if got != tc.output {
            report.mismatches.push(format!(
                "wrapTextMultiline[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.measure_text.iter().enumerate() {
        report.compared += 1;
        let got = measure_text(&tc.text, tc.font_size);
        if (got - tc.output).abs() > 1e-12 {
            report.mismatches.push(format!(
                "measureText[{idx}] mismatch: rust={got} node={}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.parse_emojis.iter().enumerate() {
        report.compared += 1;
        match parse_emojis(&tc.input) {
            Ok(got) if got == tc.output => {}
            other => report.mismatches.push(format!(
                "parseEmojis[{idx}] mismatch: rust={other:?} node={:?}",
                tc.output
            )),
        }
    }
}

fn check_utils_parsing_and_ops(utils: &UtilsCorpus, report: &mut DiffReport) {
    for (idx, tc) in utils.parse_boolean.iter().enumerate() {
        report.compared += 1;
        let got = match tc.input.as_deref() {
            Some("__UNDEFINED__") | None => None,
            Some(s) => parse_boolean(s),
        };
        if got != tc.output {
            report.mismatches.push(format!(
                "parseBoolean[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.parse_array.iter().enumerate() {
        report.compared += 1;
        let got = match tc.input.as_deref() {
            Some("__UNDEFINED__") | None => parse_array(None),
            Some(s) => parse_array(Some(s)),
        };
        if got != tc.output {
            report.mismatches.push(format!(
                "parseArray[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.lowercase_trim.iter().enumerate() {
        report.compared += 1;
        let got = lowercase_trim(&tc.input);
        if got != tc.output {
            report.mismatches.push(format!(
                "lowercaseTrim[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.clamp_value.iter().enumerate() {
        report.compared += 1;
        let parsed = match &tc.number {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        };
        match tc.output {
            None => {
                if parsed.is_some() {
                    report
                        .mismatches
                        .push(format!("clampValue[{idx}] expected NaN/None"));
                }
            }
            Some(expected) => {
                let got = clamp_value(parsed, tc.min, tc.max);
                if (got - expected).abs() > 1e-12 {
                    report.mismatches.push(format!(
                        "clampValue[{idx}] mismatch: rust={got} node={expected}"
                    ));
                }
            }
        }
    }
    for (idx, tc) in utils.chunk_array.iter().enumerate() {
        report.compared += 1;
        let got = chunk_array(&tc.arr, tc.per_chunk);
        if got != tc.output {
            report.mismatches.push(format!(
                "chunkArray[{idx}] mismatch: rust={got:?} node={:?}",
                tc.output
            ));
        }
    }
    for (idx, tc) in utils.date_diff.iter().enumerate() {
        report.compared += 1;
        let Ok(d1) = chrono::DateTime::parse_from_rfc3339(&tc.d1) else {
            report
                .mismatches
                .push(format!("dateDiff[{idx}] invalid d1"));
            continue;
        };
        let Ok(d2) = chrono::DateTime::parse_from_rfc3339(&tc.d2) else {
            report
                .mismatches
                .push(format!("dateDiff[{idx}] invalid d2"));
            continue;
        };
        let got = date_diff_minutes(
            d1.with_timezone(&chrono::Utc),
            d2.with_timezone(&chrono::Utc),
        );
        if got != tc.output {
            report.mismatches.push(format!(
                "dateDiff[{idx}] mismatch: rust={got} node={}",
                tc.output
            ));
        }
    }
}

fn check_card_color_case(idx: usize, tc: &CardColorsCase, report: &mut DiffReport) {
    let overrides = ColorOverrides {
        title_color: tc
            .input
            .get("title_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        text_color: tc
            .input
            .get("text_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        icon_color: tc
            .input
            .get("icon_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        bg_color: tc
            .input
            .get("bg_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        border_color: tc
            .input
            .get("border_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        ring_color: tc
            .input
            .get("ring_color")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        theme: tc
            .input
            .get("theme")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
    };
    let res = resolve_card_colors(&overrides);
    match (&res, &tc.output, &tc.error) {
        (Ok(colors), Some(expected), None) => {
            let bg_match = match (&colors.bg_color, &expected.bg) {
                (Background::Solid(s), serde_json::Value::String(es)) => s == es,
                (Background::Gradient { angle, stops }, serde_json::Value::Array(arr)) => {
                    let mut expected_vec = vec![angle.clone()];
                    expected_vec.extend(stops.iter().cloned());
                    let node_vec: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                        .collect();
                    expected_vec == node_vec
                }
                _ => false,
            };
            if colors.title_color != expected.title
                || colors.icon_color != expected.icon
                || colors.text_color != expected.text
                || colors.border_color != expected.border
                || colors.ring_color != expected.ring
                || !bg_match
            {
                report
                    .mismatches
                    .push(format!("cardColors[{idx}] mismatch: rust={colors:?}"));
            }
        }
        (Err(err), None, Some(expected_err)) => {
            if expected_err.contains("border_color") {
                if err.kind() != ErrorKind::InvalidColorOrTheme {
                    report
                        .mismatches
                        .push(format!("cardColors[{idx}] unexpected error kind: {err:?}"));
                }
            } else if err.message() != expected_err {
                report.mismatches.push(format!(
                    "cardColors[{idx}] error msg mismatch: rust={:?} node={expected_err:?}",
                    err.message()
                ));
            }
        }
        _ => report.mismatches.push(format!(
            "cardColors[{idx}] result/error mismatch: rust={res:?} node_err={:?}",
            tc.error
        )),
    }
}

fn check_utils_colors_and_cache(utils: &UtilsCorpus, report: &mut DiffReport) {
    for (idx, tc) in utils.hex_and_gradient.hex.iter().enumerate() {
        report.compared += 1;
        if is_valid_hex_color(&tc.input) != tc.output {
            report
                .mismatches
                .push(format!("isValidHexColor[{idx}] mismatch"));
        }
    }
    for (idx, tc) in utils.hex_and_gradient.gradient.iter().enumerate() {
        report.compared += 1;
        let refs: Vec<&str> = tc.input.iter().map(String::as_str).collect();
        // Intentional security divergence from legacy Node.js: gradient angle (`colors[0]`)
        // must parse as a finite f64 to prevent SVG attribute/script injection.
        let expected = if refs
            .first()
            .is_some_and(|angle| !angle.parse::<f64>().is_ok_and(f64::is_finite))
        {
            false
        } else {
            tc.output
        };
        if is_valid_gradient(&refs) != expected {
            report
                .mismatches
                .push(format!("isValidGradient[{idx}] mismatch"));
        }
    }
    for (idx, tc) in utils.card_colors.iter().enumerate() {
        report.compared += 1;
        check_card_color_case(idx, tc, report);
    }
    for (idx, tc) in utils.resolve_cache_seconds.iter().enumerate() {
        report.compared += 1;
        let env_override = tc.env_cache_seconds.as_deref().and_then(parse_js_int);
        let got = resolve_cache_seconds(
            tc.requested,
            CacheTtlPolicy {
                default: tc.def,
                min: tc.min,
                max: tc.max,
            },
            env_override,
        );
        if got != tc.output {
            report.mismatches.push(format!(
                "resolveCacheSeconds[{idx}] mismatch: rust={got} node={}",
                tc.output
            ));
        }
    }
}

fn render_stats_case(tc: &serde_json::Value, node_env: &str) -> Result<String, CardError> {
    let stats = parse_stats_data(&tc["stats"]);
    let opts = &tc["options"];
    let options = StatsCardOptions {
        common: json_to_common_options(opts, node_env, None),
        hide: json_to_str_vec(opts.get("hide")),
        show: json_to_str_vec(opts.get("show")),
        show_icons: opts
            .get("show_icons")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        hide_title: opts
            .get("hide_title")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        card_width: opts.get("card_width").and_then(serde_json::Value::as_f64),
        hide_rank: opts
            .get("hide_rank")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        include_all_commits: opts
            .get("include_all_commits")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        commits_year: opts.get("commits_year").and_then(serde_json::Value::as_i64),
        line_height: Some(
            opts.get("line_height")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(25),
        ),
        text_bold: opts
            .get("text_bold")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
        custom_title: opts
            .get("custom_title")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        disable_animations: opts
            .get("disable_animations")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        number_format: NumberFormat::from_query(opts.get("number_format").and_then(|v| v.as_str())),
        number_precision: opts
            .get("number_precision")
            .and_then(serde_json::Value::as_i64),
        rank_icon: RankIconStyle::from_query(opts.get("rank_icon").and_then(|v| v.as_str())),
    };
    render_stats_card(&stats, &options)
}

fn render_repo_case(tc: &serde_json::Value, node_env: &str) -> Result<String, CardError> {
    let r = &tc["repo"];
    let opts = &tc["options"];
    let repo = RepositoryData {
        name: r["name"].as_str().unwrap_or_default().to_owned(),
        name_with_owner: r["nameWithOwner"].as_str().unwrap_or_default().to_owned(),
        is_private: r["isPrivate"].as_bool().unwrap_or(false),
        is_archived: r["isArchived"].as_bool().unwrap_or(false),
        is_template: r["isTemplate"].as_bool().unwrap_or(false),
        description: r["description"].as_str().map(ToOwned::to_owned),
        primary_language: r.get("primaryLanguage").and_then(|pl| {
            if pl.is_null() {
                None
            } else {
                Some(RepoPrimaryLanguage {
                    color: pl
                        .get("color")
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned),
                    id: pl.get("id").and_then(|v| v.as_str()).map(ToOwned::to_owned),
                    name: pl
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned),
                })
            }
        }),
        fork_count: r["forkCount"].as_u64().unwrap_or(0),
        star_count: r["starCount"].as_u64().unwrap_or(0),
    };
    let options = RepoCardOptions {
        common: json_to_common_options(opts, node_env, Some("default_repocard")),
        show_owner: opts
            .get("show_owner")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        description_lines_count: opts
            .get("description_lines_count")
            .and_then(serde_json::Value::as_i64),
    };
    render_repo_card(&repo, &options)
}

fn render_top_langs_case(tc: &serde_json::Value, node_env: &str) -> Result<String, CardError> {
    let langs = parse_top_langs(&tc["langs"]);
    let opts = &tc["options"];
    let options = TopLanguagesCardOptions {
        common: json_to_common_options(opts, node_env, None),
        hide_title: opts
            .get("hide_title")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        card_width: opts.get("card_width").and_then(serde_json::Value::as_f64),
        hide: json_to_str_vec(opts.get("hide")),
        layout: opts
            .get("layout")
            .and_then(|v| v.as_str())
            .and_then(TopLangLayout::parse_strict)
            .unwrap_or(TopLangLayout::Normal),
        custom_title: opts
            .get("custom_title")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        langs_count: opts.get("langs_count").and_then(serde_json::Value::as_i64),
        disable_animations: opts
            .get("disable_animations")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        hide_progress: opts
            .get("hide_progress")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        stats_format: opts
            .get("stats_format")
            .and_then(|v| v.as_str())
            .and_then(TopLangStatsFormat::parse_strict)
            .unwrap_or(TopLangStatsFormat::Percentages),
    };
    render_top_languages(&langs, &options)
}

fn render_card_case(tc: &serde_json::Value) -> Result<String, CardError> {
    let kind = tc["kind"].as_str().unwrap_or("");
    let node_env = tc["node_env"].as_str().unwrap_or("production");
    let opts = &tc["options"];
    match kind {
        "stats" => render_stats_case(tc, node_env),
        "repo" => render_repo_case(tc, node_env),
        "top_langs" => render_top_langs_case(tc, node_env),
        "wakatime" => {
            let stats: WakatimeData = serde_json::from_value(tc["stats"].clone())
                .map_err(|e| CardError::custom(ErrorKind::UpstreamDecode, e.to_string(), None))?;
            let options = WakatimeCardOptions {
                common: json_to_common_options(opts, node_env, None),
                hide_title: opts
                    .get("hide_title")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                hide: json_to_str_vec(opts.get("hide")),
                card_width: opts.get("card_width").and_then(serde_json::Value::as_f64),
                line_height: opts
                    .get("line_height")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(25),
                hide_progress: opts
                    .get("hide_progress")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                custom_title: opts
                    .get("custom_title")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned),
                layout: WakatimeLayout::from_query(opts.get("layout").and_then(|v| v.as_str())),
                langs_count: opts.get("langs_count").and_then(serde_json::Value::as_i64),
                display_format: WakatimeDisplayFormat::from_query(
                    opts.get("display_format").and_then(|v| v.as_str()),
                ),
                disable_animations: opts
                    .get("disable_animations")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            };
            render_wakatime_card(&stats, &options)
        }
        "gist" => {
            let g = &tc["gist"];
            let gist = GistData {
                name: g["name"].as_str().unwrap_or_default().to_owned(),
                name_with_owner: g["nameWithOwner"].as_str().unwrap_or_default().to_owned(),
                description: g["description"].as_str().map(ToOwned::to_owned),
                language: g["language"].as_str().map(ToOwned::to_owned),
                stars_count: g["starsCount"].as_u64().unwrap_or(0),
                forks_count: g["forksCount"].as_u64().unwrap_or(0),
            };
            let options = GistCardOptions {
                common: json_to_common_options(opts, node_env, None),
                show_owner: opts
                    .get("show_owner")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            };
            render_gist_card(&gist, &options)
        }
        "error" => {
            let p = &tc["params"];
            let msg = p["message"].as_str().unwrap_or_default();
            let sec = p["secondaryMessage"].as_str().unwrap_or_default();
            let ro = p
                .get("renderOptions")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            let common = json_to_common_options(&ro, node_env, None);
            let show_repo_link = ro
                .get("show_repo_link")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            render_error(
                msg,
                sec,
                &ErrorRenderOptions {
                    colors: common.colors,
                    show_repo_link,
                },
            )
        }
        other => Err(CardError::custom(
            ErrorKind::Render,
            format!("unknown card kind {other}"),
            None,
        )),
    }
}

fn check_cards_corpus(card_cases: &[serde_json::Value], report: &mut DiffReport) {
    for tc in card_cases {
        report.compared += 1;
        let name = tc["name"].as_str().unwrap_or("unknown");
        let expected_svg = tc["svg"].as_str();
        let expected_err = tc["error"].as_str();
        let rust_res = render_card_case(tc);
        match (rust_res, expected_svg, expected_err) {
            (Ok(rust_svg), Some(node_svg), None) => {
                // Intentional security divergence from legacy Node.js: `render_error` now
                // HTML-encodes `secondary_message` to prevent SVG script injection.
                let expected: std::borrow::Cow<'_, str> = if name == "error_gradient_bg_quirk" {
                    std::borrow::Cow::Owned(
                        node_svg.replace("Secondary <msg>", "Secondary &#60;msg&#62;"),
                    )
                } else {
                    std::borrow::Cow::Borrowed(node_svg)
                };
                report.record_svg(name, &rust_svg, &expected);
            }
            (Err(err), None, Some(node_err)) => {
                if node_err.contains("border_color") {
                    if err.kind() != ErrorKind::InvalidColorOrTheme {
                        report.mismatches.push(format!(
                            "card {name} expected InvalidColorOrTheme, got {err:?}"
                        ));
                    }
                } else if err.message() != node_err {
                    report.mismatches.push(format!(
                        "card {name} error mismatch: rust={:?} node={node_err:?}",
                        err.message()
                    ));
                }
            }
            (res, svg, err) => report.mismatches.push(format!(
                "card {name} ok/err mismatch: rust={res:?} node_svg={} node_err={err:?}",
                svg.is_some()
            )),
        }
    }
}

fn check_themes_corpus(base_stats: &StatsData, report: &mut DiffReport) {
    let theme_cases: Vec<ThemeCase> = load_fixture("themes.json");
    assert_eq!(theme_cases.len(), 75, "expected all 75 themes in corpus");
    for tc in &theme_cases {
        report.compared += 1;
        let opts = StatsCardOptions {
            common: CommonCardOptions {
                colors: ColorOverrides {
                    theme: Some(tc.theme.clone()),
                    ..Default::default()
                },
                animation_policy: AnimationPolicy::IncludeKeyframes,
                ..Default::default()
            },
            show_icons: true,
            ..Default::default()
        };
        match render_stats_card(base_stats, &opts) {
            Ok(rust_svg) => report.record_svg(&format!("theme:{}", tc.theme), &rust_svg, &tc.svg),
            Err(err) => report
                .mismatches
                .push(format!("theme {} failed: {err}", tc.theme)),
        }
    }
}

fn check_locales_corpus(base_stats: &StatsData, report: &mut DiffReport) {
    let locale_cases: Vec<LocaleCase> = load_fixture("locales.json");
    assert_eq!(locale_cases.len(), 46 * 3, "expected 46*3 locale cases");
    let base_langs = parse_top_langs(&serde_json::json!({
        "HTML": { "color": "#e34c26", "name": "HTML", "size": 200, "count": 1 },
        "JavaScript": { "color": "#f1e05a", "name": "JavaScript", "size": 150, "count": 2 },
        "CSS": { "color": "#563d7c", "name": "CSS", "size": 100, "count": 1 },
        "Rust": { "color": "#dea584", "name": "Rust", "size": 80, "count": 1 },
        "Python": { "color": "#3572A5", "name": "Python", "size": 50, "count": 1 }
    }));
    for tc in &locale_cases {
        report.compared += 1;
        let rust_res = if tc.kind == "stats" {
            let mut s = base_stats.clone();
            s.name.clone_from(&tc.name);
            let opts = StatsCardOptions {
                common: CommonCardOptions {
                    locale: Some(tc.locale.clone()),
                    animation_policy: AnimationPolicy::IncludeKeyframes,
                    ..Default::default()
                },
                show_icons: true,
                ..Default::default()
            };
            render_stats_card(&s, &opts)
        } else {
            let opts = TopLanguagesCardOptions {
                common: CommonCardOptions {
                    locale: Some(tc.locale.clone()),
                    animation_policy: AnimationPolicy::IncludeKeyframes,
                    ..Default::default()
                },
                ..Default::default()
            };
            render_top_languages(&base_langs, &opts)
        };
        match rust_res {
            Ok(rust_svg) => report.record_svg(
                &format!("locale:{}:{}:{}", tc.kind, tc.locale, tc.name),
                &rust_svg,
                &tc.svg,
            ),
            Err(err) => report
                .mismatches
                .push(format!("locale {} {} failed: {err}", tc.kind, tc.locale)),
        }
    }
}

async fn run_single_http_case(tc: HttpCase, report: &mut DiffReport) {
    let mut pats = Vec::new();
    if let Some(p1) = tc.env.pat_1 {
        pats.push(NamedPat {
            name: "PAT_1".to_owned(),
            token: ApiToken::new(p1),
        });
    }
    if let Some(p2) = tc.env.pat_2 {
        pats.push(NamedPat {
            name: "PAT_2".to_owned(),
            token: ApiToken::new(p2),
        });
    }
    let runtime_mode = match tc.env.node_env.as_str() {
        "development" => RuntimeMode::Development,
        "test" => RuntimeMode::Test,
        _ => RuntimeMode::Production,
    };
    let cfg = AppConfig {
        pats,
        cache_seconds_override: tc.env.cache_seconds.as_deref().and_then(parse_js_int),
        enable_status_endpoints: true,
        runtime_mode,
        ..AppConfig::default()
    };
    let router = build_router(AppState::new(cfg, MockHttpClient::new(tc.mock_responses)));
    let uri = if tc.query.is_empty() {
        tc.route.clone()
    } else {
        format!("{}?{}", tc.route, tc.query)
    };
    let Ok(req) = Request::builder().uri(&uri).body(axum::body::Body::empty()) else {
        report
            .mismatches
            .push(format!("http {} invalid uri", tc.name));
        return;
    };
    let resp = match router.oneshot(req).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let Ok(bytes) = to_bytes(resp.into_body(), 4 * 1024 * 1024).await else {
        report
            .mismatches
            .push(format!("http {} body read failed", tc.name));
        return;
    };
    let Ok(body) = String::from_utf8(bytes.to_vec()) else {
        report
            .mismatches
            .push(format!("http {} non-utf8 body", tc.name));
        return;
    };
    if status != tc.expected_status {
        report.mismatches.push(format!(
            "http {} status mismatch: rust={status} node={}",
            tc.name, tc.expected_status
        ));
        return;
    }
    for (hk, hv) in &tc.expected_headers {
        let actual = headers.get(hk.as_str()).and_then(|v| v.to_str().ok());
        if actual != Some(hv.as_str()) {
            report.mismatches.push(format!(
                "http {} header {hk} mismatch: rust={actual:?} node={hv:?}",
                tc.name
            ));
        }
    }
    if body != tc.expected_body {
        report.record_svg(&format!("http:{}", tc.name), &body, &tc.expected_body);
    }
}

async fn check_http_corpus(report: &mut DiffReport) {
    let http_cases: Vec<HttpCase> = load_fixture("http.json");
    for tc in http_cases {
        report.compared += 1;
        run_single_http_case(tc, report).await;
    }
}

#[tokio::test]
async fn differential_matches_recorded_node_corpus() {
    let mut report = DiffReport::default();
    check_rank_corpus(&mut report);

    let utils: UtilsCorpus = load_fixture("utils.json");
    check_utils_formatting(&utils, &mut report);
    check_utils_parsing_and_ops(&utils, &mut report);
    check_utils_colors_and_cache(&utils, &mut report);

    let card_cases: Vec<serde_json::Value> = load_fixture("cards.json");
    check_cards_corpus(&card_cases, &mut report);

    let base_stats = parse_stats_data(&card_cases[0]["stats"]);
    check_themes_corpus(&base_stats, &mut report);
    check_locales_corpus(&base_stats, &mut report);
    check_http_corpus(&mut report).await;

    println!(
        "differential_corpus_summary: compared_count={} diff_count={} float_ulp_normalizations={}",
        report.compared,
        report.mismatches.len(),
        report.float_ulp_normalizations
    );
    assert!(
        report.mismatches.is_empty(),
        "expected 0 differential mismatches, found {}:\n{}",
        report.mismatches.len(),
        report.mismatches.join("\n")
    );
}

fn live_stats_and_repo_checks(live: &serde_json::Value, rank: Rank) {
    let stats = StatsData {
        name: "Live Node".to_owned(),
        total_prs: 120,
        total_prs_merged: 100,
        merged_prs_percentage: 83.33,
        total_reviews: 15,
        total_commits: 420,
        total_issues: 40,
        total_stars: 550,
        total_discussions_started: 3,
        total_discussions_answered: 7,
        contributed_to: 18,
        rank,
    };
    let stats_svg = render_stats_card(
        &stats,
        &StatsCardOptions {
            common: CommonCardOptions {
                colors: ColorOverrides {
                    theme: Some("tokyonight".to_owned()),
                    ..Default::default()
                },
                ..Default::default()
            },
            show_icons: true,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("stats svg failed: {e}"));
    let node_stats_svg = live["statsSvg"].as_str().unwrap_or("");
    assert!(
        compare_svg_with_contract("live:stats", &stats_svg, node_stats_svg).0,
        "live stats svg differed"
    );

    let repo_svg = render_repo_card(
        &RepositoryData {
            name: "hello-rust".to_owned(),
            name_with_owner: "octocat/hello-rust".to_owned(),
            is_private: false,
            is_archived: false,
            is_template: true,
            description: Some("Fast & clean :rocket: <rust>".to_owned()),
            primary_language: Some(RepoPrimaryLanguage {
                color: Some("#dea584".to_owned()),
                id: Some("1".to_owned()),
                name: Some("Rust".to_owned()),
            }),
            fork_count: 22,
            star_count: 1500,
        },
        &RepoCardOptions {
            show_owner: true,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("repo svg failed: {e}"));
    let node_repo_svg = live["repoSvg"].as_str().unwrap_or("");
    assert!(
        compare_svg_with_contract("live:repo", &repo_svg, node_repo_svg).0,
        "live repo svg differed"
    );
}

fn live_langs_waka_gist_checks(live: &serde_json::Value) {
    let mut langs = TopLanguagesMap::new();
    for (name, color, size, count) in [
        ("Rust", "#dea584", 500.0, 3),
        ("TypeScript", "#3178c6", 300.0, 2),
        ("CSS", "#563d7c", 100.0, 1),
    ] {
        langs.insert(
            name.to_owned(),
            LanguageStat {
                name: name.to_owned(),
                color: Some(color.to_owned()),
                size,
                count,
            },
        );
    }
    let langs_svg = render_top_languages(
        &langs,
        &TopLanguagesCardOptions {
            layout: TopLangLayout::Donut,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("langs svg failed: {e}"));
    assert!(
        compare_svg_with_contract(
            "live:top_langs",
            &langs_svg,
            live["langsSvg"].as_str().unwrap_or("")
        )
        .0,
        "live top_langs svg differed"
    );

    let waka_svg = render_wakatime_card(
        &WakatimeData {
            languages: vec![
                WakatimeLanguage {
                    name: "Rust".to_owned(),
                    text: "10 hrs 5 mins".to_owned(),
                    percent: 80.5,
                    hours: 10,
                    minutes: 5,
                    digital: "10:05".to_owned(),
                    total_seconds: 36300.0,
                },
                WakatimeLanguage {
                    name: "TOML".to_owned(),
                    text: "2 hrs 25 mins".to_owned(),
                    percent: 19.5,
                    hours: 2,
                    minutes: 25,
                    digital: "2:25".to_owned(),
                    total_seconds: 8700.0,
                },
            ],
            range: "last_7_days".to_owned(),
            is_coding_activity_visible: true,
            is_other_usage_visible: true,
            username: "live".to_owned(),
        },
        &WakatimeCardOptions {
            layout: WakatimeLayout::Compact,
            display_format: WakatimeDisplayFormat::Percent,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("waka svg failed: {e}"));
    assert!(
        compare_svg_with_contract(
            "live:wakatime",
            &waka_svg,
            live["wakaSvg"].as_str().unwrap_or("")
        )
        .0,
        "live wakatime svg differed"
    );

    let gist_svg = render_gist_card(
        &GistData {
            name: "snippet.rs".to_owned(),
            name_with_owner: "octocat/snippet.rs".to_owned(),
            description: Some("Live gist :fire:".to_owned()),
            language: Some("Rust".to_owned()),
            stars_count: 42,
            forks_count: 7,
        },
        &GistCardOptions {
            show_owner: true,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("gist svg failed: {e}"));
    assert!(
        compare_svg_with_contract(
            "live:gist",
            &gist_svg,
            live["gistSvg"].as_str().unwrap_or("")
        )
        .0,
        "live gist svg differed"
    );
}

fn verify_live_node_payload(live: &serde_json::Value) {
    let rank = calculate_rank(RankInput {
        all_commits: false,
        commits: 420,
        prs: 120,
        issues: 40,
        reviews: 15,
        repos: 10,
        stars: 550,
        followers: 80,
    });
    assert_eq!(
        rank.level,
        live["rank"]["level"].as_str().unwrap_or(""),
        "live rank level mismatch"
    );
    let node_pct = live["rank"]["percentile"].as_f64().unwrap_or(f64::NAN);
    assert!(
        (rank.percentile - node_pct).abs() <= 1e-12,
        "live rank percentile mismatch"
    );
    assert_eq!(
        k_formatter(1999.0, None),
        live["kfmt"].as_str().unwrap_or(""),
        "live kFormatter mismatch"
    );
    let got_bytes = format_bytes(1536.0).unwrap_or_else(|e| panic!("format_bytes failed: {e}"));
    assert_eq!(
        got_bytes,
        live["bytes"].as_str().unwrap_or(""),
        "live formatBytes mismatch"
    );
    assert_eq!(
        encode_html("<a & b &#123;"),
        live["html"].as_str().unwrap_or(""),
        "live encodeHTML mismatch"
    );
    let node_wrap: Vec<String> = live["wrap"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        wrap_text_multiline("one two three four five", 10, 2),
        node_wrap,
        "live wrapTextMultiline mismatch"
    );
    live_stats_and_repo_checks(live, rank);
    live_langs_waka_gist_checks(live);
}

const LIVE_NODE_SCRIPT: &str = r##"
import { calculateRank } from "./src/calculateRank.js";
import { kFormatter, formatBytes, wrapTextMultiline } from "./src/common/fmt.js";
import { encodeHTML } from "./src/common/html.js";
import { renderStatsCard } from "./src/cards/stats.js";
import { renderRepoCard } from "./src/cards/repo.js";
import { renderTopLanguages } from "./src/cards/top-languages.js";
import { renderWakatimeCard } from "./src/cards/wakatime.js";
import { renderGistCard } from "./src/cards/gist.js";

process.env.NODE_ENV = "production";
const stats = {
  name: "Live Node",
  totalPRs: 120,
  totalPRsMerged: 100,
  mergedPRsPercentage: 83.33,
  totalReviews: 15,
  totalCommits: 420,
  totalIssues: 40,
  totalStars: 550,
  totalDiscussionsStarted: 3,
  totalDiscussionsAnswered: 7,
  contributedTo: 18,
  rank: calculateRank({ all_commits: false, commits: 420, prs: 120, issues: 40, reviews: 15, repos: 10, stars: 550, followers: 80 }),
};
const repo = {
  name: "hello-rust",
  nameWithOwner: "octocat/hello-rust",
  isPrivate: false,
  isArchived: false,
  isTemplate: true,
  starCount: 1500,
  description: "Fast & clean :rocket: <rust>",
  primaryLanguage: { color: "#dea584", id: "1", name: "Rust" },
  forkCount: 22,
};
const langs = {
  Rust: { color: "#dea584", name: "Rust", size: 500, count: 3 },
  TypeScript: { color: "#3178c6", name: "TypeScript", size: 300, count: 2 },
  CSS: { color: "#563d7c", name: "CSS", size: 100, count: 1 },
};
const waka = {
  languages: [
    { name: "Rust", text: "10 hrs 5 mins", percent: 80.5, hours: 10, minutes: 5, digital: "10:05", total_seconds: 36300 },
    { name: "TOML", text: "2 hrs 25 mins", percent: 19.5, hours: 2, minutes: 25, digital: "2:25", total_seconds: 8700 },
  ],
  range: "last_7_days",
  is_coding_activity_visible: true,
  is_other_usage_visible: true,
  username: "live",
};
const gist = {
  name: "snippet.rs",
  nameWithOwner: "octocat/snippet.rs",
  description: "Live gist :fire:",
  language: "Rust",
  starsCount: 42,
  forksCount: 7,
};

console.log(JSON.stringify({
  rank: stats.rank,
  kfmt: kFormatter(1999),
  bytes: formatBytes(1536),
  html: encodeHTML("<a & b &#123;"),
  wrap: wrapTextMultiline("one two three four five", 10, 2),
  statsSvg: renderStatsCard(stats, { show_icons: true, theme: "tokyonight" }),
  repoSvg: renderRepoCard(repo, { show_owner: true }),
  langsSvg: renderTopLanguages(langs, { layout: "donut" }),
  wakaSvg: renderWakatimeCard(waka, { layout: "compact", display_format: "percent" }),
  gistSvg: renderGistCard(gist, { show_owner: true }),
}));
"##;

#[test]
fn side_by_side_live_node_if_present() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let js_entry = repo_root.join("src/calculateRank.js");
    if !js_entry.exists() {
        println!(
            "side_by_side_live_node_if_present: live JS source not present ({} removed); recorded corpus in tests/fixtures/diff-corpus/ covers parity.",
            js_entry.display()
        );
        return;
    }

    let output = match Command::new("node")
        .arg("--input-type=module")
        .arg("-e")
        .arg(LIVE_NODE_SCRIPT)
        .current_dir(&repo_root)
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            println!(
                "side_by_side_live_node_if_present: node binary unavailable ({err}); skipping live comparison."
            );
            return;
        }
    };
    assert!(
        output.status.success(),
        "live node execution failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let live: serde_json::Value = match serde_json::from_slice(&output.stdout) {
        Ok(v) => v,
        Err(err) => panic!("invalid JSON from live node: {err}"),
    };
    verify_live_node_payload(&live);
    println!(
        "side_by_side_live_node_if_present: compared_count=10 diff_count=0 (live Node.js verified)"
    );
}
