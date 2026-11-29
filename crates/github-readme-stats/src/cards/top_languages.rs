//! Top Languages card renderer (`src/cards/top-languages.js`).

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::assets::i18n::{TranslationKey, Translator};
use crate::cards::{CommonCardOptions, TopLangLayout, TopLangStatsFormat};
use crate::error::CardError;
use crate::fetchers::top_languages::{LanguageStat, TopLanguagesMap};
use crate::fmt::{
    chunk_array, clamp_value, encode_html, format_bytes, format_js_number, js_to_fixed,
    lowercase_trim, measure_text, resolve_card_colors, sanitize_hex_color,
};
use crate::svg::{
    Card, FlexDirection, FlexLayoutArgs, ProgressNodeArgs, create_progress_node, flex_layout,
};

const DEFAULT_CARD_WIDTH: f64 = 300.0;
const MIN_CARD_WIDTH: f64 = 280.0;
const CARD_MAX_WIDTH: f64 = 2000.0;
const DEFAULT_LANG_COLOR: &str = "#858585";
const CARD_PADDING: f64 = 25.0;
const COMPACT_LAYOUT_BASE_HEIGHT: f64 = 90.0;
const MAXIMUM_LANGS_COUNT: f64 = 20.0;

const NORMAL_LAYOUT_DEFAULT_LANGS_COUNT: i64 = 5;
const COMPACT_LAYOUT_DEFAULT_LANGS_COUNT: i64 = 6;
const DONUT_LAYOUT_DEFAULT_LANGS_COUNT: i64 = 5;
const PIE_LAYOUT_DEFAULT_LANGS_COUNT: i64 = 6;
const DONUT_VERTICAL_LAYOUT_DEFAULT_LANGS_COUNT: i64 = 6;

/// Options controlling [`render_top_languages`] (`TopLangOptions`).
#[derive(Debug, Clone, PartialEq)]
pub struct TopLanguagesCardOptions {
    /// Shared styling and localization options.
    pub common: CommonCardOptions,
    /// Hide card title header.
    pub hide_title: bool,
    /// Explicit card width in px (`MIN_CARD_WIDTH = 280`).
    pub card_width: Option<f64>,
    /// Languages to hide (matched via `lowercase_trim`).
    pub hide: Vec<String>,
    /// Selected visual layout.
    pub layout: TopLangLayout,
    /// Custom title override.
    pub custom_title: Option<String>,
    /// Optional override for number of languages shown (`None` uses layout default).
    pub langs_count: Option<i64>,
    /// Disable CSS animations.
    pub disable_animations: bool,
    /// Hide progress bar (switches `Normal` layout to `Compact`-like layout).
    pub hide_progress: bool,
    /// Display units (`Percentages` or `Bytes`).
    pub stats_format: TopLangStatsFormat,
}

impl Default for TopLanguagesCardOptions {
    fn default() -> Self {
        Self {
            common: CommonCardOptions::default(),
            hide_title: false,
            card_width: None,
            hide: Vec::new(),
            layout: TopLangLayout::Normal,
            custom_title: None,
            langs_count: None,
            disable_animations: false,
            hide_progress: false,
            stats_format: TopLangStatsFormat::Percentages,
        }
    }
}

/// Whether compact/normal progress bars are visible in Top Languages card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ProgressVisibility {
    /// Show progress bars.
    #[default]
    Visible,
    /// Hide progress bars (`hide_progress=true`).
    Hidden,
}

