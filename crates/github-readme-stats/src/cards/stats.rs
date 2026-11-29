//! GitHub Stats card renderer (`src/cards/stats.js`).

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::assets::i18n::{TranslationKey, Translator, is_long_locale};
use crate::assets::icons::{paths, render_rank_icon};
use crate::cards::{CommonCardOptions, NumberFormat, RankIconStyle};
use crate::config::AnimationPolicy;
use crate::error::{CardError, ErrorKind};
use crate::fetchers::stats::StatsData;
use crate::fmt::{
    clamp_value, encode_html, format_js_number, js_to_fixed, k_formatter, measure_text,
    resolve_card_colors,
};
use crate::svg::{Card, FlexDirection, FlexLayoutArgs, flex_layout};

const CARD_MIN_WIDTH: f64 = 287.0;
const CARD_MAX_WIDTH: f64 = 1000.0;
const CARD_DEFAULT_WIDTH: f64 = 287.0;
const RANK_CARD_MIN_WIDTH: f64 = 420.0;
const RANK_CARD_DEFAULT_WIDTH: f64 = 450.0;
const RANK_ONLY_CARD_MIN_WIDTH: f64 = 290.0;
const RANK_ONLY_CARD_DEFAULT_WIDTH: f64 = 290.0;

/// Options controlling [`render_stats_card`] (`StatCardOptions`).
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the exact independent query toggles of StatCardOptions"
)]
pub struct StatsCardOptions {
    /// Shared styling and localization options.
    pub common: CommonCardOptions,
    /// Stat IDs to hide (`"stars"`, `"commits"`, `"prs"`, `"issues"`, `"contribs"`, etc.).
    pub hide: Vec<String>,
    /// Additional optional stat IDs to show (`"reviews"`, `"discussions_started"`, etc.).
    pub show: Vec<String>,
    /// Show stat icons beside labels.
    pub show_icons: bool,
    /// Hide card title header.
    pub hide_title: bool,
    /// Explicit card width in px (`None` or invalid falls back to layout default).
    pub card_width: Option<f64>,
    /// Hide the circular rank badge.
    pub hide_rank: bool,
    /// Omit `(last year)` / year suffix on commits label.
    pub include_all_commits: bool,
    /// Optional explicit commit year shown in commits label.
    pub commits_year: Option<i64>,
    /// Line spacing (`25` by default; `None` if unparseable produces `NaN` in JS — modeled as `Option<i64>`).
    pub line_height: Option<i64>,
    /// Bold stat labels and values (`true` by default).
    pub text_bold: bool,
    /// Custom title override.
    pub custom_title: Option<String>,
    /// Disable CSS animations (`* { animation-duration: 0s !important; ... }`).
    pub disable_animations: bool,
    /// Number formatting (`Short` or `Long`).
    pub number_format: NumberFormat,
    /// Decimal precision (`0..=2`) for `kFormatter` and merged PR percentage.
    pub number_precision: Option<i64>,
    /// Rank badge visual style (`Default`, `Github`, `Percentile`).
    pub rank_icon: RankIconStyle,
}

impl Default for StatsCardOptions {
    fn default() -> Self {
        Self {
            common: CommonCardOptions::default(),
            hide: Vec::new(),
            show: Vec::new(),
            show_icons: false,
            hide_title: false,
            card_width: None,
            hide_rank: false,
            include_all_commits: false,
            commits_year: None,
            line_height: Some(25),
            text_bold: true,
            custom_title: None,
            disable_animations: false,
            number_format: NumberFormat::Short,
            number_precision: None,
            rank_icon: RankIconStyle::Default,
        }
    }
}

#[derive(Debug, Clone)]
enum StatValue {
    Number(u64),
    Formatted(String),
}

impl StatValue {
    fn as_desc_string(&self) -> String {
        match self {
            Self::Number(n) => n.to_string(),
            Self::Formatted(s) => s.clone(),
        }
    }
}

