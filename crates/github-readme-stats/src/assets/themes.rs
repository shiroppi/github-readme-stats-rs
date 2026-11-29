//! Built-in card color themes (`themes/index.js`).

/// Raw color strings for a built-in theme (hex digits without `#`, or gradient spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    /// Theme title hex color.
    pub title_color: &'static str,
    /// Theme icon hex color.
    pub icon_color: &'static str,
    /// Theme text hex color.
    pub text_color: &'static str,
    /// Theme background hex color or comma-separated gradient definition.
    pub bg_color: &'static str,
    /// Optional theme border hex color (defaults to `"e4e2e2"` when `None`).
    pub border_color: Option<&'static str>,
    /// Optional theme rank ring hex color (falls back to `title_color`).
    pub ring_color: Option<&'static str>,
}

const THEME_NAMES: &[&str] = &[
    "default",
    "default_repocard",
    "transparent",
    "shadow_red",
    "shadow_green",
    "shadow_blue",
    "dark",
    "radical",
    "merko",
    "gruvbox",
    "gruvbox_light",
    "tokyonight",
    "onedark",
    "cobalt",
    "synthwave",
    "highcontrast",
    "dracula",
    "prussian",
    "monokai",
    "vue",
    "vue-dark",
    "shades-of-purple",
    "nightowl",
    "buefy",
    "blue-green",
    "algolia",
    "great-gatsby",
    "darcula",
    "bear",
    "solarized-dark",
    "solarized-light",
    "chartreuse-dark",
    "nord",
    "gotham",
    "material-palenight",
    "graywhite",
    "vision-friendly-dark",
    "ayu-mirage",
    "midnight-purple",
    "calm",
    "flag-india",
    "omni",
    "react",
    "jolly",
    "maroongold",
    "yeblu",
    "blueberry",
    "slateorange",
    "kacho_ga",
    "outrun",
    "ocean_dark",
    "city_lights",
    "github_dark",
    "github_dark_dimmed",
    "discord_old_blurple",
    "aura_dark",
    "panda",
    "noctis_minimus",
    "cobalt2",
    "swift",
    "aura",
    "apprentice",
    "moltack",
    "codeSTACKr",
    "rose_pine",
    "catppuccin_latte",
    "catppuccin_mocha",
    "date_night",
    "one_dark_pro",
    "rose",
    "holi",
    "neon",
    "blue_navy",
    "calm_pink",
    "ambient_gradient",
];