/// Trimmed language subset and summed weighted size returned by [`trim_top_languages`].
#[derive(Debug, Clone, PartialEq)]
pub struct TrimmedLanguages {
    /// Sorted, filtered, truncated languages.
    pub langs: Vec<LanguageStat>,
    /// Sum of `size` across `langs`.
    pub total_language_size: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct DonutPath {
    d: String,
    percent: f64,
}

/// Returns default language count for a given layout and progress visibility.
pub const fn default_langs_count_by_layout(
    layout: TopLangLayout,
    progress_visibility: ProgressVisibility,
) -> i64 {
    if matches!(layout, TopLangLayout::Compact)
        || matches!(progress_visibility, ProgressVisibility::Hidden)
    {
        COMPACT_LAYOUT_DEFAULT_LANGS_COUNT
    } else {
        match layout {
            TopLangLayout::Normal => NORMAL_LAYOUT_DEFAULT_LANGS_COUNT,
            TopLangLayout::Compact => COMPACT_LAYOUT_DEFAULT_LANGS_COUNT,
            TopLangLayout::Donut => DONUT_LAYOUT_DEFAULT_LANGS_COUNT,
            TopLangLayout::DonutVertical => DONUT_VERTICAL_LAYOUT_DEFAULT_LANGS_COUNT,
            TopLangLayout::Pie => PIE_LAYOUT_DEFAULT_LANGS_COUNT,
        }
    }
}

fn get_longest_lang(langs: &[LanguageStat]) -> Option<&LanguageStat> {
    let mut longest: Option<&LanguageStat> = None;
    let mut longest_utf16_len = 0_usize;
    for lang in langs {
        let len = lang.name.encode_utf16().count();
        if len > longest_utf16_len {
            longest_utf16_len = len;
            longest = Some(lang);
        }
    }
    longest
}

fn degrees_to_radians(angle_in_degrees: f64) -> f64 {
    angle_in_degrees * (std::f64::consts::PI / 180.0)
}

#[cfg(test)]
fn radians_to_degrees(angle_in_radians: f64) -> f64 {
    angle_in_radians / (std::f64::consts::PI / 180.0)
}

fn polar_to_cartesian(center_x: f64, center_y: f64, radius: f64, angle_in_degrees: f64) -> Point {
    let rads = degrees_to_radians(angle_in_degrees);
    Point {
        x: center_x + radius * rads.cos(),
        y: center_y + radius * rads.sin(),
    }
}

#[cfg(test)]
fn cartesian_to_polar(center_x: f64, center_y: f64, x: f64, y: f64) -> (f64, f64) {
    let radius = ((x - center_x).powi(2) + (y - center_y).powi(2)).sqrt();
    let mut angle_in_degrees = radians_to_degrees((y - center_y).atan2(x - center_x));
    if angle_in_degrees < 0.0 {
        angle_in_degrees += 360.0;
    }
    (radius, angle_in_degrees)
}

fn get_circle_length(radius: f64) -> f64 {
    2.0 * std::f64::consts::PI * radius
}

/// JS `Math.round(x)` equals `(x + 0.5).floor()` for non-negative values.
fn js_math_round_half_up(x: f64) -> f64 {
    (x + 0.5).floor()
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn calculate_compact_layout_height(total_langs: usize) -> f64 {
    COMPACT_LAYOUT_BASE_HEIGHT + js_math_round_half_up((total_langs as f64) / 2.0) * 25.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn calculate_normal_layout_height(total_langs: usize) -> f64 {
    45.0 + ((total_langs + 1) as f64) * 40.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn calculate_donut_layout_height(total_langs: usize) -> f64 {
    215.0 + ((total_langs as f64) - 5.0).max(0.0) * 32.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn calculate_donut_vertical_layout_height(total_langs: usize) -> f64 {
    300.0 + js_math_round_half_up((total_langs as f64) / 2.0) * 25.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn calculate_pie_layout_height(total_langs: usize) -> f64 {
    300.0 + js_math_round_half_up((total_langs as f64) / 2.0) * 25.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "total_langs is <= 20"
)]
fn donut_center_translation(total_langs: usize) -> f64 {
    -45.0 + ((total_langs as f64) - 5.0).max(0.0) * 16.0
}

/// Filters, sorts descending by `size`, and clamps to `langs_count` (`1..=20`).
pub fn trim_top_languages(
    top_langs: &TopLanguagesMap,
    langs_count: Option<i64>,
    hide: &[String],
) -> TrimmedLanguages {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "clamped into 1..=20"
    )]
    let langs_count_clamped =
        clamp_value(langs_count.map(|c| c as f64), 1.0, MAXIMUM_LANGS_COUNT) as usize;

    let langs_to_hide: HashSet<String> = hide.iter().map(|name| lowercase_trim(name)).collect();

    let mut langs: Vec<LanguageStat> = top_langs.values().cloned().collect();
    langs.sort_by(|a, b| b.size.total_cmp(&a.size));
    langs.retain(|lang| !langs_to_hide.contains(&lowercase_trim(&lang.name)));
    langs.truncate(langs_count_clamped);

    let total_language_size = langs.iter().map(|lang| lang.size).sum();

    TrimmedLanguages {
        langs,
        total_language_size,
    }
}

fn lang_color_or_default(color: Option<&str>) -> &str {
    match color {
        Some(c) => sanitize_hex_color(c, DEFAULT_LANG_COLOR),
        None => DEFAULT_LANG_COLOR,
    }
}

fn get_display_value(
    size: f64,
    percentages: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    match stats_format {
        TopLangStatsFormat::Bytes => format_bytes(size),
        TopLangStatsFormat::Percentages => Ok(format!("{}%", js_to_fixed(percentages, 2))),
    }
}

fn create_progress_text_node(
    width: f64,
    lang: &LanguageStat,
    total_size: f64,
    stats_format: TopLangStatsFormat,
    index: usize,
) -> Result<String, CardError> {
    let stagger_delay = (index + 3) * 150;
    let padding_right = 95.0;
    let progress_text_x = format_js_number(width - padding_right + 10.0);
    let progress_width = width - padding_right;

    let progress = (lang.size / total_size) * 100.0;
    let display_value = get_display_value(lang.size, progress, stats_format)?;
    let color = lang_color_or_default(lang.color.as_deref());
    let progress_node = create_progress_node(&ProgressNodeArgs {
        x: 0.0,
        y: 25.0,
        width: progress_width,
        color,
        progress,
        progress_bar_background_color: "#ddd",
        delay_ms: u64::try_from(stagger_delay + 300).unwrap_or(u64::MAX),
    });
    let name = encode_html(&lang.name);

    Ok(format!(
        "\n    <g class=\"stagger\" style=\"animation-delay: {stagger_delay}ms\">\n      <text data-testid=\"lang-name\" x=\"2\" y=\"15\" class=\"lang-name\">{name}</text>\n      <text x=\"{progress_text_x}\" y=\"34\" class=\"lang-name\">{display_value}</text>\n      {progress_node}\n    </g>\n  "
    ))
}

fn create_compact_lang_node(
    lang: &LanguageStat,
    total_size: f64,
    progress_visibility: ProgressVisibility,
    stats_format: TopLangStatsFormat,
    index: usize,
) -> Result<String, CardError> {
    let percentages = (lang.size / total_size) * 100.0;
    let display_value = get_display_value(lang.size, percentages, stats_format)?;
    let stagger_delay = (index + 3) * 150;
    let color = lang_color_or_default(lang.color.as_deref());
    let name = encode_html(&lang.name);
    let trailing = match progress_visibility {
        ProgressVisibility::Hidden => "",
        ProgressVisibility::Visible => &display_value,
    };

    Ok(format!(
        "\n    <g class=\"stagger\" style=\"animation-delay: {stagger_delay}ms\">\n      <circle cx=\"5\" cy=\"6\" r=\"5\" fill=\"{color}\" />\n      <text data-testid=\"lang-name\" x=\"15\" y=\"10\" class='lang-name'>\n        {name} {trailing}\n      </text>\n    </g>\n  "
    ))
}

fn create_language_text_node(
    langs: &[LanguageStat],
    total_size: f64,
    progress_visibility: ProgressVisibility,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "langs.len() <= 20"
    )]
    let per_chunk = (langs.len() as f64) / 2.0;
    let chunked = chunk_array(langs, per_chunk);

    let mut layouts = Vec::with_capacity(chunked.len());
    for chunk in chunked {
        let mut items = Vec::with_capacity(chunk.len());
        for (index, lang) in chunk.iter().enumerate() {
            items.push(create_compact_lang_node(
                lang,
                total_size,
                progress_visibility,
                stats_format,
                index,
            )?);
        }
        layouts.push(
            flex_layout(&FlexLayoutArgs {
                items: &items,
                gap: 25.0,
                direction: FlexDirection::Column,
                sizes: &[],
            })
            .join(""),
        );
    }

    let (longest_name, longest_size) = match get_longest_lang(langs) {
        Some(lang) => (lang.name.as_str(), lang.size),
        None => ("", 0.0),
    };
    let percent = js_to_fixed((longest_size / total_size) * 100.0, 2);
    let min_gap = 150.0;
    let max_gap = 20.0 + measure_text(&format!("{longest_name} {percent}%"), 11.0);
    let gap = if max_gap < min_gap { min_gap } else { max_gap };

    Ok(flex_layout(&FlexLayoutArgs {
        items: &layouts,
        gap,
        direction: FlexDirection::Row,
        sizes: &[],
    })
    .join(""))
}

fn create_donut_languages_node(
    langs: &[LanguageStat],
    total_size: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let mut items = Vec::with_capacity(langs.len());
    for (index, lang) in langs.iter().enumerate() {
        items.push(create_compact_lang_node(
            lang,
            total_size,
            ProgressVisibility::Visible,
            stats_format,
            index,
        )?);
    }
    Ok(flex_layout(&FlexLayoutArgs {
        items: &items,
        gap: 32.0,
        direction: FlexDirection::Column,
        sizes: &[],
    })
    .join(""))
}

fn render_normal_layout(
    langs: &[LanguageStat],
    width: f64,
    total_language_size: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let mut items = Vec::with_capacity(langs.len());
    for (index, lang) in langs.iter().enumerate() {
        items.push(create_progress_text_node(
            width,
            lang,
            total_language_size,
            stats_format,
            index,
        )?);
    }
    Ok(flex_layout(&FlexLayoutArgs {
        items: &items,
        gap: 40.0,
        direction: FlexDirection::Column,
        sizes: &[],
    })
    .join(""))
}

fn parse_js_fixed_float(value: f64, digits: usize) -> f64 {
    js_to_fixed(value, digits).parse::<f64>().unwrap_or(value)
}

fn render_compact_layout(
    langs: &[LanguageStat],
    width: f64,
    total_language_size: f64,
    progress_visibility: ProgressVisibility,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let padding_right = 50.0;
    let offset_width = width - padding_right;
    let mut progress_offset = 0.0_f64;

    let mut compact_progress_bar = String::new();
    for lang in langs {
        let percentage = parse_js_fixed_float((lang.size / total_language_size) * offset_width, 2);
        let progress = if percentage < 10.0 {
            percentage + 10.0
        } else {
            percentage
        };
        let x_str = format_js_number(progress_offset);
        let width_str = format_js_number(progress);
        let color = lang_color_or_default(lang.color.as_deref());
        let _ = write!(
            compact_progress_bar,
            "\n        <rect\n          mask=\"url(#rect-mask)\"\n          data-testid=\"lang-progress\"\n          x=\"{x_str}\"\n          y=\"0\"\n          width=\"{width_str}\"\n          height=\"8\"\n          fill=\"{color}\"\n        />\n      "
        );
        progress_offset += percentage;
    }

    let (progress_section, y_offset) = match progress_visibility {
        ProgressVisibility::Hidden => (String::new(), "0"),
        ProgressVisibility::Visible => {
            let mask_width = format_js_number(offset_width);
            (
                format!(
                    "\n      <mask id=\"rect-mask\">\n          <rect x=\"0\" y=\"0\" width=\"{mask_width}\" height=\"8\" fill=\"white\" rx=\"5\"/>\n        </mask>\n        {compact_progress_bar}\n      "
                ),
                "25",
            )
        }
    };

    let lang_text_node = create_language_text_node(
        langs,
        total_language_size,
        progress_visibility,
        stats_format,
    )?;

    Ok(format!(
        "\n  {progress_section}\n    <g transform=\"translate(0, {y_offset})\">\n      {lang_text_node}\n    </g>\n  "
    ))
}

fn render_donut_vertical_layout(
    langs: &[LanguageStat],
    total_language_size: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let radius = 80.0;
    let total_circle_length = get_circle_length(radius);
    let total_circle_length_str = format_js_number(total_circle_length);

    let mut circles = String::new();
    let mut indent = 0.0_f64;

    for (start_delay_coefficient, lang) in (1_u64..).zip(langs.iter()) {
        let percentage = (lang.size / total_language_size) * 100.0;
        let circle_length = total_circle_length * (percentage / 100.0);
        let delay = start_delay_coefficient * 100;
        let indent_str = format_js_number(indent);
        let percentage_str = format_js_number(percentage);
        let color = lang_color_or_default(lang.color.as_deref());

        let _ = write!(
            circles,
            "\n      <g class=\"stagger\" style=\"animation-delay: {delay}ms\">\n        <circle \n          cx=\"150\"\n          cy=\"100\"\n          r=\"{radius}\"\n          fill=\"transparent\"\n          stroke=\"{color}\"\n          stroke-width=\"25\"\n          stroke-dasharray=\"{total_circle_length_str}\"\n          stroke-dashoffset=\"{indent_str}\"\n          size=\"{percentage_str}\"\n          data-testid=\"lang-donut\"\n        />\n      </g>\n    "
        );

        indent += circle_length;
    }

    let card_padding = format_js_number(CARD_PADDING);
    let lang_names = create_language_text_node(
        langs,
        total_language_size,
        ProgressVisibility::Visible,
        stats_format,
    )?;

    Ok(format!(
        "\n    <svg data-testid=\"lang-items\">\n      <g transform=\"translate(0, 0)\">\n        <svg data-testid=\"donut\">\n          {circles}\n        </svg>\n      </g>\n      <g transform=\"translate(0, 220)\">\n        <svg data-testid=\"lang-names\" x=\"{card_padding}\">\n          {lang_names}\n        </svg>\n      </g>\n    </svg>\n  "
    ))
}

fn render_pie_layout(
    langs: &[LanguageStat],
    total_language_size: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let radius = 90.0;
    let center_x = 150.0;
    let center_y = 100.0;

    let mut start_angle = 0.0_f64;
    let mut paths = String::new();

    for (start_delay_coefficient, lang) in (1_u64..).zip(langs.iter()) {
        let color = lang_color_or_default(lang.color.as_deref());
        if langs.len() == 1 {
            let _ = write!(
                paths,
                "\n        <circle\n          cx=\"{center_x}\"\n          cy=\"{center_y}\"\n          r=\"{radius}\"\n          stroke=\"none\"\n          fill=\"{color}\"\n          data-testid=\"lang-pie\"\n          size=\"100\"\n        />\n      "
            );
            break;
        }

        let lang_size_part = lang.size / total_language_size;
        let percentage = lang_size_part * 100.0;
        let angle = lang_size_part * 360.0;
        let end_angle = start_angle + angle;

        let start_point = polar_to_cartesian(center_x, center_y, radius, start_angle);
        let end_point = polar_to_cartesian(center_x, center_y, radius, end_angle);
        let large_arc_flag = i32::from(angle > 180.0);
        let delay = start_delay_coefficient * 100;

        let pct_str = format_js_number(percentage);
        let sx = format_js_number(start_point.x);
        let sy = format_js_number(start_point.y);
        let ex = format_js_number(end_point.x);
        let ey = format_js_number(end_point.y);

        let _ = write!(
            paths,
            "\n      <g class=\"stagger\" style=\"animation-delay: {delay}ms\">\n        <path\n          data-testid=\"lang-pie\"\n          size=\"{pct_str}\"\n          d=\"M {center_x} {center_y} L {sx} {sy} A {radius} {radius} 0 {large_arc_flag} 1 {ex} {ey} Z\"\n          fill=\"{color}\"\n        />\n      </g>\n    "
        );

        start_angle = end_angle;
    }

    let card_padding = format_js_number(CARD_PADDING);
    let lang_names = create_language_text_node(
        langs,
        total_language_size,
        ProgressVisibility::Visible,
        stats_format,
    )?;

    Ok(format!(
        "\n    <svg data-testid=\"lang-items\">\n      <g transform=\"translate(0, 0)\">\n        <svg data-testid=\"pie\">\n          {paths}\n        </svg>\n      </g>\n      <g transform=\"translate(0, 220)\">\n        <svg data-testid=\"lang-names\" x=\"{card_padding}\">\n          {lang_names}\n        </svg>\n      </g>\n    </svg>\n  "
    ))
}

fn create_donut_paths(cx: f64, cy: f64, radius: f64, percentages: &[f64]) -> Vec<DonutPath> {
    let mut paths = Vec::with_capacity(percentages.len());
    let mut start_angle = 0.0_f64;
    let total_percent: f64 = percentages.iter().sum();

    let cx_r_str = format_js_number(radius);

    for &p in percentages {
        let percent = parse_js_fixed_float((p / total_percent) * 100.0, 2);
        let end_angle = 3.6 * percent + start_angle;
        let start_point = polar_to_cartesian(cx, cy, radius, end_angle - 90.0);
        let end_point = polar_to_cartesian(cx, cy, radius, start_angle - 90.0);
        let large_arc = i32::from(end_angle - start_angle > 180.0);

        let sx = format_js_number(start_point.x);
        let sy = format_js_number(start_point.y);
        let ex = format_js_number(end_point.x);
        let ey = format_js_number(end_point.y);

        paths.push(DonutPath {
            percent,
            d: format!("M {sx} {sy} A {cx_r_str} {cx_r_str} 0 {large_arc} 0 {ex} {ey}"),
        });
        start_angle = end_angle;
    }

    paths
}

fn render_donut_layout(
    langs: &[LanguageStat],
    width: f64,
    total_language_size: f64,
    stats_format: TopLangStatsFormat,
) -> Result<String, CardError> {
    let center_x = width / 3.0;
    let center_y = width / 3.0;
    let radius = center_x - 60.0;
    let stroke_width = 12;

    let langs_percents: Vec<f64> = langs
        .iter()
        .map(|lang| parse_js_fixed_float((lang.size / total_language_size) * 100.0, 2))
        .collect();

    let lang_paths = create_donut_paths(center_x, center_y, radius, &langs_percents);

    let donut_paths = if langs.len() == 1 {
        let center_str = format_js_number(center_x);
        let r_str = format_js_number(radius);
        let color = lang_color_or_default(langs[0].color.as_deref());
        format!(
            "<circle cx=\"{center_str}\" cy=\"{center_str}\" r=\"{r_str}\" stroke=\"{color}\" fill=\"none\" stroke-width=\"{stroke_width}\" data-testid=\"lang-donut\" size=\"100\"/>"
        )
    } else {
        let mut out = String::new();
        for (index, section) in lang_paths.iter().enumerate() {
            let stagger_delay = (index + 3) * 100;
            let delay = stagger_delay + 300;
            let size_str = format_js_number(section.percent);
            let d = &section.d;
            let color = lang_color_or_default(langs[index].color.as_deref());
            let _ = write!(
                out,
                "\n       <g class=\"stagger\" style=\"animation-delay: {delay}ms\">\n        <path\n          data-testid=\"lang-donut\"\n          size=\"{size_str}\"\n          d=\"{d}\"\n          stroke=\"{color}\"\n          fill=\"none\"\n          stroke-width=\"{stroke_width}\">\n        </path>\n      </g>\n      "
            );
        }
        out
    };

    let width_str = format_js_number(width);
    let donut = format!("<svg width=\"{width_str}\" height=\"{width_str}\">{donut_paths}</svg>");
    let donut_langs_node = create_donut_languages_node(langs, total_language_size, stats_format)?;
    let translate_y = format_js_number(donut_center_translation(langs.len()));

    Ok(format!(
        "\n    <g transform=\"translate(0, 0)\">\n      <g transform=\"translate(0, 0)\">\n        {donut_langs_node}\n      </g>\n\n      <g transform=\"translate(125, {translate_y})\">\n        {donut}\n      </g>\n    </g>\n  "
    ))
}

fn no_languages_data_node(color: &str, text: &str, layout: TopLangLayout) -> String {
    let x = if matches!(layout, TopLangLayout::Pie | TopLangLayout::DonutVertical) {
        format_js_number(CARD_PADDING)
    } else {
        "0".to_owned()
    };
    format!("\n    <text x=\"{x}\" y=\"11\" class=\"stat bold\" fill=\"{color}\">{text}</text>\n  ")
}

fn top_langs_css(text_color: &str) -> String {
    format!(
        "\n    @keyframes slideInAnimation {{\n      from {{\n        width: 0;\n      }}\n      to {{\n        width: calc(100%-100px);\n      }}\n    }}\n    @keyframes growWidthAnimation {{\n      from {{\n        width: 0;\n      }}\n      to {{\n        width: 100%;\n      }}\n    }}\n    .stat {{\n      font: 600 14px 'Segoe UI', Ubuntu, \"Helvetica Neue\", Sans-Serif; fill: {text_color};\n    }}\n    @supports(-moz-appearance: auto) {{\n      /* Selector detects Firefox */\n      .stat {{ font-size:12px; }}\n    }}\n    .bold {{ font-weight: 700 }}\n    .lang-name {{\n      font: 400 11px \"Segoe UI\", Ubuntu, Sans-Serif;\n      fill: {text_color};\n    }}\n    .stagger {{\n      opacity: 0;\n      animation: fadeInAnimation 0.3s ease-in-out forwards;\n    }}\n    #rect-mask rect{{\n      animation: slideInAnimation 1s ease-in-out forwards;\n    }}\n    .lang-progress{{\n      animation: growWidthAnimation 0.6s ease-in-out forwards;\n    }}\n    "
    )
}

fn build_layout_body(
    langs: &[LanguageStat],
    total_language_size: f64,
    options: &TopLanguagesCardOptions,
    progress_visibility: ProgressVisibility,
    width: &mut f64,
    height: &mut f64,
) -> Result<String, CardError> {
    match options.layout {
        TopLangLayout::Pie => {
            *height = calculate_pie_layout_height(langs.len());
            render_pie_layout(langs, total_language_size, options.stats_format)
        }
        TopLangLayout::DonutVertical => {
            *height = calculate_donut_vertical_layout_height(langs.len());
            render_donut_vertical_layout(langs, total_language_size, options.stats_format)
        }
        TopLangLayout::Compact => {
            *height = calculate_compact_layout_height(langs.len())
                + if options.hide_progress { -25.0 } else { 0.0 };
            render_compact_layout(
                langs,
                *width,
                total_language_size,
                progress_visibility,
                options.stats_format,
            )
        }
        TopLangLayout::Normal | TopLangLayout::Donut if options.hide_progress => {
            *height = calculate_compact_layout_height(langs.len()) - 25.0;
            render_compact_layout(
                langs,
                *width,
                total_language_size,
                ProgressVisibility::Hidden,
                options.stats_format,
            )
        }
        TopLangLayout::Donut => {
            *height = calculate_donut_layout_height(langs.len());
            *width = (*width + 50.0).min(CARD_MAX_WIDTH);
            render_donut_layout(langs, *width, total_language_size, options.stats_format)
        }
        TopLangLayout::Normal => {
            render_normal_layout(langs, *width, total_language_size, options.stats_format)
        }
    }
}

/// Renders the Top Languages SVG card (`renderTopLanguages`).
///
/// # Errors
/// Returns [`CardError`] when colors/theme are invalid, translation is missing,
/// or `format_bytes` fails on an out-of-range size.
pub fn render_top_languages(
    top_langs: &TopLanguagesMap,
    options: &TopLanguagesCardOptions,
) -> Result<String, CardError> {
    let i18n = Translator::new(options.common.locale.as_deref());

    let progress_visibility = if options.hide_progress {
        ProgressVisibility::Hidden
    } else {
        ProgressVisibility::Visible
    };
    let langs_count = options
        .langs_count
        .unwrap_or_else(|| default_langs_count_by_layout(options.layout, progress_visibility));

    let TrimmedLanguages {
        langs,
        total_language_size,
    } = trim_top_languages(top_langs, Some(langs_count), &options.hide);

    let mut width = match options.card_width {
        Some(cw) if cw != 0.0 && !cw.is_nan() => cw.clamp(MIN_CARD_WIDTH, CARD_MAX_WIDTH),
        _ => DEFAULT_CARD_WIDTH,
    };
    let mut height = calculate_normal_layout_height(langs.len());

    let colors = resolve_card_colors(&options.common.colors)?;

    let final_layout = if langs.is_empty() {
        height = COMPACT_LAYOUT_BASE_HEIGHT;
        no_languages_data_node(
            &colors.text_color,
            &i18n.t(TranslationKey::LangCardNoData)?,
            options.layout,
        )
    } else {
        build_layout_body(
            &langs,
            total_language_size,
            options,
            progress_visibility,
            &mut width,
            &mut height,
        )?
    };

    let text_color = colors.text_color.clone();
    let default_title = i18n.t(TranslationKey::LangCardTitle)?;
    let mut card = Card::new(
        width,
        height,
        options.common.border_radius.as_deref(),
        colors,
        options.custom_title.as_deref(),
        &default_title,
        None,
    );
    card.animation_policy = options.common.animation_policy;
    if options.disable_animations {
        card.disable_animations();
    }
    card.set_hide_border(options.common.hide_border);
    if options.hide_title {
        card.hide_title();
    }
    card.set_css(top_langs_css(&text_color));

    if matches!(
        options.layout,
        TopLangLayout::Pie | TopLangLayout::DonutVertical
    ) {
        Ok(card.render(&final_layout))
    } else {
        let card_padding = format_js_number(CARD_PADDING);
        Ok(card.render(&format!(
            "\n    <svg data-testid=\"lang-items\" x=\"{card_padding}\">\n      {final_layout}\n    </svg>\n  "
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::themes::{find_theme, theme_names};

    fn sample_langs() -> TopLanguagesMap {
        let mut map = TopLanguagesMap::new();
        map.insert(
            "HTML".to_owned(),
            LanguageStat {
                color: Some("#0f0".to_owned()),
                name: "HTML".to_owned(),
                size: 200.0,
                count: 1,
            },
        );
        map.insert(
            "javascript".to_owned(),
            LanguageStat {
                color: Some("#0ff".to_owned()),
                name: "javascript".to_owned(),
                size: 200.0,
                count: 1,
            },
        );
        map.insert(
            "css".to_owned(),
            LanguageStat {
                color: Some("#ff0".to_owned()),
                name: "css".to_owned(),
                size: 100.0,
                count: 1,
            },
        );
        map
    }

    #[test]
    fn helper_functions_match_js() {
        let map = sample_langs();
        let arr: Vec<LanguageStat> = map.values().cloned().collect();
        assert_eq!(get_longest_lang(&arr).unwrap().name, "javascript");

        assert_eq!(degrees_to_radians(0.0), 0.0);
        assert_eq!(degrees_to_radians(90.0), std::f64::consts::PI / 2.0);
        assert_eq!(degrees_to_radians(180.0), std::f64::consts::PI);
        assert_eq!(radians_to_degrees(std::f64::consts::PI), 180.0);

        let p0 = polar_to_cartesian(100.0, 100.0, 60.0, 0.0);
        assert!((p0.x - 160.0).abs() <= 1e-12);
        assert!((p0.y - 100.0).abs() <= 1e-12);

        let (r, deg) =
            cartesian_to_polar(100.0, 100.0, 142.426_406_871_192_85, 142.426_406_871_192_85);
        assert!((r - 60.0).abs() <= 1e-12);
        assert!((deg - 45.0).abs() <= 1e-12);

        assert_eq!(calculate_compact_layout_height(0), 90.0);
        assert_eq!(calculate_compact_layout_height(1), 115.0);
        assert_eq!(calculate_compact_layout_height(2), 115.0);
        assert_eq!(calculate_compact_layout_height(5), 165.0);
        assert_eq!(calculate_compact_layout_height(6), 165.0);

        assert_eq!(calculate_normal_layout_height(0), 85.0);
        assert_eq!(calculate_normal_layout_height(3), 205.0);
        assert_eq!(calculate_normal_layout_height(5), 285.0);

        assert_eq!(calculate_donut_layout_height(3), 215.0);
        assert_eq!(calculate_donut_layout_height(6), 247.0);
        assert_eq!(calculate_donut_layout_height(10), 375.0);

        assert_eq!(calculate_donut_vertical_layout_height(0), 300.0);
        assert_eq!(calculate_donut_vertical_layout_height(5), 375.0);
        assert_eq!(calculate_pie_layout_height(5), 375.0);

        assert_eq!(donut_center_translation(5), -45.0);
        assert_eq!(donut_center_translation(6), -29.0);
        assert_eq!(donut_center_translation(10), 35.0);

        assert!((get_circle_length(80.0) - 502.654_824_574_366_9).abs() <= 1e-12);
    }

    #[test]
    fn trim_and_default_langs_count_match_js() {
        let empty = TopLanguagesMap::new();
        let res_empty = trim_top_languages(&empty, None, &[]);
        assert_eq!(res_empty.langs.len(), 0);
        assert_eq!(res_empty.total_language_size, 0.0);

        let langs = sample_langs();
        let res_2 = trim_top_languages(&langs, Some(2), &[]);
        assert_eq!(res_2.langs.len(), 2);
        assert_eq!(res_2.total_language_size, 400.0);

        let res_hide = trim_top_languages(&langs, Some(5), &["javascript".to_owned()]);
        assert_eq!(res_hide.langs.len(), 2);
        assert_eq!(res_hide.langs[0].name, "HTML");
        assert_eq!(res_hide.langs[1].name, "css");
        assert_eq!(res_hide.total_language_size, 300.0);

        assert_eq!(
            default_langs_count_by_layout(TopLangLayout::Normal, ProgressVisibility::Visible),
            5
        );
        assert_eq!(
            default_langs_count_by_layout(TopLangLayout::Compact, ProgressVisibility::Visible),
            6
        );
        assert_eq!(
            default_langs_count_by_layout(TopLangLayout::Normal, ProgressVisibility::Hidden),
            6
        );
        assert_eq!(
            default_langs_count_by_layout(TopLangLayout::Donut, ProgressVisibility::Visible),
            5
        );
        assert_eq!(
            default_langs_count_by_layout(
                TopLangLayout::DonutVertical,
                ProgressVisibility::Visible
            ),
            6
        );
        assert_eq!(
            default_langs_count_by_layout(TopLangLayout::Pie, ProgressVisibility::Visible),
            6
        );
    }

    #[test]
    fn renders_normal_hide_height_width_themes_and_formats() {
        let langs = sample_langs();
        let svg = render_top_languages(&langs, &TopLanguagesCardOptions::default()).unwrap();
        assert!(svg.contains("Most Used Languages"));
        assert!(svg.contains("height=\"205\""));
        assert!(svg.contains("width=\"300\""));
        assert!(svg.contains("width=\"40%\""));
        assert!(svg.contains("width=\"20%\""));

        let min_w = render_top_languages(
            &langs,
            &TopLanguagesCardOptions {
                card_width: Some(100.0),
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(min_w.contains("width=\"280\""));

        let at_max = render_top_languages(
            &langs,
            &TopLanguagesCardOptions {
                card_width: Some(2000.0),
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(at_max.contains("width=\"2000\""));

        let over_max = render_top_languages(
            &langs,
            &TopLanguagesCardOptions {
                card_width: Some(5000.0),
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert_eq!(over_max, at_max);

        // The donut layout adds 50px for the chart; the cap must still hold afterwards.
        let donut_over_max = render_top_languages(
            &langs,
            &TopLanguagesCardOptions {
                card_width: Some(5000.0),
                layout: TopLangLayout::Donut,
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(donut_over_max.contains("width=\"2000\""));

        for theme_name in theme_names() {
            let theme = find_theme(theme_name).unwrap();
            let mut opts = TopLanguagesCardOptions::default();
            opts.common.colors.theme = Some((*theme_name).to_owned());
            let themed = render_top_languages(&langs, &opts).unwrap();
            assert!(themed.contains(&format!("fill: #{};", theme.title_color)));
            assert!(themed.contains(&format!("fill: #{};", theme.text_color)));
        }

        let compact_bytes = render_top_languages(
            &langs,
            &TopLanguagesCardOptions {
                layout: TopLangLayout::Compact,
                stats_format: TopLangStatsFormat::Bytes,
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(compact_bytes.contains("HTML 200.0 B"));
        assert!(compact_bytes.contains("javascript 200.0 B"));
        assert!(compact_bytes.contains("css 100.0 B"));

        let empty_svg =
            render_top_languages(&TopLanguagesMap::new(), &TopLanguagesCardOptions::default())
                .unwrap();
        assert!(empty_svg.contains("No languages data."));
        assert!(empty_svg.contains("height=\"90\""));

        let mut one = TopLanguagesMap::new();
        one.insert(
            "HTML".to_owned(),
            LanguageStat {
                color: Some("#0f0".to_owned()),
                name: "HTML".to_owned(),
                size: 200.0,
                count: 1,
            },
        );
        let one_donut = render_top_languages(
            &one,
            &TopLanguagesCardOptions {
                layout: TopLangLayout::Donut,
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(one_donut.contains("<circle cx=\"116.66666666666667\" cy=\"116.66666666666667\" r=\"56.66666666666667\" stroke=\"#0f0\" fill=\"none\" stroke-width=\"12\" data-testid=\"lang-donut\" size=\"100\"/>"));

        let one_pie = render_top_languages(
            &one,
            &TopLanguagesCardOptions {
                layout: TopLangLayout::Pie,
                ..TopLanguagesCardOptions::default()
            },
        )
        .unwrap();
        assert!(one_pie.contains("<circle\n          cx=\"150\"\n          cy=\"100\"\n          r=\"90\"\n          stroke=\"none\"\n          fill=\"#0f0\"\n          data-testid=\"lang-pie\"\n          size=\"100\"\n        />"));
    }

    #[test]
    fn neutralizes_malicious_language_name_and_color_across_layouts() {
        let mut langs = TopLanguagesMap::new();
        langs.insert(
            "bad".to_owned(),
            LanguageStat {
                color: Some(r##"#fff"/><script>alert(1)</script>"##.to_owned()),
                name: "<script>alert(2)</script>".to_owned(),
                size: 200.0,
                count: 1,
            },
        );
        langs.insert(
            "ok".to_owned(),
            LanguageStat {
                color: Some("#dea584".to_owned()),
                name: "Rust".to_owned(),
                size: 100.0,
                count: 1,
            },
        );

        for layout in [
            TopLangLayout::Normal,
            TopLangLayout::Compact,
            TopLangLayout::Donut,
            TopLangLayout::DonutVertical,
            TopLangLayout::Pie,
        ] {
            let svg = render_top_languages(
                &langs,
                &TopLanguagesCardOptions {
                    layout,
                    ..TopLanguagesCardOptions::default()
                },
            )
            .unwrap();
            assert!(!svg.contains("<script>"), "layout {layout:?} leaked script");
            assert!(svg.contains("&#60;script&#62;alert(2)&#60;/script&#62;"));
            assert!(svg.contains("#858585"));
        }
    }
}
