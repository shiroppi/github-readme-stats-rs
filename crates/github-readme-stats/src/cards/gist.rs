//! GitHub Gist card renderer (`src/cards/gist.js`).

use crate::assets::icons::paths;
use crate::assets::languages::language_color_or_default;
use crate::cards::CommonCardOptions;
use crate::error::CardError;
use crate::fetchers::gist::GistData;
use crate::fmt::{
    encode_html, format_js_number, k_formatter, measure_text, parse_emojis, resolve_card_colors,
    truncate_utf16_with_ellipsis, wrap_text_multiline,
};
use crate::svg::{
    Card, FlexDirection, FlexLayoutArgs, create_language_node, flex_layout, icon_with_label,
};

const ICON_SIZE: u32 = 16;
const CARD_DEFAULT_WIDTH: f64 = 400.0;

/// Maximum header length before appending `"..."` (`HEADER_MAX_LENGTH`).
pub const HEADER_MAX_LENGTH: usize = 35;

/// Options controlling [`render_gist_card`] (`GistCardOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GistCardOptions {
    /// Shared styling and localization options.
    pub common: CommonCardOptions,
    /// Include owner login prefix (`owner/filename`).
    pub show_owner: bool,
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "converting gist star/fork counts to JS f64 semantics"
)]
const fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

