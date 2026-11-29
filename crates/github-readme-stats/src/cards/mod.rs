//! Strongly-typed card options and SVG renderers for all 5 card types.

pub(crate) mod gist;
pub(crate) mod repo;
pub(crate) mod stats;
pub(crate) mod top_languages;
pub(crate) mod wakatime;

use crate::config::AnimationPolicy;
use crate::fmt::ColorOverrides;

/// Shared card styling, border, and localization options (`CommonOptions` in `src/cards/types.d.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommonCardOptions {
    /// Hex/theme overrides.
    pub colors: ColorOverrides,
    /// Optional SVG border radius (`rx`) string (defaults to `"4.5"`).
    pub border_radius: Option<String>,
    /// Optional lowercase locale identifier (`None` -> `"en"`).
    pub locale: Option<String>,
    /// Whether the outer card border stroke is hidden (`stroke-opacity="0"`).
    pub hide_border: bool,
    /// Controls whether `@keyframes` blocks are emitted (`IncludeKeyframes` vs test mode).
    pub animation_policy: AnimationPolicy,
}

/// Rank badge style inside the stats card rank circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RankIconStyle {
    /// Letter grade (`S`, `A+`, ...).
    #[default]
    Default,
    /// GitHub Octocat mark.
    Github,
    /// Numeric `"Top XX.X%"` readout.
    Percentile,
}

impl RankIconStyle {
    /// Parses `rank_icon` query string (`"github"`, `"percentile"`, otherwise `"default"`).
    pub fn from_query(raw: Option<&str>) -> Self {
        match raw {
            Some("github") => Self::Github,
            Some("percentile") => Self::Percentile,
            _ => Self::Default,
        }
    }
}

/// Number formatting mode for stats card counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum NumberFormat {
    /// Abbreviated `k`-suffix formatting via `k_formatter`.
    #[default]
    Short,
    /// Raw un-abbreviated number (`"long"`).
    Long,
}

impl NumberFormat {
    /// Parses `number_format` case-insensitively (`"long"` -> `Long`, otherwise `Short`).
    pub fn from_query(raw: Option<&str>) -> Self {
        if raw.is_some_and(|s| s.eq_ignore_ascii_case("long")) {
            Self::Long
        } else {
            Self::Short
        }
    }
}

/// Layout mode for the Top Languages card (`/api/top-langs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TopLangLayout {
    /// Vertical stacked progress bars (`"normal"`).
    #[default]
    Normal,
    /// Single stacked horizontal bar + 2-column legend (`"compact"`).
    Compact,
    /// Side legend + donut ring (`"donut"`).
    Donut,
    /// Stacked donut ring above 2-column legend (`"donut-vertical"`).
    DonutVertical,
    /// Pie chart above 2-column legend (`"pie"`).
    Pie,
}

impl TopLangLayout {
    /// Parses exact `layout` string accepted by `/api/top-langs`.
    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw {
            "normal" => Some(Self::Normal),
            "compact" => Some(Self::Compact),
            "donut" => Some(Self::Donut),
            "donut-vertical" => Some(Self::DonutVertical),
            "pie" => Some(Self::Pie),
            _ => None,
        }
    }
}

/// Metric unit format for Top Languages card (`/api/top-langs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TopLangStatsFormat {
    /// Percentage share with 2 decimals (`"percentages"`).
    #[default]
    Percentages,
    /// Human-readable binary byte size (`"bytes"`).
    Bytes,
}

impl TopLangStatsFormat {
    /// Parses exact `stats_format` string accepted by `/api/top-langs`.
    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw {
            "percentages" => Some(Self::Percentages),
            "bytes" => Some(Self::Bytes),
            _ => None,
        }
    }
}

/// Layout mode for `WakaTime` card (`/api/wakatime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WakatimeLayout {
    /// Vertical list with individual progress bars.
    #[default]
    Normal,
    /// Stacked horizontal progress bar + 2-column grid (`"compact"`).
    Compact,
}

impl WakatimeLayout {
    /// Parses `layout` query value (`"compact"` -> `Compact`, otherwise `Normal`).
    pub fn from_query(raw: Option<&str>) -> Self {
        if raw == Some("compact") {
            Self::Compact
        } else {
            Self::Normal
        }
    }
}

/// Value display unit for `WakaTime` card (`/api/wakatime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WakatimeDisplayFormat {
    /// Human-readable coding duration (`"time"`).
    #[default]
    Time,
    /// Percentage share (`"percent"`).
    Percent,
}

impl WakatimeDisplayFormat {
    /// Parses `display_format` query value (`"percent"` -> `Percent`, otherwise `Time`).
    pub fn from_query(raw: Option<&str>) -> Self {
        if raw == Some("percent") {
            Self::Percent
        } else {
            Self::Time
        }
    }
}
