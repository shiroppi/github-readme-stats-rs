//! Pinned Repository card renderer (`src/cards/repo.js`).

use crate::assets::i18n::{TranslationKey, Translator};
use crate::assets::icons::paths;
use crate::cards::CommonCardOptions;
use crate::error::CardError;
use crate::fetchers::repo::RepositoryData;
use crate::fmt::{
    encode_html, format_js_number, k_formatter, measure_text, parse_emojis, resolve_card_colors,
    truncate_utf16_with_ellipsis, wrap_text_multiline,
};
use crate::svg::{
    Card, FlexDirection, FlexLayoutArgs, create_language_node, flex_layout, icon_with_label,
};

const ICON_SIZE: u32 = 16;
const DESCRIPTION_LINE_WIDTH: usize = 59;
const DESCRIPTION_MAX_LINES: usize = 3;
const HEADER_MAX_LENGTH: usize = 35;

/// Options controlling [`render_repo_card`] (`RepoCardOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCardOptions {
    /// Shared styling and localization options (note: default theme is `"default_repocard"`).
    pub common: CommonCardOptions,
    /// Include owner login prefix (`nameWithOwner`).
    pub show_owner: bool,
    /// Optional override for description line count (`1..=3`).
    pub description_lines_count: Option<i64>,
}

impl Default for RepoCardOptions {
    fn default() -> Self {
        let mut common = CommonCardOptions::default();
        common.colors.theme = Some("default_repocard".to_owned());
        Self {
            common,
            show_owner: false,
            description_lines_count: None,
        }
    }
}

fn get_badge_svg(label: &str, text_color: &str) -> String {
    format!(
        "\n  <g data-testid=\"badge\" class=\"badge\" transform=\"translate(320, -18)\">\n    <rect stroke=\"{text_color}\" stroke-width=\"1\" width=\"70\" height=\"20\" x=\"-12\" y=\"-14\" ry=\"10\" rx=\"10\"></rect>\n    <text\n      x=\"23\" y=\"-5\"\n      alignment-baseline=\"central\"\n      dominant-baseline=\"central\"\n      text-anchor=\"middle\"\n      fill=\"{text_color}\"\n    >\n      {label}\n    </text>\n  </g>\n"
    )
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "converting repo star/fork counts to JS f64 semantics"
)]
const fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

fn render_description_tspans(lines: &[String]) -> String {
    use std::fmt::Write as _;

    lines.iter().fold(String::new(), |mut acc, line| {
        let _ = write!(
            acc,
            "<tspan dy=\"1.2em\" x=\"25\">{}</tspan>",
            encode_html(line)
        );
        acc
    })
}

fn render_star_and_fork_count(repo: &RepositoryData, lang_name: &str, lang_color: &str) -> String {
    let svg_language = if repo.primary_language.is_some() {
        create_language_node(lang_name, lang_color)
    } else {
        String::new()
    };

    let total_stars = k_formatter(u64_to_f64(repo.star_count), None);
    let total_forks = k_formatter(u64_to_f64(repo.fork_count), None);
    let svg_stars = icon_with_label(
        paths::STAR,
        &total_stars,
        (repo.star_count == 0).then_some(0),
        "stargazers",
        ICON_SIZE,
    );
    let svg_forks = icon_with_label(
        paths::FORK,
        &total_forks,
        (repo.fork_count == 0).then_some(0),
        "forkcount",
        ICON_SIZE,
    );

    flex_layout(&FlexLayoutArgs {
        items: &[svg_language, svg_stars, svg_forks],
        gap: 25.0,
        direction: FlexDirection::Row,
        sizes: &[
            measure_text(lang_name, 12.0),
            f64::from(ICON_SIZE) + measure_text(&total_stars, 12.0),
            f64::from(ICON_SIZE) + measure_text(&total_forks, 12.0),
        ],
    })
    .join("")
}