/// Renders a GitHub Gist SVG card (`renderGistCard`).
///
/// # Errors
/// Returns [`CardError`] when colors/theme resolution fails.
pub fn render_gist_card(gist: &GistData, options: &GistCardOptions) -> Result<String, CardError> {
    let colors = resolve_card_colors(&options.common.colors)?;

    let line_width = 59_usize;
    let lines_limit = 10_usize;
    let raw_desc = gist
        .description
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("No description provided");
    let desc = parse_emojis(raw_desc)?;
    let multi_line_description = wrap_text_multiline(&desc, line_width, lines_limit);
    let description_lines = multi_line_description.len();
    let description_svg: String = {
        use std::fmt::Write as _;

        multi_line_description
            .iter()
            .fold(String::new(), |mut acc, line| {
                let _ = write!(
                    acc,
                    "<tspan dy=\"1.2em\" x=\"25\">{}</tspan>",
                    encode_html(line)
                );
                acc
            })
    };

    let line_height = if description_lines > 3 {
        12_usize
    } else {
        10_usize
    };
    let base_height = if description_lines > 1 {
        120_usize
    } else {
        110_usize
    };
    let height_usize = base_height + description_lines * line_height;
    let height = f64::from(u32::try_from(height_usize).unwrap_or(u32::MAX));

    let total_stars = k_formatter(u64_to_f64(gist.stars_count), None);
    let total_forks = k_formatter(u64_to_f64(gist.forks_count), None);
    let svg_stars = icon_with_label(
        paths::STAR,
        &total_stars,
        (gist.stars_count == 0).then_some(0),
        "starsCount",
        ICON_SIZE,
    );
    let svg_forks = icon_with_label(
        paths::FORK,
        &total_forks,
        (gist.forks_count == 0).then_some(0),
        "forksCount",
        ICON_SIZE,
    );

    let language_name = gist
        .language
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("Unspecified");
    let language_color = language_color_or_default(language_name);

    let svg_language = create_language_node(language_name, language_color);

    let star_and_fork_count = flex_layout(&FlexLayoutArgs {
        items: &[svg_language, svg_stars, svg_forks],
        gap: 25.0,
        direction: FlexDirection::Row,
        sizes: &[
            measure_text(language_name, 12.0),
            f64::from(ICON_SIZE) + measure_text(&total_stars, 12.0),
            f64::from(ICON_SIZE) + measure_text(&total_forks, 12.0),
        ],
    })
    .join("");

    let header = if options.show_owner {
        gist.name_with_owner.as_str()
    } else {
        gist.name.as_str()
    };

    let default_title = truncate_utf16_with_ellipsis(header, HEADER_MAX_LENGTH);
    let mut card = Card::new(
        CARD_DEFAULT_WIDTH,
        height,
        options.common.border_radius.as_deref(),
        colors.clone(),
        None,
        &default_title,
        Some(paths::GIST),
    );

    card.animation_policy = options.common.animation_policy;
    card.set_css(format!(
        "\n    .description {{ font: 400 13px 'Segoe UI', Ubuntu, Sans-Serif; fill: {} }}\n    .gray {{ font: 400 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: {} }}\n    .icon {{ fill: {} }}\n  ",
        colors.text_color, colors.text_color, colors.icon_color
    ));
    card.set_hide_border(options.common.hide_border);

    let body_y = format_js_number(height - 75.0);
    Ok(card.render(&format!(
        "\n    <text class=\"description\" x=\"25\" y=\"-5\">\n        {description_svg}\n    </text>\n\n    <g transform=\"translate(30, {body_y})\">\n        {star_and_fork_count}\n    </g>\n  "
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::themes::{default_theme, find_theme, theme_names};
    use crate::config::AnimationPolicy;
    use crate::fmt::ColorOverrides;

    fn sample_gist() -> GistData {
        GistData {
            name: "test".to_owned(),
            name_with_owner: "anuraghazra/test".to_owned(),
            description: Some("Small test repository with different Python programs.".to_owned()),
            language: Some("Python".to_owned()),
            stars_count: 163,
            forks_count: 19,
        }
    }

    #[test]
    fn renders_correctly() {
        let svg = render_gist_card(&sample_gist(), &GistCardOptions::default()).unwrap();
        assert!(svg.contains("data-testid=\"header\"\n      >test</text>"));
        assert!(!svg.contains("anuraghazra"));
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">Small test repository with different Python programs.</tspan>"
        ));
        assert!(svg.contains("data-testid=\"starsCount\" class=\"gray\">163</text>"));
        assert!(svg.contains("data-testid=\"forksCount\" class=\"gray\">19</text>"));
        assert!(svg.contains("data-testid=\"lang-name\" class=\"gray\" x=\"15\">Python</text>"));
        assert!(
            svg.contains("data-testid=\"lang-color\" cx=\"0\" cy=\"-5\" r=\"6\" fill=\"#3572A5\"")
        );
    }

    #[test]
    fn displays_username_in_title_when_show_owner_is_true() {
        let opts = GistCardOptions {
            show_owner: true,
            ..GistCardOptions::default()
        };
        let svg = render_gist_card(&sample_gist(), &opts).unwrap();
        assert!(svg.contains(">anuraghazra/test</text>"));
    }

    #[test]
    fn trims_header_if_name_is_too_long() {
        let mut gist = sample_gist();
        gist.name = "some-really-long-repo-name-for-test-purposes".to_owned();
        let svg = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(svg.contains(">some-really-long-repo-name-for-test...</text>"));
    }

    #[test]
    fn wraps_and_trims_description() {
        let mut gist = sample_gist();
        gist.description = Some(
            "The quick brown fox jumps over the lazy dog is an English-language pangram—a sentence that contains all of the letters of the English alphabet".to_owned(),
        );
        let svg = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">The quick brown fox jumps over the lazy dog is an</tspan>"
        ));
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">English-language pangram&#8212;a sentence that contains all</tspan>"
        ));

        gist.description = Some("Small text should not trim".to_owned());
        let short_svg = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(
            short_svg.contains("<tspan dy=\"1.2em\" x=\"25\">Small text should not trim</tspan>")
        );
    }

    #[test]
    fn renders_emojis_in_description() {
        let mut gist = sample_gist();
        gist.description = Some("This is a test gist description with :heart: emoji.".to_owned());
        let svg = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        // `encodeHTML` encodes U+2764 (`&#10084;`) while U+FE0F (> U+9999) stays raw, matching JS.
        assert!(svg.contains("This is a test gist description with &#10084;\u{fe0f} emoji."));
    }

    #[test]
    fn renders_custom_colors_and_all_themes() {
        let mut custom = GistCardOptions::default();
        custom.common.colors = ColorOverrides {
            title_color: Some("5a0".to_owned()),
            icon_color: Some("1b998b".to_owned()),
            text_color: Some("9991".to_owned()),
            bg_color: Some("252525".to_owned()),
            ..ColorOverrides::default()
        };
        let custom_svg = render_gist_card(&sample_gist(), &custom).unwrap();
        assert!(custom_svg.contains("fill: #5a0;"));
        assert!(custom_svg.contains("fill: #9991 }"));
        assert!(custom_svg.contains(".icon { fill: #1b998b }"));
        assert!(custom_svg.contains("fill=\"#252525\""));

        for name in theme_names() {
            let mut opts = GistCardOptions::default();
            opts.common.colors.theme = Some((*name).to_owned());
            let themed = render_gist_card(&sample_gist(), &opts).unwrap();
            let palette = find_theme(name).unwrap();
            assert!(themed.contains(&format!("fill: #{};", palette.title_color)));
            assert!(themed.contains(&format!("fill: #{} }}", palette.text_color)));
            assert!(themed.contains(&format!(".icon {{ fill: #{} }}", palette.icon_color)));
            assert!(
                themed.contains(&format!("fill=\"#{}\"", palette.bg_color))
                    || themed.contains("fill=\"url(#gradient)\"")
            );
        }

        let mut radical_override = GistCardOptions::default();
        radical_override.common.colors = ColorOverrides {
            title_color: Some("5a0".to_owned()),
            theme: Some("radical".to_owned()),
            ..ColorOverrides::default()
        };
        let rad_svg = render_gist_card(&sample_gist(), &radical_override).unwrap();
        let rad = find_theme("radical").unwrap();
        assert!(rad_svg.contains("fill: #5a0;"));
        assert!(rad_svg.contains(&format!("fill: #{} }}", rad.text_color)));
        assert!(rad_svg.contains(&format!(".icon {{ fill: #{} }}", rad.icon_color)));
        assert!(rad_svg.contains(&format!("fill=\"#{}\"", rad.bg_color)));

        let mut invalid_override = GistCardOptions::default();
        invalid_override.common.colors = ColorOverrides {
            title_color: Some("invalid color".to_owned()),
            text_color: Some("invalid color".to_owned()),
            theme: Some("radical".to_owned()),
            ..ColorOverrides::default()
        };
        let inv_svg = render_gist_card(&sample_gist(), &invalid_override).unwrap();
        let def = default_theme();
        assert!(inv_svg.contains(&format!("fill: #{};", def.title_color)));
        assert!(inv_svg.contains(&format!("fill: #{} }}", def.text_color)));
        assert!(inv_svg.contains(&format!(".icon {{ fill: #{} }}", rad.icon_color)));
        assert!(inv_svg.contains(&format!("fill=\"#{}\"", rad.bg_color)));
    }

    #[test]
    fn hides_zero_star_or_fork_counts() {
        let mut gist = sample_gist();
        gist.stars_count = 0;
        let svg1 = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(!svg1.contains("data-testid=\"starsCount\""));
        assert!(svg1.contains("data-testid=\"forksCount\""));

        gist.stars_count = 1;
        gist.forks_count = 0;
        let svg2 = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(svg2.contains("data-testid=\"starsCount\""));
        assert!(!svg2.contains("data-testid=\"forksCount\""));

        gist.stars_count = 0;
        gist.forks_count = 0;
        let svg3 = render_gist_card(&gist, &GistCardOptions::default()).unwrap();
        assert!(!svg3.contains("data-testid=\"starsCount\""));
        assert!(!svg3.contains("data-testid=\"forksCount\""));
    }

    #[test]
    fn renders_border_radius_and_fallback_description_and_line_height_threshold() {
        let mut opts = GistCardOptions::default();
        opts.common.border_radius = Some("0".to_owned());
        let svg0 = render_gist_card(&sample_gist(), &opts).unwrap();
        assert!(svg0.contains("rx=\"0\""));

        let svg_def = render_gist_card(&sample_gist(), &GistCardOptions::default()).unwrap();
        assert!(svg_def.contains("rx=\"4.5\""));

        let mut no_desc = sample_gist();
        no_desc.description = None;
        let fallback_svg = render_gist_card(&no_desc, &GistCardOptions::default()).unwrap();
        assert!(fallback_svg.contains("No description provided"));

        let mut four_line_gist = sample_gist();
        four_line_gist.description = Some(
            "One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twenty-one twenty-two twenty-three twenty-four".to_owned(),
        );
        let four_line_svg = render_gist_card(&four_line_gist, &GistCardOptions::default()).unwrap();
        assert!(four_line_svg.contains("height=\"168\""));
    }

    #[test]
    fn matches_golden_corpus_gist_default_and_null_desc() {
        let gist = GistData {
            name: "test.js".to_owned(),
            name_with_owner: "Yizzy/test.js".to_owned(),
            description: Some("Small test gist :fire: with <xml> & chars".to_owned()),
            language: Some("JavaScript".to_owned()),
            stars_count: 1200,
            forks_count: 45,
        };
        let opts = GistCardOptions {
            common: CommonCardOptions {
                animation_policy: AnimationPolicy::IncludeKeyframes,
                ..CommonCardOptions::default()
            },
            show_owner: false,
        };
        let svg = render_gist_card(&gist, &opts).unwrap();
        let expected_star = paths::STAR;
        let expected_gist = paths::GIST;
        let expected_fork = paths::FORK;
        let expected = format!(
            "\n      <svg\n        width=\"400\"\n        height=\"120\"\n        viewBox=\"0 0 400 120\"\n        fill=\"none\"\n        xmlns=\"http://www.w3.org/2000/svg\"\n        role=\"img\"\n        aria-labelledby=\"descId\"\n      >\n        <title id=\"titleId\"></title>\n        <desc id=\"descId\"></desc>\n        <style>\n          .header {{\n            font: 600 18px 'Segoe UI', Ubuntu, Sans-Serif;\n            fill: #2f80ed;\n            animation: fadeInAnimation 0.8s ease-in-out forwards;\n          }}\n          @supports(-moz-appearance: auto) {{\n            /* Selector detects Firefox */\n            .header {{ font-size: 15.5px; }}\n          }}\n          \n    .description {{ font: 400 13px 'Segoe UI', Ubuntu, Sans-Serif; fill: #434d58 }}\n    .gray {{ font: 400 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: #434d58 }}\n    .icon {{ fill: #4c71f2 }}\n  \n\n          \n      /* Animations */\n      @keyframes scaleInAnimation {{\n        from {{\n          transform: translate(-5px, 5px) scale(0);\n        }}\n        to {{\n          transform: translate(-5px, 5px) scale(1);\n        }}\n      }}\n      @keyframes fadeInAnimation {{\n        from {{\n          opacity: 0;\n        }}\n        to {{\n          opacity: 1;\n        }}\n      }}\n    \n          \n        </style>\n\n        \n\n        <rect\n          data-testid=\"card-bg\"\n          x=\"0.5\"\n          y=\"0.5\"\n          rx=\"4.5\"\n          height=\"99%\"\n          stroke=\"#e4e2e2\"\n          width=\"399\"\n          fill=\"#fffefe\"\n          stroke-opacity=\"1\"\n        />\n\n        \n      <g\n        data-testid=\"card-title\"\n        transform=\"translate(25, 35)\"\n      >\n        <g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        x=\"0\"\n        y=\"-13\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        {expected_gist}\n      </svg>\n    </g><g transform=\"translate(25, 0)\">\n      <text\n        x=\"0\"\n        y=\"0\"\n        class=\"header\"\n        data-testid=\"header\"\n      >test.js</text>\n    </g>\n      </g>\n    \n\n        <g\n          data-testid=\"main-card-body\"\n          transform=\"translate(0, 55)\"\n        >\n          \n    <text class=\"description\" x=\"25\" y=\"-5\">\n        <tspan dy=\"1.2em\" x=\"25\">Small test gist 🔥 with &#60;xml&#62; &#38; chars</tspan>\n    </text>\n\n    <g transform=\"translate(30, 45)\">\n        <g transform=\"translate(0, 0)\">\n    <g data-testid=\"primary-lang\">\n      <circle data-testid=\"lang-color\" cx=\"0\" cy=\"-5\" r=\"6\" fill=\"#f1e05a\" />\n      <text data-testid=\"lang-name\" class=\"gray\" x=\"15\">JavaScript</text>\n    </g>\n    </g><g transform=\"translate(80.93125, 0)\"><g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        {expected_star}\n      </svg>\n    </g><g transform=\"translate(20, 0)\"><text data-testid=\"starsCount\" class=\"gray\">1.2k</text></g></g><g transform=\"translate(144.5625, 0)\"><g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        {expected_fork}\n      </svg>\n    </g><g transform=\"translate(20, 0)\"><text data-testid=\"forksCount\" class=\"gray\">45</text></g></g>\n    </g>\n  \n        </g>\n      </svg>\n    "
        );
        assert_eq!(svg, expected);

        let null_gist = GistData {
            name: "test.js".to_owned(),
            name_with_owner: "Yizzy/test.js".to_owned(),
            description: None,
            language: None,
            stars_count: 1200,
            forks_count: 45,
        };
        let null_svg = render_gist_card(&null_gist, &opts).unwrap();
        assert!(null_svg.contains("<tspan dy=\"1.2em\" x=\"25\">No description provided</tspan>"));
        assert!(null_svg.contains("fill=\"#858585\""));
        assert!(null_svg.contains(">Unspecified</text>"));
        assert!(null_svg.contains("transform=\"translate(87.58749999999999, 0)\""));
        assert!(null_svg.contains("transform=\"translate(151.21875, 0)\""));
    }
}