const BUILTIN_THEMES: &[(&str, ThemePalette)] = &[
    (
        "default",
        ThemePalette {
            title_color: "2f80ed",
            icon_color: "4c71f2",
            text_color: "434d58",
            bg_color: "fffefe",
            border_color: Some("e4e2e2"),
            ring_color: None,
        },
    ),
    (
        "default_repocard",
        ThemePalette {
            title_color: "2f80ed",
            icon_color: "586069",
            text_color: "434d58",
            bg_color: "fffefe",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "transparent",
        ThemePalette {
            title_color: "006AFF",
            icon_color: "0579C3",
            text_color: "417E87",
            bg_color: "ffffff00",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "shadow_red",
        ThemePalette {
            title_color: "9A0000",
            icon_color: "4F0000",
            text_color: "444",
            bg_color: "ffffff00",
            border_color: Some("4F0000"),
            ring_color: None,
        },
    ),
    (
        "shadow_green",
        ThemePalette {
            title_color: "007A00",
            icon_color: "003D00",
            text_color: "444",
            bg_color: "ffffff00",
            border_color: Some("003D00"),
            ring_color: None,
        },
    ),
    (
        "shadow_blue",
        ThemePalette {
            title_color: "00779A",
            icon_color: "004450",
            text_color: "444",
            bg_color: "ffffff00",
            border_color: Some("004490"),
            ring_color: None,
        },
    ),
    (
        "dark",
        ThemePalette {
            title_color: "fff",
            icon_color: "79ff97",
            text_color: "9f9f9f",
            bg_color: "151515",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "radical",
        ThemePalette {
            title_color: "fe428e",
            icon_color: "f8d847",
            text_color: "a9fef7",
            bg_color: "141321",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "merko",
        ThemePalette {
            title_color: "abd200",
            icon_color: "b7d364",
            text_color: "68b587",
            bg_color: "0a0f0b",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "gruvbox",
        ThemePalette {
            title_color: "fabd2f",
            icon_color: "fe8019",
            text_color: "8ec07c",
            bg_color: "282828",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "gruvbox_light",
        ThemePalette {
            title_color: "b57614",
            icon_color: "af3a03",
            text_color: "427b58",
            bg_color: "fbf1c7",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "tokyonight",
        ThemePalette {
            title_color: "70a5fd",
            icon_color: "bf91f3",
            text_color: "38bdae",
            bg_color: "1a1b27",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "onedark",
        ThemePalette {
            title_color: "e4bf7a",
            icon_color: "8eb573",
            text_color: "df6d74",
            bg_color: "282c34",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "cobalt",
        ThemePalette {
            title_color: "e683d9",
            icon_color: "0480ef",
            text_color: "75eeb2",
            bg_color: "193549",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "synthwave",
        ThemePalette {
            title_color: "e2e9ec",
            icon_color: "ef8539",
            text_color: "e5289e",
            bg_color: "2b213a",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "highcontrast",
        ThemePalette {
            title_color: "e7f216",
            icon_color: "00ffff",
            text_color: "fff",
            bg_color: "000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "dracula",
        ThemePalette {
            title_color: "ff6e96",
            icon_color: "79dafa",
            text_color: "f8f8f2",
            bg_color: "282a36",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "prussian",
        ThemePalette {
            title_color: "bddfff",
            icon_color: "38a0ff",
            text_color: "6e93b5",
            bg_color: "172f45",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "monokai",
        ThemePalette {
            title_color: "eb1f6a",
            icon_color: "e28905",
            text_color: "f1f1eb",
            bg_color: "272822",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "vue",
        ThemePalette {
            title_color: "41b883",
            icon_color: "41b883",
            text_color: "273849",
            bg_color: "fffefe",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "vue-dark",
        ThemePalette {
            title_color: "41b883",
            icon_color: "41b883",
            text_color: "fffefe",
            bg_color: "273849",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "shades-of-purple",
        ThemePalette {
            title_color: "fad000",
            icon_color: "b362ff",
            text_color: "a599e9",
            bg_color: "2d2b55",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "nightowl",
        ThemePalette {
            title_color: "c792ea",
            icon_color: "ffeb95",
            text_color: "7fdbca",
            bg_color: "011627",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "buefy",
        ThemePalette {
            title_color: "7957d5",
            icon_color: "ff3860",
            text_color: "363636",
            bg_color: "ffffff",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "blue-green",
        ThemePalette {
            title_color: "2f97c1",
            icon_color: "f5b700",
            text_color: "0cf574",
            bg_color: "040f0f",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "algolia",
        ThemePalette {
            title_color: "00AEFF",
            icon_color: "2DDE98",
            text_color: "FFFFFF",
            bg_color: "050F2C",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "great-gatsby",
        ThemePalette {
            title_color: "ffa726",
            icon_color: "ffb74d",
            text_color: "ffd95b",
            bg_color: "000000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "darcula",
        ThemePalette {
            title_color: "BA5F17",
            icon_color: "84628F",
            text_color: "BEBEBE",
            bg_color: "242424",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "bear",
        ThemePalette {
            title_color: "e03c8a",
            icon_color: "00AEFF",
            text_color: "bcb28d",
            bg_color: "1f2023",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "solarized-dark",
        ThemePalette {
            title_color: "268bd2",
            icon_color: "b58900",
            text_color: "859900",
            bg_color: "002b36",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "solarized-light",
        ThemePalette {
            title_color: "268bd2",
            icon_color: "b58900",
            text_color: "859900",
            bg_color: "fdf6e3",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "chartreuse-dark",
        ThemePalette {
            title_color: "7fff00",
            icon_color: "00AEFF",
            text_color: "fff",
            bg_color: "000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "nord",
        ThemePalette {
            title_color: "81a1c1",
            icon_color: "88c0d0",
            text_color: "d8dee9",
            bg_color: "2e3440",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "gotham",
        ThemePalette {
            title_color: "2aa889",
            icon_color: "599cab",
            text_color: "99d1ce",
            bg_color: "0c1014",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "material-palenight",
        ThemePalette {
            title_color: "c792ea",
            icon_color: "89ddff",
            text_color: "a6accd",
            bg_color: "292d3e",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "graywhite",
        ThemePalette {
            title_color: "24292e",
            icon_color: "24292e",
            text_color: "24292e",
            bg_color: "ffffff",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "vision-friendly-dark",
        ThemePalette {
            title_color: "ffb000",
            icon_color: "785ef0",
            text_color: "ffffff",
            bg_color: "000000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "ayu-mirage",
        ThemePalette {
            title_color: "f4cd7c",
            icon_color: "73d0ff",
            text_color: "c7c8c2",
            bg_color: "1f2430",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "midnight-purple",
        ThemePalette {
            title_color: "9745f5",
            icon_color: "9f4bff",
            text_color: "ffffff",
            bg_color: "000000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "calm",
        ThemePalette {
            title_color: "e07a5f",
            icon_color: "edae49",
            text_color: "ebcfb2",
            bg_color: "373f51",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "flag-india",
        ThemePalette {
            title_color: "ff8f1c",
            icon_color: "250E62",
            text_color: "509E2F",
            bg_color: "ffffff",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "omni",
        ThemePalette {
            title_color: "FF79C6",
            icon_color: "e7de79",
            text_color: "E1E1E6",
            bg_color: "191622",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "react",
        ThemePalette {
            title_color: "61dafb",
            icon_color: "61dafb",
            text_color: "ffffff",
            bg_color: "20232a",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "jolly",
        ThemePalette {
            title_color: "ff64da",
            icon_color: "a960ff",
            text_color: "ffffff",
            bg_color: "291B3E",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "maroongold",
        ThemePalette {
            title_color: "F7EF8A",
            icon_color: "F7EF8A",
            text_color: "E0AA3E",
            bg_color: "260000",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "yeblu",
        ThemePalette {
            title_color: "ffff00",
            icon_color: "ffff00",
            text_color: "ffffff",
            bg_color: "002046",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "blueberry",
        ThemePalette {
            title_color: "82aaff",
            icon_color: "89ddff",
            text_color: "27e8a7",
            bg_color: "242938",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "slateorange",
        ThemePalette {
            title_color: "faa627",
            icon_color: "faa627",
            text_color: "ffffff",
            bg_color: "36393f",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "kacho_ga",
        ThemePalette {
            title_color: "bf4a3f",
            icon_color: "a64833",
            text_color: "d9c8a9",
            bg_color: "402b23",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "outrun",
        ThemePalette {
            title_color: "ffcc00",
            icon_color: "ff1aff",
            text_color: "8080ff",
            bg_color: "141439",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "ocean_dark",
        ThemePalette {
            title_color: "8957B2",
            icon_color: "FFFFFF",
            text_color: "92D534",
            bg_color: "151A28",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "city_lights",
        ThemePalette {
            title_color: "5D8CB3",
            icon_color: "4798FF",
            text_color: "718CA1",
            bg_color: "1D252C",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "github_dark",
        ThemePalette {
            title_color: "58A6FF",
            icon_color: "1F6FEB",
            text_color: "C3D1D9",
            bg_color: "0D1117",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "github_dark_dimmed",
        ThemePalette {
            title_color: "539bf5",
            icon_color: "539bf5",
            text_color: "ADBAC7",
            bg_color: "24292F",
            border_color: Some("373E47"),
            ring_color: None,
        },
    ),
    (
        "discord_old_blurple",
        ThemePalette {
            title_color: "7289DA",
            icon_color: "7289DA",
            text_color: "FFFFFF",
            bg_color: "2C2F33",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "aura_dark",
        ThemePalette {
            title_color: "ff7372",
            icon_color: "6cffd0",
            text_color: "dbdbdb",
            bg_color: "252334",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "panda",
        ThemePalette {
            title_color: "19f9d899",
            icon_color: "19f9d899",
            text_color: "FF75B5",
            bg_color: "31353a",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "noctis_minimus",
        ThemePalette {
            title_color: "d3b692",
            icon_color: "72b7c0",
            text_color: "c5cdd3",
            bg_color: "1b2932",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "cobalt2",
        ThemePalette {
            title_color: "ffc600",
            icon_color: "ffffff",
            text_color: "0088ff",
            bg_color: "193549",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "swift",
        ThemePalette {
            title_color: "000000",
            icon_color: "f05237",
            text_color: "000000",
            bg_color: "f7f7f7",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "aura",
        ThemePalette {
            title_color: "a277ff",
            icon_color: "ffca85",
            text_color: "61ffca",
            bg_color: "15141b",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "apprentice",
        ThemePalette {
            title_color: "ffffff",
            icon_color: "ffffaf",
            text_color: "bcbcbc",
            bg_color: "262626",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "moltack",
        ThemePalette {
            title_color: "86092C",
            icon_color: "86092C",
            text_color: "574038",
            bg_color: "F5E1C0",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "codeSTACKr",
        ThemePalette {
            title_color: "ff652f",
            icon_color: "FFE400",
            text_color: "ffffff",
            bg_color: "09131B",
            border_color: Some("0c1a25"),
            ring_color: None,
        },
    ),
    (
        "rose_pine",
        ThemePalette {
            title_color: "9ccfd8",
            icon_color: "ebbcba",
            text_color: "e0def4",
            bg_color: "191724",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "catppuccin_latte",
        ThemePalette {
            title_color: "137980",
            icon_color: "8839ef",
            text_color: "4c4f69",
            bg_color: "eff1f5",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "catppuccin_mocha",
        ThemePalette {
            title_color: "94e2d5",
            icon_color: "cba6f7",
            text_color: "cdd6f4",
            bg_color: "1e1e2e",
            border_color: None,
            ring_color: None,
        },
    ),
    (
        "date_night",
        ThemePalette {
            title_color: "DA7885",
            icon_color: "BB8470",
            text_color: "E1B2A2",
            bg_color: "170F0C",
            border_color: Some("170F0C"),
            ring_color: None,
        },
    ),
    (
        "one_dark_pro",
        ThemePalette {
            title_color: "61AFEF",
            icon_color: "C678DD",
            text_color: "E5C06E",
            bg_color: "23272E",
            border_color: Some("3B4048"),
            ring_color: None,
        },
    ),
    (
        "rose",
        ThemePalette {
            title_color: "8d192b",
            icon_color: "B71F36",
            text_color: "862931",
            bg_color: "e9d8d4",
            border_color: Some("e9d8d4"),
            ring_color: None,
        },
    ),
    (
        "holi",
        ThemePalette {
            title_color: "5FABEE",
            icon_color: "5FABEE",
            text_color: "D6E7FF",
            bg_color: "030314",
            border_color: Some("85A4C0"),
            ring_color: None,
        },
    ),
    (
        "neon",
        ThemePalette {
            title_color: "00EAD3",
            icon_color: "00EAD3",
            text_color: "FF449F",
            bg_color: "000000",
            border_color: Some("ffffff"),
            ring_color: None,
        },
    ),
    (
        "blue_navy",
        ThemePalette {
            title_color: "82AAFF",
            icon_color: "82AAFF",
            text_color: "82AAFF",
            bg_color: "000000",
            border_color: Some("ffffff"),
            ring_color: None,
        },
    ),
    (
        "calm_pink",
        ThemePalette {
            title_color: "e07a5f",
            icon_color: "ebcfb2",
            text_color: "edae49",
            bg_color: "2b2d40",
            border_color: Some("e1bc29"),
            ring_color: None,
        },
    ),
    (
        "ambient_gradient",
        ThemePalette {
            title_color: "ffffff",
            icon_color: "ffffff",
            text_color: "ffffff",
            bg_color: "35,4158d0,c850c0,ffcc70",
            border_color: None,
            ring_color: None,
        },
    ),
];

/// Returns the default theme palette (`"default"`).
pub const fn default_theme() -> ThemePalette {
    BUILTIN_THEMES[0].1
}

/// Looks up a built-in theme by exact name (case-sensitive, matching `themes[name]`).
pub fn find_theme(name: &str) -> Option<ThemePalette> {
    BUILTIN_THEMES
        .iter()
        .find(|(theme_name, _)| *theme_name == name)
        .map(|(_, palette)| *palette)
}

/// Lists all built-in theme names in source declaration order.
pub const fn theme_names() -> &'static [&'static str] {
    THEME_NAMES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_all_75_themes_in_declaration_order() {
        let names = theme_names();
        assert_eq!(
            names.len(),
            75,
            "expected exact 75 themes from themes/index.js"
        );
        assert_eq!(names[0], "default");
        assert_eq!(names[1], "default_repocard");
        assert_eq!(names[74], "ambient_gradient");

        for name in names {
            assert!(
                find_theme(name).is_some(),
                "theme `{name}` in theme_names() should be found via find_theme"
            );
        }
    }

    #[test]
    fn default_theme_matches_find_theme_default() {
        assert_eq!(find_theme("default"), Some(default_theme()));
        let def = default_theme();
        assert_eq!(def.title_color, "2f80ed");
        assert_eq!(def.icon_color, "4c71f2");
        assert_eq!(def.text_color, "434d58");
        assert_eq!(def.bg_color, "fffefe");
        assert_eq!(def.border_color, Some("e4e2e2"));
        assert_eq!(def.ring_color, None);
    }

    #[test]
    fn lookup_is_case_sensitive_and_checks_border_color_presence() {
        assert_eq!(find_theme("DEFAULT"), None);
        assert_eq!(find_theme("codestackr"), None);
        assert_eq!(find_theme(""), None);
        assert_eq!(find_theme("nonexistent"), None);

        let codestackr = find_theme("codeSTACKr").expect("codeSTACKr theme exists");
        assert_eq!(codestackr.title_color, "ff652f");
        assert_eq!(codestackr.border_color, Some("0c1a25"));

        let dark = find_theme("dark").expect("dark theme exists");
        assert_eq!(dark.border_color, None);

        let shadow_blue = find_theme("shadow_blue").expect("shadow_blue theme exists");
        assert_eq!(shadow_blue.icon_color, "004450");
        assert_eq!(shadow_blue.border_color, Some("004490"));

        let ambient = find_theme("ambient_gradient").expect("ambient_gradient theme exists");
        assert_eq!(ambient.bg_color, "35,4158d0,c850c0,ffcc70");
        assert_eq!(ambient.border_color, None);

        let panda = find_theme("panda").expect("panda theme exists");
        assert_eq!(panda.title_color, "19f9d899");
        assert_eq!(panda.icon_color, "19f9d899");
    }
}