struct StatMeta {
    id: &'static str,
    icon: &'static str,
    label: String,
    value: StatValue,
    unit_symbol: Option<&'static str>,
    commits_desc_parts: Option<(String, String)>,
}

struct TextNodeContext<'a> {
    options: &'a StatsCardOptions,
    shift_value_pos: f64,
    precision: Option<usize>,
}

fn clamp_precision(number_precision: Option<i64>) -> Option<usize> {
    number_precision.map(|p| {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "clamped into 0..=2"
        )]
        {
            clamp_value(Some(p as f64), 0.0, 2.0) as usize
        }
    })
}

fn create_text_node(stat: &StatMeta, index: usize, ctx: &TextNodeContext<'_>) -> String {
    let k_value = match &stat.value {
        StatValue::Formatted(s) => s.clone(),
        StatValue::Number(n) => {
            if ctx.options.number_format == NumberFormat::Long || stat.id == "prs_merged_percentage"
            {
                n.to_string()
            } else {
                #[expect(
                    clippy::as_conversions,
                    clippy::cast_precision_loss,
                    reason = "JS number is f64; GitHub stat counts fit within exact f64 range"
                )]
                k_formatter(*n as f64, ctx.precision)
            }
        }
    };

    let stagger_delay = (index + 3) * 150;
    let label_offset = if ctx.options.show_icons {
        "x=\"25\""
    } else {
        ""
    };
    let icon_svg = if ctx.options.show_icons {
        format!(
            "\n    <svg data-testid=\"icon\" class=\"icon\" viewBox=\"0 0 16 16\" version=\"1.1\" width=\"16\" height=\"16\">\n      {}\n    </svg>\n  ",
            stat.icon
        )
    } else {
        String::new()
    };
    let bold_class = if ctx.options.text_bold {
        " bold"
    } else {
        "not_bold"
    };
    let base_x = if ctx.options.show_icons { 140.0 } else { 120.0 };
    let value_x = format_js_number(base_x + ctx.shift_value_pos);
    let unit_suffix = match stat.unit_symbol {
        Some(sym) => format!(" {sym}"),
        None => String::new(),
    };
    let label = &stat.label;
    let id = stat.id;

    format!(
        "\n    <g class=\"stagger\" style=\"animation-delay: {stagger_delay}ms\" transform=\"translate(25, 0)\">\n      {icon_svg}\n      <text class=\"stat {bold_class}\" {label_offset} y=\"12.5\">{label}:</text>\n      <text\n        class=\"stat {bold_class}\"\n        x=\"{value_x}\"\n        y=\"12.5\"\n        data-testid=\"{id}\"\n      >{k_value}{unit_suffix}</text>\n    </g>\n  "
    )
}

fn calculate_circle_progress(value: f64) -> f64 {
    const RADIUS: f64 = 40.0;
    let c = std::f64::consts::PI * (RADIUS * 2.0);
    let clamped = value.clamp(0.0, 100.0);

    ((100.0 - clamped) / 100.0) * c
}

fn get_progress_animation(progress: f64) -> String {
    let from = format_js_number(calculate_circle_progress(0.0));
    let to = format_js_number(calculate_circle_progress(progress));
    format!(
        "\n    @keyframes rankAnimation {{\n      from {{\n        stroke-dashoffset: {from};\n      }}\n      to {{\n        stroke-dashoffset: {to};\n      }}\n    }}\n  "
    )
}

