//! `WakaTime` card renderer (`src/cards/wakatime.js`).

use std::collections::HashSet;

use crate::assets::i18n::{TranslationKey, Translator};
use crate::assets::languages::{DEFAULT_LANGUAGE_COLOR, language_color_or_default};
use crate::cards::{CommonCardOptions, WakatimeDisplayFormat, WakatimeLayout};
use crate::error::CardError;
use crate::fetchers::wakatime::{WakatimeData, WakatimeLanguage};
use crate::fmt::{
    encode_attribute, encode_html, format_js_number, js_to_fixed, lowercase_trim,
    resolve_card_colors, sanitize_hex_color,
};
use crate::svg::{
    Card, FlexDirection, FlexLayoutArgs, ProgressNodeArgs, create_progress_node, flex_layout,
};

const DEFAULT_CARD_WIDTH: f64 = 495.0;
const MIN_CARD_WIDTH: f64 = 250.0;
const CARD_MAX_WIDTH: f64 = 2000.0;
const COMPACT_LAYOUT_MIN_WIDTH: f64 = 400.0;
const DEFAULT_LINE_HEIGHT: i64 = 25;
const PROGRESSBAR_PADDING: f64 = 130.0;
const HIDDEN_PROGRESSBAR_PADDING: f64 = 170.0;
const COMPACT_LAYOUT_PROGRESSBAR_PADDING: f64 = 25.0;
const TOTAL_TEXT_WIDTH: f64 = 275.0;

/// Options controlling [`render_wakatime_card`] (`WakaTimeOptions`).
#[derive(Debug, Clone, PartialEq)]
pub struct WakatimeCardOptions {
    /// Shared styling and localization options.
    pub common: CommonCardOptions,
    /// Hide card title header.
    pub hide_title: bool,
    /// Languages to hide (matched via `lowercase_trim`).
    pub hide: Vec<String>,
    /// Explicit card width in px (`495` default, `250` normal min, `400` compact min).
    pub card_width: Option<f64>,
    /// Vertical line height (`25` default).
    pub line_height: i64,
    /// Hide horizontal progress bars in normal layout.
    pub hide_progress: bool,
    /// Custom title override.
    pub custom_title: Option<String>,
    /// Visual layout (`Normal` or `Compact`).
    pub layout: WakatimeLayout,
    /// Maximum number of languages to display (`None` defaults to `stats.languages.len()`).
    pub langs_count: Option<i64>,
    /// Value format (`Time` or `Percent`).
    pub display_format: WakatimeDisplayFormat,
    /// Disable CSS animations.
    pub disable_animations: bool,
}

impl Default for WakatimeCardOptions {
    fn default() -> Self {
        Self {
            common: CommonCardOptions::default(),
            hide_title: false,
            hide: Vec::new(),
            card_width: None,
            line_height: DEFAULT_LINE_HEIGHT,
            hide_progress: false,
            custom_title: None,
            layout: WakatimeLayout::Normal,
            langs_count: None,
            display_format: WakatimeDisplayFormat::Time,
            disable_animations: false,
        }
    }
}

fn no_coding_activity_node(color: &str, text: &str) -> String {
    format!("\n    <text x=\"25\" y=\"11\" class=\"stat bold\" fill=\"{color}\">{text}</text>\n  ")
}

fn format_language_value(display_format: WakatimeDisplayFormat, lang: &WakatimeLanguage) -> String {
    match display_format {
        WakatimeDisplayFormat::Percent => format!("{} %", js_to_fixed(lang.percent, 2)),
        WakatimeDisplayFormat::Time => lang.text.clone(),
    }
}

fn create_compact_lang_node(
    lang: &WakatimeLanguage,
    x: f64,
    y: f64,
    display_format: WakatimeDisplayFormat,
) -> String {
    let color = sanitize_hex_color(
        language_color_or_default(&lang.name),
        DEFAULT_LANGUAGE_COLOR,
    );
    let name = encode_html(&lang.name);
    let value = encode_html(&format_language_value(display_format, lang));
    let x_str = format_js_number(x);
    let y_str = format_js_number(y);

    format!(
        "\n    <g transform=\"translate({x_str}, {y_str})\">\n      <circle cx=\"5\" cy=\"6\" r=\"5\" fill=\"{color}\" />\n      <text data-testid=\"lang-name\" x=\"15\" y=\"10\" class='lang-name'>\n        {name} - {value}\n      </text>\n    </g>\n  "
    )
}