/// Renders a pinned GitHub repository SVG card (`renderRepoCard`).
///
/// # Errors
/// Returns [`CardError`] when colors/theme or translation lookup fails.
pub fn render_repo_card(
    repo: &RepositoryData,
    options: &RepoCardOptions,
) -> Result<String, CardError> {
    let line_height = 10_usize;
    let header = if options.show_owner {
        repo.name_with_owner.as_str()
    } else {
        repo.name.as_str()
    };

    let lang_name = repo
        .primary_language
        .as_ref()
        .and_then(|l| l.name.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or("Unspecified");
    let lang_color = repo
        .primary_language
        .as_ref()
        .and_then(|l| l.color.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or("#333");

    let clamped_lines_override = options
        .description_lines_count
        .filter(|&n| n != 0)
        .map(|n| usize::try_from(n.clamp(1, 3)).unwrap_or(1));
    let description_max_lines = clamped_lines_override.unwrap_or(DESCRIPTION_MAX_LINES);

    let raw_desc = repo
        .description
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("No description provided");
    let desc = parse_emojis(raw_desc)?;
    let multi_line_description =
        wrap_text_multiline(&desc, DESCRIPTION_LINE_WIDTH, description_max_lines);
    let description_lines_count = clamped_lines_override.unwrap_or(multi_line_description.len());

    let description_svg = render_description_tspans(&multi_line_description);

    let base_height = if description_lines_count > 1 {
        120_usize
    } else {
        110_usize
    };
    let height_usize = base_height + description_lines_count * line_height;
    let height = f64::from(u32::try_from(height_usize).unwrap_or(u32::MAX));

    let i18n = Translator::new(options.common.locale.as_deref());

    let mut color_overrides = options.common.colors.clone();
    if color_overrides.theme.is_none() {
        color_overrides.theme = Some("default_repocard".to_owned());
    }
    let colors = resolve_card_colors(&color_overrides)?;
    let star_and_fork_count = render_star_and_fork_count(repo, lang_name, lang_color);

    let mut card = Card::new(
        400.0,
        height,
        options.common.border_radius.as_deref(),
        colors.clone(),
        None,
        &truncate_utf16_with_ellipsis(header, HEADER_MAX_LENGTH),
        Some(paths::CONTRIBS),
    );
    card.animation_policy = options.common.animation_policy;
    card.disable_animations();
    card.set_hide_border(options.common.hide_border);
    card.show_title();
    card.set_css(format!(
        "\n    .description {{ font: 400 13px 'Segoe UI', Ubuntu, Sans-Serif; fill: {} }}\n    .gray {{ font: 400 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: {} }}\n    .icon {{ fill: {} }}\n    .badge {{ font: 600 11px 'Segoe UI', Ubuntu, Sans-Serif; }}\n    .badge rect {{ opacity: 0.2 }}\n  ",
        colors.text_color, colors.text_color, colors.icon_color
    ));

    let badge_svg = if repo.is_template {
        get_badge_svg(
            &i18n.t(TranslationKey::RepoCardTemplate)?,
            &colors.text_color,
        )
    } else if repo.is_archived {
        get_badge_svg(
            &i18n.t(TranslationKey::RepoCardArchived)?,
            &colors.text_color,
        )
    } else {
        String::new()
    };

    let body_y = format_js_number(height - 75.0);
    Ok(card.render(&format!(
        "\n    {badge_svg}\n\n    <text class=\"description\" x=\"25\" y=\"-5\">\n      {description_svg}\n    </text>\n\n    <g transform=\"translate(30, {body_y})\">\n      {star_and_fork_count}\n    </g>\n  "
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::themes::{default_theme, find_theme, theme_names};
    use crate::config::AnimationPolicy;
    use crate::error::ErrorKind;
    use crate::fetchers::repo::RepoPrimaryLanguage;
    use crate::fmt::ColorOverrides;

    fn sample_repo() -> RepositoryData {
        RepositoryData {
            name: "convoychat".to_owned(),
            name_with_owner: "anuraghazra/convoychat".to_owned(),
            is_private: false,
            is_archived: false,
            is_template: false,
            description: Some(
                "Help us take over the world! React + TS + GraphQL Chat App".to_owned(),
            ),
            primary_language: Some(RepoPrimaryLanguage {
                color: Some("#2b7489".to_owned()),
                id: Some("MDg6TGFuZ3VhZ2UyODc=".to_owned()),
                name: Some("TypeScript".to_owned()),
            }),
            fork_count: 100,
            star_count: 38000,
        }
    }

    #[test]
    fn renders_correctly() {
        let svg = render_repo_card(&sample_repo(), &RepoCardOptions::default()).unwrap();
        assert!(svg.contains("data-testid=\"header\"\n      >convoychat</text>"));
        assert!(!svg.contains("anuraghazra"));
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">Help us take over the world! React + TS + GraphQL Chat App</tspan>"
        ));
        assert!(svg.contains("data-testid=\"stargazers\" class=\"gray\">38k</text>"));
        assert!(svg.contains("data-testid=\"forkcount\" class=\"gray\">100</text>"));
        assert!(
            svg.contains("data-testid=\"lang-name\" class=\"gray\" x=\"15\">TypeScript</text>")
        );
        assert!(
            svg.contains("data-testid=\"lang-color\" cx=\"0\" cy=\"-5\" r=\"6\" fill=\"#2b7489\"")
        );
    }

    #[test]
    fn displays_username_in_title_when_show_owner_is_true() {
        let opts = RepoCardOptions {
            show_owner: true,
            ..RepoCardOptions::default()
        };
        let svg = render_repo_card(&sample_repo(), &opts).unwrap();
        assert!(svg.contains(">anuraghazra/convoychat</text>"));
    }

    #[test]
    fn trims_header_at_35_utf16_units() {
        let mut repo = sample_repo();
        repo.name = "some-really-long-repo-name-for-test-purposes".to_owned();
        let svg = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(svg.contains(">some-really-long-repo-name-for-test...</text>"));
    }

    #[test]
    fn trims_and_wraps_description() {
        let mut repo = sample_repo();
        repo.description = Some(
            "The quick brown fox jumps over the lazy dog is an English-language pangram—a sentence that contains all of the letters of the English alphabet".to_owned(),
        );
        let svg = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">The quick brown fox jumps over the lazy dog is an</tspan>"
        ));
        assert!(svg.contains(
            "<tspan dy=\"1.2em\" x=\"25\">English-language pangram&#8212;a sentence that contains all</tspan>"
        ));

        repo.description = Some("Small text should not trim".to_owned());
        let short_svg = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(
            short_svg.contains("<tspan dy=\"1.2em\" x=\"25\">Small text should not trim</tspan>")
        );
    }

    #[test]
    fn renders_emojis_in_description() {
        let mut repo = sample_repo();
        repo.description = Some("This is a text with a :poop: poo emoji".to_owned());
        let svg = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(svg.contains("This is a text with a 💩 poo emoji"));
    }

    #[test]
    fn hides_language_when_null_and_fallbacks_when_fields_null() {
        let mut repo = sample_repo();
        repo.primary_language = None;
        let svg_none = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(!svg_none.contains("data-testid=\"primary-lang\""));

        repo.primary_language = Some(RepoPrimaryLanguage {
            color: None,
            id: None,
            name: None,
        });
        let svg_empty_fields = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(svg_empty_fields.contains("data-testid=\"primary-lang\""));
        assert!(svg_empty_fields.contains("fill=\"#333\""));
        assert!(svg_empty_fields.contains(">Unspecified</text>"));
    }

    #[test]
    fn renders_default_and_custom_colors_and_all_themes() {
        let svg = render_repo_card(&sample_repo(), &RepoCardOptions::default()).unwrap();
        assert!(svg.contains("fill: #2f80ed;"));
        assert!(svg.contains(
            ".description { font: 400 13px 'Segoe UI', Ubuntu, Sans-Serif; fill: #434d58 }"
        ));
        assert!(svg.contains(".icon { fill: #586069 }"));
        assert!(svg.contains("fill=\"#fffefe\""));

        let mut custom_opts = RepoCardOptions::default();
        custom_opts.common.colors = ColorOverrides {
            title_color: Some("5a0".to_owned()),
            icon_color: Some("1b998b".to_owned()),
            text_color: Some("9991".to_owned()),
            bg_color: Some("252525".to_owned()),
            ..ColorOverrides::default()
        };
        let custom_svg = render_repo_card(&sample_repo(), &custom_opts).unwrap();
        assert!(custom_svg.contains("fill: #5a0;"));
        assert!(custom_svg.contains("fill: #9991 }"));
        assert!(custom_svg.contains(".icon { fill: #1b998b }"));
        assert!(custom_svg.contains("fill=\"#252525\""));

        for name in theme_names() {
            let mut opts = RepoCardOptions::default();
            opts.common.colors.theme = Some((*name).to_owned());
            let themed = render_repo_card(&sample_repo(), &opts).unwrap();
            let palette = find_theme(name).unwrap();
            assert!(themed.contains(&format!("fill: #{};", palette.title_color)));
            assert!(themed.contains(&format!("fill: #{} }}", palette.text_color)));
            assert!(themed.contains(&format!(".icon {{ fill: #{} }}", palette.icon_color)));
            assert!(
                themed.contains(&format!("fill=\"#{}\"", palette.bg_color))
                    || themed.contains("fill=\"url(#gradient)\"")
            );
        }

        let mut radical_override = RepoCardOptions::default();
        radical_override.common.colors = ColorOverrides {
            title_color: Some("5a0".to_owned()),
            theme: Some("radical".to_owned()),
            ..ColorOverrides::default()
        };
        let rad_svg = render_repo_card(&sample_repo(), &radical_override).unwrap();
        let rad = find_theme("radical").unwrap();
        assert!(rad_svg.contains("fill: #5a0;"));
        assert!(rad_svg.contains(&format!("fill: #{} }}", rad.text_color)));
        assert!(rad_svg.contains(&format!(".icon {{ fill: #{} }}", rad.icon_color)));
        assert!(rad_svg.contains(&format!("fill=\"#{}\"", rad.bg_color)));

        let mut invalid_override = RepoCardOptions::default();
        invalid_override.common.colors = ColorOverrides {
            title_color: Some("invalid color".to_owned()),
            text_color: Some("invalid color".to_owned()),
            theme: Some("radical".to_owned()),
            ..ColorOverrides::default()
        };
        let inv_svg = render_repo_card(&sample_repo(), &invalid_override).unwrap();
        let def = default_theme();
        assert!(inv_svg.contains(&format!("fill: #{};", def.title_color)));
        assert!(inv_svg.contains(&format!("fill: #{} }}", def.text_color)));
        assert!(inv_svg.contains(&format!(".icon {{ fill: #{} }}", rad.icon_color)));
        assert!(inv_svg.contains(&format!("fill=\"#{}\"", rad.bg_color)));
    }

    #[test]
    fn hides_zero_star_or_fork_counts() {
        let mut repo = sample_repo();
        repo.star_count = 0;
        let svg1 = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(!svg1.contains("data-testid=\"stargazers\""));
        assert!(svg1.contains("data-testid=\"forkcount\""));

        repo.star_count = 1;
        repo.fork_count = 0;
        let svg2 = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(svg2.contains("data-testid=\"stargazers\""));
        assert!(!svg2.contains("data-testid=\"forkcount\""));

        repo.star_count = 0;
        repo.fork_count = 0;
        let svg3 = render_repo_card(&repo, &RepoCardOptions::default()).unwrap();
        assert!(!svg3.contains("data-testid=\"stargazers\""));
        assert!(!svg3.contains("data-testid=\"forkcount\""));
    }

    #[test]
    fn renders_and_translates_badges() {
        let none_svg = render_repo_card(&sample_repo(), &RepoCardOptions::default()).unwrap();
        assert!(!none_svg.contains("data-testid=\"badge\""));

        let mut archived = sample_repo();
        archived.is_archived = true;
        let archived_svg = render_repo_card(&archived, &RepoCardOptions::default()).unwrap();
        assert!(archived_svg.contains("data-testid=\"badge\""));
        assert!(archived_svg.contains("Archived"));

        let mut template = sample_repo();
        template.is_template = true;
        let template_svg = render_repo_card(&template, &RepoCardOptions::default()).unwrap();
        assert!(template_svg.contains("data-testid=\"badge\""));
        assert!(template_svg.contains("Template"));

        let mut cn_opts = RepoCardOptions::default();
        cn_opts.common.locale = Some("cn".to_owned());
        let archived_cn = render_repo_card(&archived, &cn_opts).unwrap();
        assert!(archived_cn.contains("已归档"));
        let template_cn = render_repo_card(&template, &cn_opts).unwrap();
        assert!(template_cn.contains("模板"));

        let mut bad_locale = RepoCardOptions::default();
        bad_locale.common.locale = Some("zh-cn".to_owned());
        let err = render_repo_card(&template, &bad_locale).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::TranslationNotFound);
        assert_eq!(
            err.message(),
            "'repocard.template' translation not found for locale 'zh-cn'"
        );
    }

    #[test]
    fn renders_border_radius_and_fallback_description_and_height_override() {
        let mut opts = RepoCardOptions::default();
        opts.common.border_radius = Some("0".to_owned());
        let svg0 = render_repo_card(&sample_repo(), &opts).unwrap();
        assert!(svg0.contains("rx=\"0\""));

        let svg_def = render_repo_card(&sample_repo(), &RepoCardOptions::default()).unwrap();
        assert!(svg_def.contains("rx=\"4.5\""));

        let mut no_desc = sample_repo();
        no_desc.description = None;
        no_desc.is_archived = true;
        let fallback_svg = render_repo_card(&no_desc, &RepoCardOptions::default()).unwrap();
        assert!(fallback_svg.contains("No description provided"));

        let one_line = render_repo_card(
            &sample_repo(),
            &RepoCardOptions {
                description_lines_count: Some(1),
                ..RepoCardOptions::default()
            },
        )
        .unwrap();
        assert!(one_line.contains("height=\"120\""));

        let three_lines = render_repo_card(
            &sample_repo(),
            &RepoCardOptions {
                description_lines_count: Some(3),
                ..RepoCardOptions::default()
            },
        )
        .unwrap();
        assert!(three_lines.contains("height=\"150\""));

        let mut long_repo = sample_repo();
        long_repo.description = Some(
            "A tool that will make a lot of iPhone/iPad developers' life easier. It shares your app over-the-air in a WiFi network. Bonjour is used and no configuration is needed.".to_owned(),
        );
        let long_three = render_repo_card(
            &long_repo,
            &RepoCardOptions {
                description_lines_count: Some(3),
                ..RepoCardOptions::default()
            },
        )
        .unwrap();
        assert!(long_three.contains("height=\"150\""));

        let long_one = render_repo_card(
            &long_repo,
            &RepoCardOptions {
                description_lines_count: Some(1),
                ..RepoCardOptions::default()
            },
        )
        .unwrap();
        assert!(long_one.contains("height=\"120\""));
    }

    #[test]
    fn matches_golden_corpus_repo_owner_archived_dark() {
        let mut repo = sample_repo();
        repo.is_archived = true;
        repo.description = Some(
            "Help us take over the world! React + TS + GraphQL Chat App :rocket: <cool> & fun"
                .to_owned(),
        );
        let mut opts = RepoCardOptions {
            show_owner: true,
            description_lines_count: Some(2),
            ..RepoCardOptions::default()
        };
        opts.common.colors.theme = Some("dark".to_owned());
        opts.common.animation_policy = AnimationPolicy::IncludeKeyframes;

        let svg = render_repo_card(&repo, &opts).unwrap();
        let expected = "\n      <svg\n        width=\"400\"\n        height=\"140\"\n        viewBox=\"0 0 400 140\"\n        fill=\"none\"\n        xmlns=\"http://www.w3.org/2000/svg\"\n        role=\"img\"\n        aria-labelledby=\"descId\"\n      >\n        <title id=\"titleId\"></title>\n        <desc id=\"descId\"></desc>\n        <style>\n          .header {\n            font: 600 18px 'Segoe UI', Ubuntu, Sans-Serif;\n            fill: #fff;\n            animation: fadeInAnimation 0.8s ease-in-out forwards;\n          }\n          @supports(-moz-appearance: auto) {\n            /* Selector detects Firefox */\n            .header { font-size: 15.5px; }\n          }\n          \n    .description { font: 400 13px 'Segoe UI', Ubuntu, Sans-Serif; fill: #9f9f9f }\n    .gray { font: 400 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: #9f9f9f }\n    .icon { fill: #79ff97 }\n    .badge { font: 600 11px 'Segoe UI', Ubuntu, Sans-Serif; }\n    .badge rect { opacity: 0.2 }\n  \n\n          \n      /* Animations */\n      @keyframes scaleInAnimation {\n        from {\n          transform: translate(-5px, 5px) scale(0);\n        }\n        to {\n          transform: translate(-5px, 5px) scale(1);\n        }\n      }\n      @keyframes fadeInAnimation {\n        from {\n          opacity: 0;\n        }\n        to {\n          opacity: 1;\n        }\n      }\n    \n          * { animation-duration: 0s !important; animation-delay: 0s !important; }\n        </style>\n\n        \n\n        <rect\n          data-testid=\"card-bg\"\n          x=\"0.5\"\n          y=\"0.5\"\n          rx=\"4.5\"\n          height=\"99%\"\n          stroke=\"#e4e2e2\"\n          width=\"399\"\n          fill=\"#151515\"\n          stroke-opacity=\"1\"\n        />\n\n        \n      <g\n        data-testid=\"card-title\"\n        transform=\"translate(25, 35)\"\n      >\n        <g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        x=\"0\"\n        y=\"-13\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        <path fill-rule=\"evenodd\" d=\"M2 2.5A2.5 2.5 0 014.5 0h8.75a.75.75 0 01.75.75v12.5a.75.75 0 01-.75.75h-2.5a.75.75 0 110-1.5h1.75v-2h-8a1 1 0 00-.714 1.7.75.75 0 01-1.072 1.05A2.495 2.495 0 012 11.5v-9zm10.5-1V9h-8c-.356 0-.694.074-1 .208V2.5a1 1 0 011-1h8zM5 12.25v3.25a.25.25 0 00.4.2l1.45-1.087a.25.25 0 01.3 0L8.6 15.7a.25.25 0 00.4-.2v-3.25a.25.25 0 00-.25-.25h-3.5a.25.25 0 00-.25.25z\"/>\n      </svg>\n    </g><g transform=\"translate(25, 0)\">\n      <text\n        x=\"0\"\n        y=\"0\"\n        class=\"header\"\n        data-testid=\"header\"\n      >anuraghazra/convoychat</text>\n    </g>\n      </g>\n    \n\n        <g\n          data-testid=\"main-card-body\"\n          transform=\"translate(0, 55)\"\n        >\n          \n    \n  <g data-testid=\"badge\" class=\"badge\" transform=\"translate(320, -18)\">\n    <rect stroke=\"#9f9f9f\" stroke-width=\"1\" width=\"70\" height=\"20\" x=\"-12\" y=\"-14\" ry=\"10\" rx=\"10\"></rect>\n    <text\n      x=\"23\" y=\"-5\"\n      alignment-baseline=\"central\"\n      dominant-baseline=\"central\"\n      text-anchor=\"middle\"\n      fill=\"#9f9f9f\"\n    >\n      Archived\n    </text>\n  </g>\n\n\n    <text class=\"description\" x=\"25\" y=\"-5\">\n      <tspan dy=\"1.2em\" x=\"25\">Help us take over the world! React + TS + GraphQL Chat App</tspan><tspan dy=\"1.2em\" x=\"25\">🚀 &#60;cool&#62; &#38; fun</tspan>\n    </text>\n\n    <g transform=\"translate(30, 65)\">\n      <g transform=\"translate(0, 0)\">\n    <g data-testid=\"primary-lang\">\n      <circle data-testid=\"lang-color\" cx=\"0\" cy=\"-5\" r=\"6\" fill=\"#2b7489\" />\n      <text data-testid=\"lang-name\" class=\"gray\" x=\"15\">TypeScript</text>\n    </g>\n    </g><g transform=\"translate(82.24375, 0)\"><g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        <path fill-rule=\"evenodd\" d=\"M8 .25a.75.75 0 01.673.418l1.882 3.815 4.21.612a.75.75 0 01.416 1.279l-3.046 2.97.719 4.192a.75.75 0 01-1.088.791L8 12.347l-3.766 1.98a.75.75 0 01-1.088-.79l.72-4.194L.818 6.374a.75.75 0 01.416-1.28l4.21-.611L7.327.668A.75.75 0 018 .25zm0 2.445L6.615 5.5a.75.75 0 01-.564.41l-3.097.45 2.24 2.184a.75.75 0 01.216.664l-.528 3.084 2.769-1.456a.75.75 0 01.698 0l2.77 1.456-.53-3.084a.75.75 0 01.216-.664l2.24-2.183-3.096-.45a.75.75 0 01-.564-.41L8 2.694v.001z\"/>\n      </svg>\n    </g><g transform=\"translate(20, 0)\"><text data-testid=\"stargazers\" class=\"gray\">38k</text></g></g><g transform=\"translate(142.55625, 0)\"><g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        <path fill-rule=\"evenodd\" d=\"M5 3.25a.75.75 0 11-1.5 0 .75.75 0 011.5 0zm0 2.122a2.25 2.25 0 10-1.5 0v.878A2.25 2.25 0 005.75 8.5h1.5v2.128a2.251 2.251 0 101.5 0V8.5h1.5a2.25 2.25 0 002.25-2.25v-.878a2.25 2.25 0 10-1.5 0v.878a.75.75 0 01-.75.75h-4.5A.75.75 0 015 6.25v-.878zm3.75 7.378a.75.75 0 11-1.5 0 .75.75 0 011.5 0zm3-8.75a.75.75 0 100-1.5.75.75 0 000 1.5z\"></path>\n      </svg>\n    </g><g transform=\"translate(20, 0)\"><text data-testid=\"forkcount\" class=\"gray\">100</text></g></g>\n    </g>\n  \n        </g>\n      </svg>\n    ";
        assert_eq!(svg, expected);
    }
}