fn get_styles(
    text_color: &str,
    icon_color: &str,
    ring_color: &str,
    options: &StatsCardOptions,
    progress: f64,
) -> String {
    let icon_display = if options.show_icons { "block" } else { "none" };
    let rank_keyframes = match options.common.animation_policy {
        AnimationPolicy::IncludeKeyframes => get_progress_animation(progress),
        AnimationPolicy::OmitKeyframesForTest => String::new(),
    };

    format!(
        "\n    .stat {{\n      font: 600 14px 'Segoe UI', Ubuntu, \"Helvetica Neue\", Sans-Serif; fill: {text_color};\n    }}\n    @supports(-moz-appearance: auto) {{\n      /* Selector detects Firefox */\n      .stat {{ font-size:12px; }}\n    }}\n    .stagger {{\n      opacity: 0;\n      animation: fadeInAnimation 0.3s ease-in-out forwards;\n    }}\n    .rank-text {{\n      font: 800 24px 'Segoe UI', Ubuntu, Sans-Serif; fill: {text_color};\n      animation: scaleInAnimation 0.3s ease-in-out forwards;\n    }}\n    .rank-percentile-header {{\n      font-size: 14px;\n    }}\n    .rank-percentile-text {{\n      font-size: 16px;\n    }}\n    \n    .not_bold {{ font-weight: 400 }}\n    .bold {{ font-weight: 700 }}\n    .icon {{\n      fill: {icon_color};\n      display: {icon_display};\n    }}\n\n    .rank-circle-rim {{\n      stroke: {ring_color};\n      fill: none;\n      stroke-width: 6;\n      opacity: 0.2;\n    }}\n    .rank-circle {{\n      stroke: {ring_color};\n      stroke-dasharray: 250;\n      fill: none;\n      stroke-width: 6;\n      stroke-linecap: round;\n      opacity: 0.8;\n      transform-origin: -10px 8px;\n      transform: rotate(-90deg);\n      animation: rankAnimation 1s forwards ease-in-out;\n    }}\n    {rank_keyframes}\n  "
    )
}

fn get_total_commits_year_label(
    options: &StatsCardOptions,
    i18n: &Translator,
) -> Result<String, CardError> {
    if options.include_all_commits {
        Ok(String::new())
    } else if let Some(year) = options.commits_year.filter(|&y| y != 0) {
        Ok(format!(" ({year})"))
    } else {
        Ok(format!(
            " ({})",
            i18n.t(TranslationKey::WakatimeCardLastYear)?
        ))
    }
}

fn js_math_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}

fn build_stat_entries(
    stats: &StatsData,
    options: &StatsCardOptions,
    i18n: &Translator,
) -> Result<Vec<StatMeta>, CardError> {
    let mut entries = Vec::with_capacity(10);

    entries.push(StatMeta {
        id: "stars",
        icon: paths::STAR,
        label: i18n.t(TranslationKey::StatCardTotalStars)?,
        value: StatValue::Number(stats.total_stars),
        unit_symbol: None,
        commits_desc_parts: None,
    });

    let commits_base = i18n.t(TranslationKey::StatCardCommits)?;
    let commits_year_label = get_total_commits_year_label(options, i18n)?;
    let commits_label = format!("{commits_base}{commits_year_label}");
    entries.push(StatMeta {
        id: "commits",
        icon: paths::COMMITS,
        label: commits_label,
        value: StatValue::Number(stats.total_commits),
        unit_symbol: None,
        commits_desc_parts: Some((commits_base, commits_year_label)),
    });

    entries.push(StatMeta {
        id: "prs",
        icon: paths::PRS,
        label: i18n.t(TranslationKey::StatCardPrs)?,
        value: StatValue::Number(stats.total_prs),
        unit_symbol: None,
        commits_desc_parts: None,
    });

    let show_set: HashSet<&str> = options.show.iter().map(String::as_str).collect();

    if show_set.contains("prs_merged") {
        entries.push(StatMeta {
            id: "prs_merged",
            icon: paths::PRS_MERGED,
            label: i18n.t(TranslationKey::StatCardPrsMerged)?,
            value: StatValue::Number(stats.total_prs_merged),
            unit_symbol: None,
            commits_desc_parts: None,
        });
    }

    if show_set.contains("prs_merged_percentage") {
        let pct_precision = clamp_precision(options.number_precision).unwrap_or(2);
        entries.push(StatMeta {
            id: "prs_merged_percentage",
            icon: paths::PRS_MERGED_PERCENTAGE,
            label: i18n.t(TranslationKey::StatCardPrsMergedPercentage)?,
            value: StatValue::Formatted(js_to_fixed(stats.merged_prs_percentage, pct_precision)),
            unit_symbol: Some("%"),
            commits_desc_parts: None,
        });
    }

    if show_set.contains("reviews") {
        entries.push(StatMeta {
            id: "reviews",
            icon: paths::REVIEWS,
            label: i18n.t(TranslationKey::StatCardReviews)?,
            value: StatValue::Number(stats.total_reviews),
            unit_symbol: None,
            commits_desc_parts: None,
        });
    }

    entries.push(StatMeta {
        id: "issues",
        icon: paths::ISSUES,
        label: i18n.t(TranslationKey::StatCardIssues)?,
        value: StatValue::Number(stats.total_issues),
        unit_symbol: None,
        commits_desc_parts: None,
    });

    if show_set.contains("discussions_started") {
        entries.push(StatMeta {
            id: "discussions_started",
            icon: paths::DISCUSSIONS_STARTED,
            label: i18n.t(TranslationKey::StatCardDiscussionsStarted)?,
            value: StatValue::Number(stats.total_discussions_started),
            unit_symbol: None,
            commits_desc_parts: None,
        });
    }

    if show_set.contains("discussions_answered") {
        entries.push(StatMeta {
            id: "discussions_answered",
            icon: paths::DISCUSSIONS_ANSWERED,
            label: i18n.t(TranslationKey::StatCardDiscussionsAnswered)?,
            value: StatValue::Number(stats.total_discussions_answered),
            unit_symbol: None,
            commits_desc_parts: None,
        });
    }

    entries.push(StatMeta {
        id: "contribs",
        icon: paths::CONTRIBS,
        label: i18n.t(TranslationKey::StatCardContribs)?,
        value: StatValue::Number(stats.contributed_to),
        unit_symbol: None,
        commits_desc_parts: None,
    });

    Ok(entries)
}