fn create_language_text_node(
    langs: &[WakatimeLanguage],
    y: f64,
    display_format: WakatimeDisplayFormat,
    card_width: f64,
) -> Vec<String> {
    const LEFT_X: f64 = 25.0;
    const RIGHT_X_BASE: f64 = 230.0;
    let right_offset = (card_width - DEFAULT_CARD_WIDTH) / 2.0;
    let right_x = RIGHT_X_BASE + right_offset;

    langs
        .iter()
        .enumerate()
        .map(|(index, lang)| {
            let is_left = index % 2 == 0;
            let row = f64::from(u32::try_from(index / 2).unwrap_or(u32::MAX));
            let line_h = f64::from(i32::try_from(DEFAULT_LINE_HEIGHT).unwrap_or(25));
            create_compact_lang_node(
                lang,
                if is_left { LEFT_X } else { right_x },
                y + line_h * row,
                display_format,
            )
        })
        .collect()
}

struct TextNodeArgs<'a> {
    id: &'a str,
    label: &'a str,
    value: &'a str,
    index: usize,
    percent: f64,
    hide_progress: bool,
    progress_bar_color: &'a str,
    progress_bar_background_color: &'a str,
    progress_bar_width: f64,
}

fn create_text_node(args: &TextNodeArgs<'_>) -> String {
    let stagger_delay = u64::try_from(args.index + 3).unwrap_or(u64::MAX) * 150;
    // Preserve exact JS quirk: when `hide_progress` is true, JS interpolates `cardProgress = null`
    // directly into the template literal, emitting literal `"null"`.
    let card_progress = if args.hide_progress {
        "null".to_owned()
    } else {
        create_progress_node(&ProgressNodeArgs {
            x: 110.0,
            y: 4.0,
            width: args.progress_bar_width,
            color: args.progress_bar_color,
            progress: args.percent,
            progress_bar_background_color: args.progress_bar_background_color,
            delay_ms: stagger_delay + 300,
        })
    };

    let x_pos = format_js_number(if args.hide_progress {
        HIDDEN_PROGRESSBAR_PADDING
    } else {
        PROGRESSBAR_PADDING + args.progress_bar_width
    });

    let id = encode_attribute(args.id);
    let label = encode_html(args.label);
    let value = encode_html(args.value);

    format!(
        "\n    <g class=\"stagger\" style=\"animation-delay: {stagger_delay}ms\" transform=\"translate(25, 0)\">\n      <text class=\"stat bold\" y=\"12.5\" data-testid=\"{id}\">{label}:</text>\n      <text\n        class=\"stat\"\n        x=\"{x_pos}\"\n        y=\"12.5\"\n      >{value}</text>\n      {card_progress}\n    </g>\n  "
    )
}

fn recalculate_percentages(languages: &mut [WakatimeLanguage]) {
    let total_sum: f64 = languages.iter().map(|lang| lang.percent).sum();
    let weight = js_to_fixed(100.0 / total_sum, 2)
        .parse::<f64>()
        .unwrap_or(f64::NAN);
    for lang in languages {
        lang.percent = js_to_fixed(lang.percent * weight, 2)
            .parse::<f64>()
            .unwrap_or(f64::NAN);
    }
}

fn get_styles(text_color: &str) -> String {
    format!(
        "\n    .stat {{\n      font: 600 14px 'Segoe UI', Ubuntu, \"Helvetica Neue\", Sans-Serif; fill: {text_color};\n    }}\n    @supports(-moz-appearance: auto) {{\n      /* Selector detects Firefox */\n      .stat {{ font-size:12px; }}\n    }}\n    .stagger {{\n      opacity: 0;\n      animation: fadeInAnimation 0.3s ease-in-out forwards;\n    }}\n    .not_bold {{ font-weight: 400 }}\n    .bold {{ font-weight: 700 }}\n  "
    )
}

fn normalize_card_width(value: Option<f64>, layout: WakatimeLayout) -> f64 {
    match value {
        Some(v) if !v.is_nan() => {
            let min = match layout {
                WakatimeLayout::Compact => COMPACT_LAYOUT_MIN_WIDTH,
                WakatimeLayout::Normal => MIN_CARD_WIDTH,
            };
            v.clamp(min, CARD_MAX_WIDTH)
        }
        _ => DEFAULT_CARD_WIDTH,
    }
}

