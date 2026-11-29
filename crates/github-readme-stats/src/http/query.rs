//! Query parameter extractors preserving JS/Express duplicate-key and coercion rules.

use std::collections::BTreeMap;

use crate::fmt::{ColorOverrides, parse_boolean, parse_js_int};

/// Parsed raw query parameters supporting duplicate keys cleanly (e.g. `layout=pie&layout=compact`).
///
/// In Express, `?layout=pie` produces `"pie"` while `?layout=a&layout=b` produces
/// `["a", "b"]` — `top-langs.js` explicitly rejects array `layout` / `stats_format`!
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QueryParams {
    entries: BTreeMap<String, Vec<String>>,
}

impl QueryParams {
    /// Parses a raw URL query string (without leading `?`).
    ///
    /// Matches Node/Express `querystring` behavior: `&`-delimited pairs,
    /// `+` decoded as ASCII space `' '`, `%XX` UTF-8 percent-decoding (with
    /// lossy UTF-8 replacement on invalid byte sequences rather than panicking),
    /// keys without `=` yielding `""`, and duplicate keys preserved in order.
    pub(crate) fn from_raw_query(raw: &str) -> Self {
        let mut entries: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, v) in http_form_pairs(raw) {
            entries.entry(k).or_default().push(v);
        }
        Self { entries }
    }

    /// Parses an optional raw query string (`RawQuery(Option<String>)` from Axum).
    pub(crate) fn from_option(raw: Option<&str>) -> Self {
        match raw {
            Some(s) => Self::from_raw_query(s),
            None => Self::default(),
        }
    }

    /// Returns the single string value for `key` if provided once, `None` if absent or repeated.
    pub(crate) fn get_single(&self, key: &str) -> Option<&str> {
        self.entries
            .get(key)
            .filter(|vals| vals.len() == 1)
            .and_then(|vals| vals.first())
            .map(String::as_str)
    }

    /// Returns all values associated with `key`, or `&[]` if absent.
    #[cfg(test)]
    pub(crate) fn get_all(&self, key: &str) -> &[String] {
        self.entries.get(key).map_or(&[], Vec::as_slice)
    }

    /// Returns `true` if `key` appears in the query string at all (even repeated or empty).
    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Returns `true` if `key` was supplied multiple times (`Array.isArray(val)` in Express).
    #[cfg(test)]
    pub(crate) fn is_repeated(&self, key: &str) -> bool {
        self.entries.get(key).is_some_and(|vals| vals.len() > 1)
    }

    /// Parses a single query value with `parse_boolean`, returning `None` if absent/repeated/invalid.
    pub(crate) fn get_bool(&self, key: &str) -> Option<bool> {
        self.get_single(key).and_then(parse_boolean)
    }

    /// Parses a single query value with `parse_js_int`, returning `None` if absent/repeated/NaN.
    pub(crate) fn get_js_int(&self, key: &str) -> Option<i64> {
        self.get_single(key).and_then(parse_js_int)
    }

    /// Parses a single query value as `f64` using JS `parseInt` semantics (`parseInt(val, 10)`).
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "JS parseInt returns an integer Number (f64); card dimensions/years fit well within exact f64 range"
    )]
    pub(crate) fn get_js_int_f64(&self, key: &str) -> Option<f64> {
        self.get_js_int(key).map(|v| v as f64)
    }

    /// Parses a single query value using JS `Number(...)` / `parseFloat` semantics (`f64`).
    pub(crate) fn get_f64(&self, key: &str) -> Option<f64> {
        let raw = self.get_single(key)?.trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// Extracts common error-card / card color overrides (`title_color`, `text_color`,
    /// `icon_color`, `bg_color`, `border_color`, `ring_color`, `theme`).
    pub(crate) fn color_overrides(&self) -> ColorOverrides {
        ColorOverrides {
            title_color: self.get_single("title_color").map(ToOwned::to_owned),
            text_color: self.get_single("text_color").map(ToOwned::to_owned),
            icon_color: self.get_single("icon_color").map(ToOwned::to_owned),
            bg_color: self.get_single("bg_color").map(ToOwned::to_owned),
            border_color: self.get_single("border_color").map(ToOwned::to_owned),
            ring_color: self.get_single("ring_color").map(ToOwned::to_owned),
            theme: self.get_single("theme").map(ToOwned::to_owned),
        }
    }

    /// Extracts error-card color overrides matching `api/*.js` (`renderOptions`),
    /// which forwards `title_color`, `text_color`, `bg_color`, `border_color`, `theme`
    /// (leaving `icon_color` and `ring_color` `None`).
    pub(crate) fn error_color_overrides(&self) -> ColorOverrides {
        ColorOverrides {
            title_color: self.get_single("title_color").map(ToOwned::to_owned),
            text_color: self.get_single("text_color").map(ToOwned::to_owned),
            icon_color: None,
            bg_color: self.get_single("bg_color").map(ToOwned::to_owned),
            border_color: self.get_single("border_color").map(ToOwned::to_owned),
            ring_color: None,
            theme: self.get_single("theme").map(ToOwned::to_owned),
        }
    }
}