#[derive(Debug, Clone, Copy)]
enum StatItemsPresence {
    NonEmpty,
    Empty,
}

fn calculate_rank_x_translation(
    presence: StatItemsPresence,
    width: f64,
    min_card_width: f64,
    icon_width: f64,
) -> f64 {
    match presence {
        StatItemsPresence::NonEmpty => {
            let min_x_translation = RANK_CARD_MIN_WIDTH + icon_width - 70.0;
            if width > RANK_CARD_DEFAULT_WIDTH {
                let x_max_expansion = min_x_translation + (450.0 - min_card_width) / 2.0;
                x_max_expansion + width - RANK_CARD_DEFAULT_WIDTH
            } else {
                min_x_translation + (width - min_card_width) / 2.0
            }
        }
        StatItemsPresence::Empty => width / 2.0 + 20.0 - 10.0,
    }
}

struct CardDimensions {
    width: f64,
    height: f64,
    min_card_width: f64,
    icon_width: f64,
}

fn compute_card_dimensions(
    options: &StatsCardOptions,
    stat_count: usize,
    lheight: f64,
    default_title: &str,
) -> CardDimensions {
    let has_stat_items = stat_count > 0;
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "stat item count is at most 10"
    )]
    let stat_count_plus_one = (stat_count + 1) as f64;
    let min_height = if options.hide_rank {
        0.0
    } else if has_stat_items {
        150.0
    } else {
        180.0
    };
    let height = js_math_max(45.0 + stat_count_plus_one * lheight, min_height);

    let title_for_width = match options.custom_title.as_deref() {
        Some(ct) if !ct.is_empty() => ct,
        _ => default_title,
    };
    let text_width = measure_text(title_for_width, 10.0);

    let icon_width = if options.show_icons && has_stat_items {
        17.0
    } else {
        0.0
    };
    let min_card_width = (if options.hide_rank {
        clamp_value(Some(50.0 + text_width * 2.0), CARD_MIN_WIDTH, CARD_MAX_WIDTH)
    } else if has_stat_items {
        RANK_CARD_MIN_WIDTH
    } else {
        RANK_ONLY_CARD_MIN_WIDTH
    } + icon_width)
        .min(CARD_MAX_WIDTH);

    let default_card_width = (if options.hide_rank {
        CARD_DEFAULT_WIDTH
    } else if has_stat_items {
        RANK_CARD_DEFAULT_WIDTH
    } else {
        RANK_ONLY_CARD_DEFAULT_WIDTH
    }) + icon_width;

    let width = match options.card_width {
        Some(cw) if cw != 0.0 && !cw.is_nan() => cw,
        _ => default_card_width,
    }
    .clamp(min_card_width, CARD_MAX_WIDTH);

    CardDimensions {
        width,
        height,
        min_card_width,
        icon_width,
    }
}