/// Mirrors JS `arr.slice(0, end)` where `end` may be negative or exceed `arr.len()`.
fn slice_to_js_end(len: usize, end: i64) -> usize {
    if end >= 0 {
        usize::try_from(end).unwrap_or(usize::MAX).min(len)
    } else {
        let from_end = usize::try_from(end.unsigned_abs()).unwrap_or(usize::MAX);
        len.saturating_sub(from_end)
    }
}

fn resolve_empty_activity_text(
    stats: &WakatimeData,
    i18n: &Translator,
) -> Result<String, CardError> {
    if !stats.is_coding_activity_visible {
        i18n.t(TranslationKey::WakatimeCardNotPublic)
    } else if stats.is_other_usage_visible {
        i18n.t(TranslationKey::WakatimeCardNoCodingActivity)
    } else {
        i18n.t(TranslationKey::WakatimeCardNoCodeDetails)
    }
}

fn render_compact_layout(
    filtered_languages: &[WakatimeLanguage],
    stats: &WakatimeData,
    i18n: &Translator,
    text_color: &str,
    display_format: WakatimeDisplayFormat,
    normalized_width: f64,
) -> Result<(f64, String), CardError> {
    use std::fmt::Write as _;

    let width = normalized_width - 5.0;
    let rounded_rows = i64::try_from(filtered_languages.len().div_ceil(2)).unwrap_or(i64::MAX);
    let compact_height_i64 =
        90_i64.saturating_add(rounded_rows.saturating_mul(DEFAULT_LINE_HEIGHT));
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "card height is a small integer matching JS Number semantics"
    )]
    let height = compact_height_i64 as f64;

    let mut progress_offset = 0.0_f64;
    let mut compact_progress_bar = String::new();
    for lang in filtered_languages {
        let progress = ((width - COMPACT_LAYOUT_PROGRESSBAR_PADDING) * lang.percent) / 100.0;
        let language_color = sanitize_hex_color(
            language_color_or_default(&lang.name),
            DEFAULT_LANGUAGE_COLOR,
        );
        let offset_str = format_js_number(progress_offset);
        let progress_str = format_js_number(progress);
        let _ = write!(
            compact_progress_bar,
            "\n          <rect\n            mask=\"url(#rect-mask)\"\n            data-testid=\"lang-progress\"\n            x=\"{offset_str}\"\n            y=\"0\"\n            width=\"{progress_str}\"\n            height=\"8\"\n            fill=\"{language_color}\"\n          />\n        "
        );
        progress_offset += progress;
    }

    let body_or_empty = if filtered_languages.is_empty() {
        let text = resolve_empty_activity_text(stats, i18n)?;
        no_coding_activity_node(text_color, &text)
    } else {
        create_language_text_node(filtered_languages, 25.0, display_format, normalized_width)
            .join("")
    };

    let mask_width = format_js_number(width - 2.0 * COMPACT_LAYOUT_PROGRESSBAR_PADDING);
    let pad = format_js_number(COMPACT_LAYOUT_PROGRESSBAR_PADDING);
    let layout_svg = format!(
        "\n      <mask id=\"rect-mask\">\n      <rect x=\"{pad}\" y=\"0\" width=\"{mask_width}\" height=\"8\" fill=\"white\" rx=\"5\" />\n      </mask>\n      {compact_progress_bar}\n      {body_or_empty}\n    "
    );
    Ok((height, layout_svg))
}