/// Minimal `application/x-www-form-urlencoded` query pair parser without adding extra crates.
fn http_form_pairs(raw: &str) -> Vec<(String, String)> {
    let trimmed = raw.strip_prefix('?').unwrap_or(raw);
    if trimmed.is_empty() {
        return Vec::new();
    }

    trimmed
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => (percent_decode_plus(k), percent_decode_plus(v)),
            None => (percent_decode_plus(pair), String::new()),
        })
        .collect()
}

/// Decodes `+` as space `' '` and valid `%XX` hex escapes as UTF-8 bytes.
fn percent_decode_plus(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }

    String::from_utf8(out)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_empty_and_simple_queries() {
        assert_eq!(QueryParams::from_raw_query(""), QueryParams::default());
        assert_eq!(QueryParams::from_option(None), QueryParams::default());

        let q = QueryParams::from_raw_query("username=anuraghazra&show_icons=true&flag");
        assert_eq!(q.get_single("username"), Some("anuraghazra"));
        assert_eq!(q.get_bool("show_icons"), Some(true));
        assert_eq!(q.get_single("flag"), Some(""));
        assert!(q.contains_key("flag"));
        assert!(!q.contains_key("missing"));
    }

    #[test]
    fn decodes_plus_and_percent_utf8() {
        let q = QueryParams::from_raw_query(
            "custom_title=Hello+World%21&emoji=%F0%9F%92%A9&bad=%ZZ&empty=",
        );
        assert_eq!(q.get_single("custom_title"), Some("Hello World!"));
        assert_eq!(q.get_single("emoji"), Some("💩"));
        assert_eq!(q.get_single("bad"), Some("%ZZ"));
        assert_eq!(q.get_single("empty"), Some(""));
    }

    #[test]
    fn preserves_duplicate_keys_like_express() {
        let q = QueryParams::from_raw_query("layout=pie&layout=compact&hide=stars&hide=commits");
        assert!(q.contains_key("layout"));
        assert!(q.is_repeated("layout"));
        assert_eq!(q.get_single("layout"), None);
        assert_eq!(q.get_all("layout"), &["pie", "compact"]);
        assert_eq!(q.get_all("hide"), &["stars", "commits"]);
    }

    #[test]
    fn parses_numbers_and_colors() {
        let q = QueryParams::from_raw_query(
            "card_width=400px&commits_year=2024&size_weight=0.5&title_color=fff&theme=radical",
        );
        assert_eq!(q.get_js_int("card_width"), Some(400));
        assert_eq!(q.get_js_int_f64("card_width"), Some(400.0));
        assert_eq!(q.get_js_int("commits_year"), Some(2024));
        assert_eq!(q.get_f64("size_weight"), Some(0.5));

        let colors = q.color_overrides();
        assert_eq!(colors.title_color.as_deref(), Some("fff"));
        assert_eq!(colors.theme.as_deref(), Some("radical"));
        assert_eq!(colors.icon_color, None);

        let err_colors = q.error_color_overrides();
        assert_eq!(err_colors.title_color.as_deref(), Some("fff"));
        assert_eq!(err_colors.theme.as_deref(), Some("radical"));
    }

    #[test]
    fn handles_leading_question_mark_and_empty_segments() {
        let q = QueryParams::from_raw_query("?a=1&&b=2&");
        assert_eq!(q.get_single("a"), Some("1"));
        assert_eq!(q.get_single("b"), Some("2"));
        assert!(!q.contains_key(""));
    }
}