fn format_accessibility_desc(visible_stats: &[&StatMeta]) -> String {
    let mut labels = String::new();
    for (idx, stat) in visible_stats.iter().enumerate() {
        if idx > 0 {
            labels.push_str(", ");
        }
        let val_str = stat.value.as_desc_string();
        if let Some((base, year_label)) = &stat.commits_desc_parts {
            let _ = write!(labels, "{base} {year_label} : {val_str}");
        } else {
            let _ = write!(labels, "{}: {val_str}", stat.label);
        }
    }
    labels
}

fn render_card_frame(
    stats: &StatsData,
    options: &StatsCardOptions,
    colors: crate::fmt::CardColors,
    stat_items: &[String],
    visible_stats: &[&StatMeta],
    default_title: &str,
    lheight: f64,
) -> String {
    let presence = if stat_items.is_empty() {
        StatItemsPresence::Empty
    } else {
        StatItemsPresence::NonEmpty
    };
    let dims = compute_card_dimensions(options, stat_items.len(), lheight, default_title);
    let progress = 100.0 - stats.rank.percentile;
    let css_styles = get_styles(
        &colors.text_color,
        &colors.icon_color,
        &colors.ring_color,
        options,
        progress,
    );

    let mut card = Card::new(
        dims.width,
        dims.height,
        options.common.border_radius.as_deref(),
        colors,
        options.custom_title.as_deref(),
        default_title,
        None,
    );
    card.animation_policy = options.common.animation_policy;
    card.set_hide_border(options.common.hide_border);
    if options.hide_title {
        card.hide_title();
    }
    card.set_css(css_styles);
    if options.disable_animations {
        card.disable_animations();
    }

    let rank_circle = if options.hide_rank {
        String::new()
    } else {
        let tx = format_js_number(calculate_rank_x_translation(
            presence,
            dims.width,
            dims.min_card_width,
            dims.icon_width,
        ));
        let ty = format_js_number(dims.height / 2.0 - 50.0);
        let icon_svg = render_rank_icon(options.rank_icon, stats.rank.level, stats.rank.percentile);
        format!(
            "<g data-testid=\"rank-circle\"\n          transform=\"translate({tx}, {ty})\">\n        <circle class=\"rank-circle-rim\" cx=\"-10\" cy=\"8\" r=\"40\" />\n        <circle class=\"rank-circle\" cx=\"-10\" cy=\"8\" r=\"40\" />\n        <g class=\"rank-text\">\n          {icon_svg}\n        </g>\n      </g>"
        )
    };

    let a11y_title = format!("{}, Rank: {}", card.title, stats.rank.level);
    let a11y_desc = format_accessibility_desc(visible_stats);
    card.set_accessibility_label(a11y_title, a11y_desc);

    let flexed_items = flex_layout(&FlexLayoutArgs {
        items: stat_items,
        gap: lheight,
        direction: FlexDirection::Column,
        sizes: &[],
    })
    .join("");

    card.render(&format!(
        "\n    {rank_circle}\n    <svg x=\"0\" y=\"0\">\n      {flexed_items}\n    </svg>\n  "
    ))
}