fn render_normal_layout(
    filtered_languages: &[WakatimeLanguage],
    stats: &WakatimeData,
    i18n: &Translator,
    colors: &crate::fmt::CardColors,
    options: &WakatimeCardOptions,
    normalized_width: f64,
) -> Result<String, CardError> {
    let items: Vec<String> = if filtered_languages.is_empty() {
        let text = resolve_empty_activity_text(stats, i18n)?;
        vec![no_coding_activity_node(&colors.text_color, &text)]
    } else {
        filtered_languages
            .iter()
            .enumerate()
            .map(|(index, lang)| {
                let value = format_language_value(options.display_format, lang);
                create_text_node(&TextNodeArgs {
                    id: &lang.name,
                    label: &lang.name,
                    value: &value,
                    index,
                    percent: lang.percent,
                    hide_progress: options.hide_progress,
                    progress_bar_color: &colors.title_color,
                    progress_bar_background_color: &colors.text_color,
                    progress_bar_width: normalized_width - TOTAL_TEXT_WIDTH,
                })
            })
            .collect()
    };

    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "line height gap fits in f64 without precision loss"
    )]
    let gap = options.line_height as f64;
    Ok(flex_layout(&FlexLayoutArgs {
        items: &items,
        gap,
        direction: FlexDirection::Column,
        sizes: &[],
    })
    .join(""))
}

