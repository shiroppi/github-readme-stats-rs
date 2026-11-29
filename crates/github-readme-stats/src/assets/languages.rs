//! GitHub Linguist programming language colors (`src/common/languageColors.json`).

use std::collections::HashMap;
use std::sync::LazyLock;

const RAW_LANGUAGE_COLORS_JSON: &str = include_str!("data/language_colors.json");

static LANGUAGE_COLORS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(RAW_LANGUAGE_COLORS_JSON).unwrap_or_else(|_| HashMap::new())
});

/// Default fallback language hex color (`"#858585"`).
pub const DEFAULT_LANGUAGE_COLOR: &str = "#858585";

/// Looks up the hex color string (e.g. `"#3572A5"`) for `language` if known.
pub fn language_color(language: &str) -> Option<&'static str> {
    LANGUAGE_COLORS.get(language).map(String::as_str)
}

/// Looks up the language color or returns [`DEFAULT_LANGUAGE_COLOR`].
pub fn language_color_or_default(language: &str) -> &'static str {
    language_color(language).unwrap_or(DEFAULT_LANGUAGE_COLOR)
}