/// Renders the GitHub user stats SVG card (`renderStatsCard`).
///
/// # Errors
/// Returns [`CardError`] when colors/theme are invalid, translation key/locale
/// is missing, or all stats and rank are hidden simultaneously.
pub fn render_stats_card(
    stats: &StatsData,
    options: &StatsCardOptions,
) -> Result<String, CardError> {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "JS parseInt returns Number (f64); line_height fits cleanly in f64"
    )]
    let lheight = options.line_height.map_or(f64::NAN, |v| v as f64);

    let colors = resolve_card_colors(&options.common.colors)?;

    let apostrophe = if stats.name.trim().ends_with(['s', 'S']) {
        ""
    } else {
        "s"
    };
    let encoded_name = encode_html(&stats.name);
    let i18n = Translator::with_user(options.common.locale.as_deref(), encoded_name, apostrophe);

    let all_stats = build_stat_entries(stats, options, &i18n)?;
    let hide_set: HashSet<&str> = options.hide.iter().map(String::as_str).collect();
    let visible_stats: Vec<&StatMeta> = all_stats
        .iter()
        .filter(|stat| !hide_set.contains(stat.id))
        .collect();

    if visible_stats.is_empty() && options.hide_rank {
        return Err(CardError::custom(
            ErrorKind::Render,
            "Could not render stats card.",
            Some("Either stats or rank are required.".to_owned()),
        ));
    }

    let long_locale = is_long_locale(options.common.locale.as_deref());
    let shift_value_pos = 79.01 + if long_locale { 50.0 } else { 0.0 };
    let text_ctx = TextNodeContext {
        options,
        shift_value_pos,
        precision: clamp_precision(options.number_precision),
    };

    let stat_items: Vec<String> = visible_stats
        .iter()
        .enumerate()
        .map(|(index, stat)| create_text_node(stat, index, &text_ctx))
        .collect();

    let default_title = if stat_items.is_empty() {
        i18n.t(TranslationKey::StatCardRankTitle)?
    } else {
        i18n.t(TranslationKey::StatCardTitle)?
    };

    Ok(render_card_frame(
        stats,
        options,
        colors,
        &stat_items,
        &visible_stats,
        &default_title,
        lheight,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::themes::{find_theme, theme_names};
    use crate::rank::Rank;

    fn sample_stats() -> StatsData {
        StatsData {
            name: "Anurag Hazra".to_owned(),
            total_stars: 100,
            total_commits: 200,
            total_issues: 300,
            total_prs: 400,
            total_prs_merged: 320,
            merged_prs_percentage: 80.0,
            total_reviews: 50,
            total_discussions_started: 10,
            total_discussions_answered: 50,
            contributed_to: 500,
            rank: Rank {
                level: "A+",
                percentile: 40.0,
            },
        }
    }

    #[test]
    fn renders_correctly_default() {
        let svg = render_stats_card(&sample_stats(), &StatsCardOptions::default()).unwrap();
        assert!(svg.contains("data-testid=\"header\"\n      >Anurag Hazra's GitHub Stats</text>"));
        assert!(svg.contains("height=\"195\""));
        assert!(svg.contains("data-testid=\"stars\"\n      >100</text>"));
        assert!(svg.contains("data-testid=\"commits\"\n      >200</text>"));
        assert!(svg.contains("data-testid=\"issues\"\n      >300</text>"));
        assert!(svg.contains("data-testid=\"prs\"\n      >400</text>"));
        assert!(svg.contains("data-testid=\"contribs\"\n      >500</text>"));
        assert!(svg.contains("data-testid=\"card-bg\""));
        assert!(svg.contains("data-testid=\"rank-circle\""));
        assert!(!svg.contains("data-testid=\"reviews\""));
        assert!(!svg.contains("data-testid=\"discussions_started\""));
        assert!(!svg.contains("data-testid=\"discussions_answered\""));
        assert!(!svg.contains("data-testid=\"prs_merged\""));
        assert!(!svg.contains("data-testid=\"prs_merged_percentage\""));
    }

    #[test]
    fn proper_name_apostrophe() {
        let mut s = sample_stats();
        s.name = "Anil Das".to_owned();
        let svg1 = render_stats_card(&s, &StatsCardOptions::default()).unwrap();
        assert!(svg1.contains("Anil Das' GitHub Stats"));

        s.name = "Felix".to_owned();
        let svg2 = render_stats_card(&s, &StatsCardOptions::default()).unwrap();
        assert!(svg2.contains("Felix's GitHub Stats"));

        s.name = "Chris ".to_owned();
        let svg3 = render_stats_card(&s, &StatsCardOptions::default()).unwrap();
        assert!(svg3.contains("Chris ' GitHub Stats"));
    }

    #[test]
    fn hide_individual_and_show_additional_stats() {
        let hidden = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                hide: vec!["issues".to_owned(), "prs".to_owned(), "contribs".to_owned()],
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(hidden.contains("height=\"150\""));
        assert!(hidden.contains("data-testid=\"stars\""));
        assert!(hidden.contains("data-testid=\"commits\""));
        assert!(!hidden.contains("data-testid=\"issues\""));
        assert!(!hidden.contains("data-testid=\"prs\""));
        assert!(!hidden.contains("data-testid=\"contribs\""));

        let shown = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                show: vec![
                    "reviews".to_owned(),
                    "discussions_started".to_owned(),
                    "discussions_answered".to_owned(),
                    "prs_merged".to_owned(),
                    "prs_merged_percentage".to_owned(),
                ],
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(shown.contains("height=\"320\""));
        assert!(shown.contains("data-testid=\"reviews\""));
        assert!(shown.contains("data-testid=\"discussions_started\""));
        assert!(shown.contains("data-testid=\"discussions_answered\""));
        assert!(shown.contains("data-testid=\"prs_merged\""));
        assert!(shown.contains("data-testid=\"prs_merged_percentage\""));
        assert!(shown.contains(">80.00 %</text>"));
    }

    #[test]
    fn hide_rank_and_width_limits() {
        let no_rank = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                hide_rank: true,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(!no_rank.contains("data-testid=\"rank-circle\""));
        assert!(no_rank.contains("width=\"305.81250000000006\""));

        let default_w = render_stats_card(&sample_stats(), &StatsCardOptions::default()).unwrap();
        assert!(default_w.contains("width=\"450\""));

        let custom_w = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(500.0),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(custom_w.contains("width=\"500\""));

        let min_with_rank = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(1.0),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(min_with_rank.contains("width=\"420\""));

        let min_no_rank_icons = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(1.0),
                hide_rank: true,
                show_icons: true,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(min_no_rank_icons.contains("width=\"322.81250000000006\""));

        let min_rank_icons = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(1.0),
                hide_rank: false,
                show_icons: true,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(min_rank_icons.contains("width=\"437\""));

        let custom_title_no_rank = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                hide_rank: true,
                custom_title: Some("Hello world".to_owned()),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(custom_title_no_rank.contains("width=\"287\""));

        let at_max = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(1000.0),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(at_max.contains("width=\"1000\""));

        let over_max = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                card_width: Some(5000.0),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert_eq!(over_max, at_max);

        let huge_title_no_rank = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                hide_rank: true,
                show_icons: true,
                custom_title: Some("W".repeat(500)),
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(huge_title_no_rank.contains("width=\"1000\""));
    }

    #[test]
    fn colors_and_all_themes_and_icons() {
        let mut opts = StatsCardOptions::default();
        opts.common.colors.title_color = Some("5a0".to_owned());
        opts.common.colors.ring_color = Some("0000ff".to_owned());
        opts.common.colors.icon_color = Some("1b998b".to_owned());
        opts.common.colors.text_color = Some("9991".to_owned());
        opts.common.colors.bg_color = Some("252525".to_owned());
        let custom_svg = render_stats_card(&sample_stats(), &opts).unwrap();
        assert!(custom_svg.contains("fill: #5a0;"));
        assert!(custom_svg.contains("fill: #9991;"));
        assert!(custom_svg.contains("fill: #1b998b;"));
        assert!(custom_svg.contains("stroke: #0000ff;"));
        assert!(custom_svg.contains("fill=\"#252525\""));

        for theme_name in theme_names() {
            let theme = find_theme(theme_name).unwrap();
            let mut topts = StatsCardOptions::default();
            topts.common.colors.theme = Some((*theme_name).to_owned());
            let svg = render_stats_card(&sample_stats(), &topts).unwrap();
            assert!(svg.contains(&format!("fill: #{};", theme.title_color)));
            assert!(svg.contains(&format!("fill: #{};", theme.text_color)));
            assert!(svg.contains(&format!("fill: #{};", theme.icon_color)));
        }

        let with_icons = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                show_icons: true,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(with_icons.contains("data-testid=\"icon\""));
        assert!(with_icons.contains("<text class=\"stat  bold\" x=\"25\" y=\"12.5\">"));

        let no_icons = render_stats_card(&sample_stats(), &StatsCardOptions::default()).unwrap();
        assert!(!no_icons.contains("data-testid=\"icon\""));
        assert!(no_icons.contains("<text class=\"stat  bold\"  y=\"12.5\">"));
    }

    #[test]
    fn translations_border_precision_and_rank_icons() {
        let mut cn_opts = StatsCardOptions::default();
        cn_opts.common.locale = Some("cn".to_owned());
        let cn_svg = render_stats_card(&sample_stats(), &cn_opts).unwrap();
        assert!(cn_svg.contains("Anurag Hazra &#30340; GitHub &#32479;&#35745;&#25968;&#25454;"));
        assert!(cn_svg.contains("获标星数:"));
        assert!(cn_svg.contains("累计提交总数 (去年):"));
        assert!(cn_svg.contains("发起的 PR 总数:"));
        assert!(cn_svg.contains("提出的 issue 总数:"));
        assert!(cn_svg.contains("贡献的项目数（去年）:"));

        let mut br_opts = StatsCardOptions::default();
        br_opts.common.border_radius = Some("0".to_owned());
        let br_svg = render_stats_card(&sample_stats(), &br_opts).unwrap();
        assert!(br_svg.contains("rx=\"0\""));

        let mut short_stats = sample_stats();
        short_stats.total_commits = 1999;
        assert!(
            render_stats_card(&short_stats, &StatsCardOptions::default())
                .unwrap()
                .contains("data-testid=\"commits\"\n      >2k</text>")
        );
        assert!(
            render_stats_card(
                &short_stats,
                &StatsCardOptions {
                    number_format: NumberFormat::Long,
                    ..StatsCardOptions::default()
                },
            )
            .unwrap()
            .contains("data-testid=\"commits\"\n      >1999</text>")
        );
        assert!(
            render_stats_card(
                &short_stats,
                &StatsCardOptions {
                    number_precision: Some(2),
                    ..StatsCardOptions::default()
                },
            )
            .unwrap()
            .contains("data-testid=\"commits\"\n      >2.00k</text>")
        );
        assert!(
            render_stats_card(
                &short_stats,
                &StatsCardOptions {
                    number_format: NumberFormat::Long,
                    number_precision: Some(2),
                    ..StatsCardOptions::default()
                },
            )
            .unwrap()
            .contains("data-testid=\"commits\"\n      >1999</text>")
        );

        let gh_svg = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                rank_icon: RankIconStyle::Github,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(gh_svg.contains("data-testid=\"github-rank-icon\""));

        let pct_svg = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                rank_icon: RankIconStyle::Percentile,
                ..StatsCardOptions::default()
            },
        )
        .unwrap();
        assert!(pct_svg.contains("data-testid=\"percentile-top-header\""));
        assert!(pct_svg.contains("40.0%"));
    }

    #[test]
    fn errors_when_all_stats_and_rank_hidden() {
        let err = render_stats_card(
            &sample_stats(),
            &StatsCardOptions {
                hide: vec![
                    "stars".to_owned(),
                    "commits".to_owned(),
                    "prs".to_owned(),
                    "issues".to_owned(),
                    "contribs".to_owned(),
                ],
                hide_rank: true,
                ..StatsCardOptions::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.message(), "Could not render stats card.");
        assert_eq!(
            err.secondary_message(),
            Some("Either stats or rank are required.")
        );
    }
}