/// Renders the `WakaTime` coding stats SVG card (`renderWakatimeCard`).
///
/// # Errors
/// Returns [`CardError`] when colors/theme resolution or translation lookup fails.
pub fn render_wakatime_card(
    stats: &WakatimeData,
    options: &WakatimeCardOptions,
) -> Result<String, CardError> {
    use std::fmt::Write as _;

    let normalized_width = normalize_card_width(options.card_width, options.layout);

    let mut languages: Vec<WakatimeLanguage> = if options.hide.is_empty() {
        stats.languages.clone()
    } else {
        let hidden: HashSet<String> = options.hide.iter().map(|s| lowercase_trim(s)).collect();
        stats
            .languages
            .iter()
            .filter(|lang| !hidden.contains(&lowercase_trim(&lang.name)))
            .cloned()
            .collect()
    };

    let raw_langs_count = options
        .langs_count
        .unwrap_or_else(|| i64::try_from(stats.languages.len()).unwrap_or(i64::MAX));
    let first_slice_len = slice_to_js_end(languages.len(), raw_langs_count);
    languages.truncate(first_slice_len);
    recalculate_percentages(&mut languages);

    let i18n = Translator::new(options.common.locale.as_deref());
    let lheight = options.line_height;
    // Mirrors `clampValue(langs_count, 1, langs_count)` = `Math.max(1, langs_count)`.
    let clamped_langs_count = usize::try_from(raw_langs_count.max(1)).unwrap_or(usize::MAX);

    let colors = resolve_card_colors(&options.common.colors)?;

    let filtered_languages: Vec<WakatimeLanguage> = languages
        .into_iter()
        .filter(|lang| lang.hours > 0 || lang.minutes > 0)
        .take(clamped_langs_count)
        .collect();

    let filtered_count = i64::try_from(filtered_languages.len()).unwrap_or(i64::MAX);
    let normal_height_i64 = 45_i64
        .saturating_add(filtered_count.saturating_add(1).saturating_mul(lheight))
        .max(150);
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "card height is a small integer matching JS Number semantics"
    )]
    let default_height = normal_height_i64 as f64;

    let (height, final_layout) = match options.layout {
        WakatimeLayout::Compact => render_compact_layout(
            &filtered_languages,
            stats,
            &i18n,
            &colors.text_color,
            options.display_format,
            normalized_width,
        )?,
        WakatimeLayout::Normal => (
            default_height,
            render_normal_layout(
                &filtered_languages,
                stats,
                &i18n,
                &colors,
                options,
                normalized_width,
            )?,
        ),
    };

    let mut title_text = i18n.t(TranslationKey::WakatimeCardTitle)?;
    match stats.range.as_str() {
        "last_7_days" => {
            let suffix = i18n.t(TranslationKey::WakatimeCardLast7Days)?;
            let _ = write!(title_text, " ({suffix})");
        }
        "last_year" => {
            let suffix = i18n.t(TranslationKey::WakatimeCardLastYear)?;
            let _ = write!(title_text, " ({suffix})");
        }
        _ => {}
    }

    let css_styles = get_styles(&colors.text_color);

    let mut card = Card::new(
        normalized_width,
        height,
        options.common.border_radius.as_deref(),
        colors.clone(),
        options.custom_title.as_deref(),
        &title_text,
        None,
    );

    card.animation_policy = options.common.animation_policy;
    if options.disable_animations {
        card.disable_animations();
    }
    card.set_hide_border(options.common.hide_border);
    if options.hide_title {
        card.hide_title();
    } else {
        card.show_title();
    }

    card.set_css(format!(
        "\n    {css_styles}\n    @keyframes slideInAnimation {{\n      from {{\n        width: 0;\n      }}\n      to {{\n        width: calc(100%-100px);\n      }}\n    }}\n    @keyframes growWidthAnimation {{\n      from {{\n        width: 0;\n      }}\n      to {{\n        width: 100%;\n      }}\n    }}\n    .lang-name {{ font: 400 11px 'Segoe UI', Ubuntu, Sans-Serif; fill: {} }}\n    #rect-mask rect{{\n      animation: slideInAnimation 1s ease-in-out forwards;\n    }}\n    .lang-progress{{\n      animation: growWidthAnimation 0.6s ease-in-out forwards;\n    }}\n    ",
        colors.text_color
    ));

    Ok(card.render(&format!(
        "\n    <svg x=\"0\" y=\"0\" width=\"100%\">\n      {final_layout}\n    </svg>\n  "
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AnimationPolicy;

    fn jest_wakatime_data() -> WakatimeData {
        WakatimeData {
            languages: vec![
                WakatimeLanguage {
                    digital: "0:19".to_owned(),
                    hours: 0,
                    minutes: 19,
                    name: "Other".to_owned(),
                    percent: 1.43,
                    text: "19 mins".to_owned(),
                    total_seconds: 1_170.434_361,
                },
                WakatimeLanguage {
                    digital: "0:01".to_owned(),
                    hours: 0,
                    minutes: 1,
                    name: "TypeScript".to_owned(),
                    percent: 0.1,
                    text: "1 min".to_owned(),
                    total_seconds: 83.293_809,
                },
                WakatimeLanguage {
                    digital: "0:00".to_owned(),
                    hours: 0,
                    minutes: 0,
                    name: "YAML".to_owned(),
                    percent: 0.07,
                    text: "0 secs".to_owned(),
                    total_seconds: 54.975_151,
                },
            ],
            range: "last_7_days".to_owned(),
            is_coding_activity_visible: true,
            is_other_usage_visible: true,
            username: "anuraghazra".to_owned(),
        }
    }

    fn corpus_wakatime_data() -> WakatimeData {
        WakatimeData {
            languages: vec![
                WakatimeLanguage {
                    digital: "19:40".to_owned(),
                    hours: 19,
                    minutes: 40,
                    name: "Other".to_owned(),
                    percent: 73.6,
                    text: "19 hrs 40 mins".to_owned(),
                    total_seconds: 70826.0,
                },
                WakatimeLanguage {
                    digital: "4:15".to_owned(),
                    hours: 4,
                    minutes: 15,
                    name: "TypeScript".to_owned(),
                    percent: 15.9,
                    text: "4 hrs 15 mins".to_owned(),
                    total_seconds: 15300.0,
                },
                WakatimeLanguage {
                    digital: "2:48".to_owned(),
                    hours: 2,
                    minutes: 48,
                    name: "Rust".to_owned(),
                    percent: 10.5,
                    text: "2 hrs 48 mins".to_owned(),
                    total_seconds: 10080.0,
                },
                WakatimeLanguage {
                    digital: "0:00".to_owned(),
                    hours: 0,
                    minutes: 0,
                    name: "EmptyLang".to_owned(),
                    percent: 0.0,
                    text: "0 secs".to_owned(),
                    total_seconds: 0.0,
                },
            ],
            range: "last_7_days".to_owned(),
            is_coding_activity_visible: true,
            is_other_usage_visible: true,
            username: "ffflabs".to_owned(),
        }
    }

    #[test]
    fn matches_jest_snapshot_1_verbatim() {
        let svg =
            render_wakatime_card(&jest_wakatime_data(), &WakatimeCardOptions::default()).unwrap();
        let expected = "\n      <svg\n        width=\"495\"\n        height=\"150\"\n        viewBox=\"0 0 495 150\"\n        fill=\"none\"\n        xmlns=\"http://www.w3.org/2000/svg\"\n        role=\"img\"\n        aria-labelledby=\"descId\"\n      >\n        <title id=\"titleId\"></title>\n        <desc id=\"descId\"></desc>\n        <style>\n          .header {\n            font: 600 18px 'Segoe UI', Ubuntu, Sans-Serif;\n            fill: #2f80ed;\n            animation: fadeInAnimation 0.8s ease-in-out forwards;\n          }\n          @supports(-moz-appearance: auto) {\n            /* Selector detects Firefox */\n            .header { font-size: 15.5px; }\n          }\n          \n    \n    .stat {\n      font: 600 14px 'Segoe UI', Ubuntu, \"Helvetica Neue\", Sans-Serif; fill: #434d58;\n    }\n    @supports(-moz-appearance: auto) {\n      /* Selector detects Firefox */\n      .stat { font-size:12px; }\n    }\n    .stagger {\n      opacity: 0;\n      animation: fadeInAnimation 0.3s ease-in-out forwards;\n    }\n    .not_bold { font-weight: 400 }\n    .bold { font-weight: 700 }\n  \n    @keyframes slideInAnimation {\n      from {\n        width: 0;\n      }\n      to {\n        width: calc(100%-100px);\n      }\n    }\n    @keyframes growWidthAnimation {\n      from {\n        width: 0;\n      }\n      to {\n        width: 100%;\n      }\n    }\n    .lang-name { font: 400 11px 'Segoe UI', Ubuntu, Sans-Serif; fill: #434d58 }\n    #rect-mask rect{\n      animation: slideInAnimation 1s ease-in-out forwards;\n    }\n    .lang-progress{\n      animation: growWidthAnimation 0.6s ease-in-out forwards;\n    }\n    \n\n          \n      /* Animations */\n      @keyframes scaleInAnimation {\n        from {\n          transform: translate(-5px, 5px) scale(0);\n        }\n        to {\n          transform: translate(-5px, 5px) scale(1);\n        }\n      }\n      @keyframes fadeInAnimation {\n        from {\n          opacity: 0;\n        }\n        to {\n          opacity: 1;\n        }\n      }\n    \n          \n        </style>\n\n        \n\n        <rect\n          data-testid=\"card-bg\"\n          x=\"0.5\"\n          y=\"0.5\"\n          rx=\"4.5\"\n          height=\"99%\"\n          stroke=\"#e4e2e2\"\n          width=\"494\"\n          fill=\"#fffefe\"\n          stroke-opacity=\"1\"\n        />\n\n        \n      <g\n        data-testid=\"card-title\"\n        transform=\"translate(25, 35)\"\n      >\n        <g transform=\"translate(0, 0)\">\n      <text\n        x=\"0\"\n        y=\"0\"\n        class=\"header\"\n        data-testid=\"header\"\n      >WakaTime Stats (last 7 days)</text>\n    </g>\n      </g>\n    \n\n        <g\n          data-testid=\"main-card-body\"\n          transform=\"translate(0, 55)\"\n        >\n          \n    <svg x=\"0\" y=\"0\" width=\"100%\">\n      <g transform=\"translate(0, 0)\">\n    <g class=\"stagger\" style=\"animation-delay: 450ms\" transform=\"translate(25, 0)\">\n      <text class=\"stat bold\" y=\"12.5\" data-testid=\"Other\">Other:</text>\n      <text\n        class=\"stat\"\n        x=\"350\"\n        y=\"12.5\"\n      >19 mins</text>\n      \n    <svg width=\"220\" x=\"110\" y=\"4\">\n      <rect rx=\"5\" ry=\"5\" x=\"0\" y=\"0\" width=\"220\" height=\"8\" fill=\"#434d58\"></rect>\n      <svg data-testid=\"lang-progress\" width=\"89.38%\">\n        <rect\n            height=\"8\"\n            fill=\"#2f80ed\"\n            rx=\"5\" ry=\"5\" x=\"0\" y=\"0\"\n            class=\"lang-progress\"\n            style=\"animation-delay: 750ms;\"\n        />\n      </svg>\n    </svg>\n  \n    </g>\n  </g><g transform=\"translate(0, 25)\">\n    <g class=\"stagger\" style=\"animation-delay: 600ms\" transform=\"translate(25, 0)\">\n      <text class=\"stat bold\" y=\"12.5\" data-testid=\"TypeScript\">TypeScript:</text>\n      <text\n        class=\"stat\"\n        x=\"350\"\n        y=\"12.5\"\n      >1 min</text>\n      \n    <svg width=\"220\" x=\"110\" y=\"4\">\n      <rect rx=\"5\" ry=\"5\" x=\"0\" y=\"0\" width=\"220\" height=\"8\" fill=\"#434d58\"></rect>\n      <svg data-testid=\"lang-progress\" width=\"6.25%\">\n        <rect\n            height=\"8\"\n            fill=\"#2f80ed\"\n            rx=\"5\" ry=\"5\" x=\"0\" y=\"0\"\n            class=\"lang-progress\"\n            style=\"animation-delay: 900ms;\"\n        />\n      </svg>\n    </svg>\n  \n    </g>\n  </g>\n    </svg>\n  \n        </g>\n      </svg>\n    ";
        assert_eq!(svg, expected);
    }

    #[test]
    fn matches_golden_corpus_wakatime_variants() {
        // wakatime_compact_percent
        let mut compact_opts = WakatimeCardOptions {
            layout: WakatimeLayout::Compact,
            display_format: WakatimeDisplayFormat::Percent,
            ..WakatimeCardOptions::default()
        };
        compact_opts.common.colors.theme = Some("tokyonight".to_owned());
        compact_opts.common.animation_policy = AnimationPolicy::IncludeKeyframes;
        let compact_svg = render_wakatime_card(&corpus_wakatime_data(), &compact_opts).unwrap();
        assert!(compact_svg.contains("height=\"140\""));
        assert!(compact_svg.contains("width=\"342.24\""));
        assert!(compact_svg.contains("x=\"342.24\""));
        assert!(compact_svg.contains("width=\"73.935\""));
        assert!(compact_svg.contains("x=\"416.175\""));
        assert!(compact_svg.contains("width=\"48.825\""));
        assert!(compact_svg.contains("Other - 73.60 %"));
        assert!(compact_svg.contains("TypeScript - 15.90 %"));
        assert!(compact_svg.contains("Rust - 10.50 %"));

        // wakatime_hide_progress (preserves literal `null` quirk!)
        let hide_progress_opts = WakatimeCardOptions {
            hide_progress: true,
            ..WakatimeCardOptions::default()
        };
        let hide_prog_svg =
            render_wakatime_card(&corpus_wakatime_data(), &hide_progress_opts).unwrap();
        assert!(hide_prog_svg.contains(
            "x=\"170\"\n        y=\"12.5\"\n      >19 hrs 40 mins</text>\n      null\n    </g>"
        ));
    }

    #[test]
    fn hides_languages_and_recalculates_percentages_with_langs_count() {
        let hide_opts = WakatimeCardOptions {
            hide: vec!["YAML".to_owned(), "Other".to_owned()],
            ..WakatimeCardOptions::default()
        };
        let hidden_svg = render_wakatime_card(&jest_wakatime_data(), &hide_opts).unwrap();
        assert!(!hidden_svg.contains("data-testid=\"YAML\""));
        assert!(!hidden_svg.contains("data-testid=\"Other\""));
        assert!(hidden_svg.contains("data-testid=\"TypeScript\""));
        assert!(hidden_svg.contains("width=\"100%\""));

        let compact_limited = WakatimeCardOptions {
            layout: WakatimeLayout::Compact,
            langs_count: Some(2),
            ..WakatimeCardOptions::default()
        };
        let limited_svg = render_wakatime_card(&jest_wakatime_data(), &compact_limited).unwrap();
        assert!(limited_svg.contains("height=\"115\""));
        assert!(limited_svg.contains("Other - 19 mins"));
        assert!(limited_svg.contains("TypeScript - 1 min"));
    }

    #[test]
    fn renders_translations_and_empty_states_and_border_radius() {
        let mut cn_opts = WakatimeCardOptions::default();
        cn_opts.common.locale = Some("cn".to_owned());
        let empty_svg = render_wakatime_card(&WakatimeData::default(), &cn_opts).unwrap();
        assert!(empty_svg.contains(">WakaTime &#21608;&#32479;&#35745;</text>"));
        assert!(empty_svg.contains("WakaTime 用户个人资料未公开"));

        let mut no_activity_data = jest_wakatime_data();
        no_activity_data.languages.clear();
        let no_act_normal =
            render_wakatime_card(&no_activity_data, &WakatimeCardOptions::default()).unwrap();
        assert!(no_act_normal.contains("No coding activity this week"));

        let no_act_compact = render_wakatime_card(
            &no_activity_data,
            &WakatimeCardOptions {
                layout: WakatimeLayout::Compact,
                ..WakatimeCardOptions::default()
            },
        )
        .unwrap();
        assert!(no_act_compact.contains("No coding activity this week"));

        no_activity_data.is_other_usage_visible = false;
        let no_details =
            render_wakatime_card(&no_activity_data, &WakatimeCardOptions::default()).unwrap();
        assert!(no_details.contains("User doesn't publicly share detailed code statistics"));

        let mut r0 = WakatimeCardOptions::default();
        r0.common.border_radius = Some("0".to_owned());
        let svg0 = render_wakatime_card(&jest_wakatime_data(), &r0).unwrap();
        assert!(svg0.contains("rx=\"0\""));

        let svg_def =
            render_wakatime_card(&jest_wakatime_data(), &WakatimeCardOptions::default()).unwrap();
        assert!(svg_def.contains("rx=\"4.5\""));
    }

    #[test]
    fn supports_last_year_range_custom_title_hide_title_width_and_disable_animations() {
        let mut data = corpus_wakatime_data();
        data.range = "last_year".to_owned();
        let opts = WakatimeCardOptions {
            card_width: Some(100.0),
            hide_title: true,
            disable_animations: true,
            ..WakatimeCardOptions::default()
        };
        let svg = render_wakatime_card(&data, &opts).unwrap();
        assert!(svg.contains("width=\"250\""));
        assert!(svg.contains("height=\"120\""));
        assert!(!svg.contains("data-testid=\"card-title\""));
        assert!(svg.contains("animation-duration: 0s !important"));

        let custom_title_opts = WakatimeCardOptions {
            custom_title: Some("My <Waka>".to_owned()),
            ..WakatimeCardOptions::default()
        };
        let titled = render_wakatime_card(&data, &custom_title_opts).unwrap();
        assert!(titled.contains(">My &#60;Waka&#62;</text>"));

        let default_year_opts = WakatimeCardOptions::default();
        let year_titled = render_wakatime_card(&data, &default_year_opts).unwrap();
        assert!(year_titled.contains(">WakaTime Stats (last year)</text>"));

        let at_max = render_wakatime_card(
            &data,
            &WakatimeCardOptions {
                card_width: Some(2000.0),
                ..WakatimeCardOptions::default()
            },
        )
        .unwrap();
        assert!(at_max.contains("width=\"2000\""));

        let over_max = render_wakatime_card(
            &data,
            &WakatimeCardOptions {
                card_width: Some(5000.0),
                ..WakatimeCardOptions::default()
            },
        )
        .unwrap();
        assert_eq!(over_max, at_max);

        let compact_over_max = render_wakatime_card(
            &data,
            &WakatimeCardOptions {
                card_width: Some(5000.0),
                layout: WakatimeLayout::Compact,
                ..WakatimeCardOptions::default()
            },
        )
        .unwrap();
        assert!(compact_over_max.contains("width=\"2000\""));
    }

    #[test]
    fn neutralizes_malicious_wakatime_language_name_and_text() {
        let data = WakatimeData {
            languages: vec![WakatimeLanguage {
                digital: "1:00".to_owned(),
                hours: 1,
                minutes: 0,
                name: r#""/><script>alert('n')</script>"#.to_owned(),
                percent: 100.0,
                text: "</text><script>alert('t')</script>".to_owned(),
                total_seconds: 3600.0,
            }],
            range: "last_7_days".to_owned(),
            is_coding_activity_visible: true,
            is_other_usage_visible: true,
            username: "tester".to_owned(),
        };

        for layout in [WakatimeLayout::Normal, WakatimeLayout::Compact] {
            let svg = render_wakatime_card(
                &data,
                &WakatimeCardOptions {
                    layout,
                    ..WakatimeCardOptions::default()
                },
            )
            .unwrap();
            assert!(!svg.contains("<script>"), "layout {layout:?} leaked script");
            assert!(svg.contains("&#60;script&#62;"));
            if matches!(layout, WakatimeLayout::Normal) {
                assert!(svg.contains(
                    "data-testid=\"&#34;/&#62;&#60;script&#62;alert(&#39;n&#39;)&#60;/script&#62;\""
                ));
            }
        }
    }
}
