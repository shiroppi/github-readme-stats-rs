//! Emoji shortcode lookup matching `emoji-name-map` v2.0.3 (`src/common/ops.js`).

use std::collections::HashMap;
use std::sync::LazyLock;

const RAW_EMOJI_DATASOURCE_JSON: &str = include_str!("data/emoji_datasource.json");

static EMOJI_MAP: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(RAW_EMOJI_DATASOURCE_JSON).unwrap_or_else(|_| HashMap::new())
});

/// Looks up an emoji by bare name or `:name:` token (matching `emoji-name-map.get`).
pub(crate) fn emoji_for_name(name: &str) -> Option<&'static str> {
    let key = if let Some(rest) = name.strip_prefix(':') {
        let end = rest.char_indices().next_back().map_or(0, |(idx, _)| idx);
        &rest[..end]
    } else {
        name
    };
    EMOJI_MAP.get(key).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_empty_short_multibyte_and_valid_tokens_without_panicking() {
        assert_eq!(emoji_for_name(""), None);
        assert_eq!(emoji_for_name(":"), None);
        assert_eq!(emoji_for_name("::"), None);
        assert_eq!(emoji_for_name(":é"), None);
        assert_eq!(emoji_for_name(":💩"), None);
        assert_eq!(emoji_for_name(":heart:"), Some("❤️"));
        assert_eq!(emoji_for_name("heart"), Some("❤️"));
        assert_eq!(emoji_for_name(":nonexistent:"), None);
    }
}
