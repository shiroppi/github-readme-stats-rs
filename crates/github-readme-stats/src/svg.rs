//! Shared SVG container (`Card`), layout primitives, and error card renderer
//! (`src/common/Card.js` and `src/common/render.js`).

use crate::config::AnimationPolicy;
use crate::error::CardError;
use crate::fmt::{CardColors, ColorOverrides};

/// Width in px of the error SVG card (`ERROR_CARD_LENGTH`).
pub const ERROR_CARD_WIDTH: f64 = 576.5;

/// Layout axis for [`flex_layout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum FlexDirection {
    /// Lay out items horizontally along X (`translate(offset, 0)`).
    #[default]
    Row,
    /// Lay out items vertically along Y (`translate(0, offset)`).
    Column,
}

/// Input arguments for [`flex_layout`].
#[derive(Debug, Clone, PartialEq)]
pub struct FlexLayoutArgs<'a> {
    /// SVG item fragments (empty strings are skipped just like `.filter(Boolean)`).
    pub items: &'a [String],
    /// Gap in pixels added after each item's size.
    pub gap: f64,
    /// Layout axis.
    pub direction: FlexDirection,
    /// Optional per-item size along the layout axis (missing entries default to `0.0`).
    pub sizes: &'a [f64],
}

/// Wraps non-empty SVG fragments in `<g transform="translate(...)">` elements (`flexLayout`).
pub fn flex_layout(args: &FlexLayoutArgs<'_>) -> Vec<String> {
    let mut last_size = 0.0_f64;
    args.items
        .iter()
        .filter(|item| !item.is_empty())
        .enumerate()
        .map(|(i, item)| {
            let raw_size = args.sizes.get(i).copied().unwrap_or(0.0);
            let size = if raw_size.is_nan() || raw_size == 0.0 {
                0.0
            } else {
                raw_size
            };
            let pos = crate::fmt::format_js_number(last_size);
            let transform = match args.direction {
                FlexDirection::Column => format!("translate(0, {pos})"),
                FlexDirection::Row => format!("translate({pos}, 0)"),
            };
            last_size += size + args.gap;
            format!("<g transform=\"{transform}\">{item}</g>")
        })
        .collect()
}

/// Renders the primary programming language dot and label (`createLanguageNode`).
pub fn create_language_node(lang_name: &str, lang_color: &str) -> String {
    let lang_color = crate::fmt::sanitize_hex_color(
        lang_color,
        crate::assets::languages::DEFAULT_LANGUAGE_COLOR,
    );
    let lang_name = crate::fmt::encode_html(lang_name);
    format!(
        "\n    <g data-testid=\"primary-lang\">\n      <circle data-testid=\"lang-color\" cx=\"0\" cy=\"-5\" r=\"6\" fill=\"{lang_color}\" />\n      <text data-testid=\"lang-name\" class=\"gray\" x=\"15\">{lang_name}</text>\n    </g>\n    "
    )
}

/// Parameters for [`create_progress_node`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressNodeArgs<'a> {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Full track width in px.
    pub width: f64,
    /// Fill color (`#hex`).
    pub color: &'a str,
    /// Percentage progress value (clamped into `2.0..=100.0`).
    pub progress: f64,
    /// Background track fill color (`#hex`).
    pub progress_bar_background_color: &'a str,
    /// CSS animation delay in milliseconds.
    pub delay_ms: u64,
}

/// Renders an SVG progress bar node (`createProgressNode`).
pub fn create_progress_node(args: &ProgressNodeArgs<'_>) -> String {
    let progress_percentage =
        crate::fmt::format_js_number(crate::fmt::clamp_value(Some(args.progress), 2.0, 100.0));
    let width = crate::fmt::format_js_number(args.width);
    let x = crate::fmt::format_js_number(args.x);
    let y = crate::fmt::format_js_number(args.y);
    let color = crate::fmt::sanitize_hex_color(
        args.color,
        crate::assets::languages::DEFAULT_LANGUAGE_COLOR,
    );
    let bg = crate::fmt::sanitize_hex_color(
        args.progress_bar_background_color,
        crate::assets::languages::DEFAULT_LANGUAGE_COLOR,
    );
    let delay = args.delay_ms;

    format!(
        "\n    <svg width=\"{width}\" x=\"{x}\" y=\"{y}\">\n      <rect rx=\"5\" ry=\"5\" x=\"0\" y=\"0\" width=\"{width}\" height=\"8\" fill=\"{bg}\"></rect>\n      <svg data-testid=\"lang-progress\" width=\"{progress_percentage}%\">\n        <rect\n            height=\"8\"\n            fill=\"{color}\"\n            rx=\"5\" ry=\"5\" x=\"0\" y=\"0\"\n            class=\"lang-progress\"\n            style=\"animation-delay: {delay}ms;\"\n        />\n      </svg>\n    </svg>\n  "
    )
}

/// Renders an icon alongside a numeric or text label, returning `""` if numeric label `<= 0` (`iconWithLabel`).
pub fn icon_with_label(
    icon: &str,
    label: &str,
    numeric_value: Option<i64>,
    testid: &str,
    icon_size: u32,
) -> String {
    if let Some(val) = numeric_value
        && val <= 0
    {
        return String::new();
    }
    let icon_svg = format!(
        "\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"{icon_size}\"\n        height=\"{icon_size}\"\n      >\n        {icon}\n      </svg>\n    "
    );
    let text = format!("<text data-testid=\"{testid}\" class=\"gray\">{label}</text>");
    flex_layout(&FlexLayoutArgs {
        items: &[icon_svg, text],
        gap: 20.0,
        direction: FlexDirection::Row,
        sizes: &[],
    })
    .join("")
}

/// Options controlling [`render_error`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ErrorRenderOptions {
    /// Color overrides & theme name.
    pub colors: ColorOverrides,
    /// Whether to append `file an issue at https://tiny.one/readme-stats` unless suppressed by upstream error.
    pub show_repo_link: bool,
}

/// Renders an SVG error card matching `renderError` in `src/common/render.js`.
///
/// # Errors
/// Returns [`CardError`] if color/theme resolution fails (e.g., unknown theme name).
pub fn render_error(
    message: &str,
    secondary_message: &str,
    options: &ErrorRenderOptions,
) -> Result<String, CardError> {
    let mut color_opts = options.colors.clone();
    // JS `renderError` passes `icon_color: ""` and `ring_color: ""`, and defaults `theme = "default"`.
    color_opts.icon_color = Some(String::new());
    color_opts.ring_color = Some(String::new());
    if color_opts.theme.is_none() {
        color_opts.theme = Some("default".to_owned());
    }

    let resolved = crate::fmt::resolve_card_colors(&color_opts)?;

    // Preserve JS quirk: `renderError` interpolates `bgColor` directly into `fill="${bgColor}"`
    // without `<defs>`, so a gradient array renders as `angle,c1,c2,...` via Array.toString().
    let bg_color_str = match &resolved.bg_color {
        crate::fmt::Background::Solid(hex) => hex.clone(),
        crate::fmt::Background::Gradient { angle, stops } => {
            let mut parts = Vec::with_capacity(1 + stops.len());
            parts.push(angle.as_str());
            for stop in stops {
                parts.push(stop.as_str());
            }
            parts.join(",")
        }
    };

    let upstream_api_error = matches!(
        secondary_message,
        crate::error::TRY_AGAIN_LATER | crate::error::MAX_RETRY_SECONDARY_MESSAGE
    );
    let repo_link_suffix = if upstream_api_error || !options.show_repo_link {
        ""
    } else {
        " file an issue at https://tiny.one/readme-stats"
    };

    let title_color = &resolved.title_color;
    let text_color = &resolved.text_color;
    let border_color = &resolved.border_color;
    let encoded_message = crate::fmt::encode_html(message);
    let encoded_secondary_message = secondary_message
        .split("&amp;")
        .map(crate::fmt::encode_html)
        .collect::<Vec<_>>()
        .join("&amp;");
    let inner_width = crate::fmt::format_js_number(ERROR_CARD_WIDTH - 1.0);
    let card_width = crate::fmt::format_js_number(ERROR_CARD_WIDTH);

    Ok(format!(
        "\n    <svg width=\"{card_width}\"  height=\"120\" viewBox=\"0 0 {card_width} 120\" fill=\"{bg_color_str}\" xmlns=\"http://www.w3.org/2000/svg\">\n    <style>\n    .text {{ font: 600 16px 'Segoe UI', Ubuntu, Sans-Serif; fill: {title_color} }}\n    .small {{ font: 600 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: {text_color} }}\n    .gray {{ fill: #858585 }}\n    </style>\n    <rect x=\"0.5\" y=\"0.5\" width=\"{inner_width}\" height=\"99%\" rx=\"4.5\" fill=\"{bg_color_str}\" stroke=\"{border_color}\"/>\n    <text x=\"25\" y=\"45\" class=\"text\">Something went wrong!{repo_link_suffix}</text>\n    <text data-testid=\"message\" x=\"25\" y=\"55\" class=\"text small\">\n      <tspan x=\"25\" dy=\"18\">{encoded_message}</tspan>\n      <tspan x=\"25\" dy=\"18\" class=\"gray\">{encoded_secondary_message}</tspan>\n    </text>\n    </svg>\n  "
    ))
}

/// Convenience helper rendering a [`CardError`] into an SVG error card.
///
/// # Errors
/// Propagates [`CardError`] if resolving `colors` fails.
pub fn render_card_error(err: &CardError, colors: ColorOverrides) -> Result<String, CardError> {
    let opts = ErrorRenderOptions {
        colors,
        show_repo_link: err.show_repo_link(),
    };
    render_error(err.message(), err.secondary_message().unwrap_or(""), &opts)
}

/// SVG card frame builder mirroring `src/common/Card.js`.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// Card SVG width in px.
    pub width: f64,
    /// Card SVG height in px.
    pub height: f64,
    /// Border radius (`rx`) attribute.
    pub border_radius: String,
    /// Resolved color palette.
    pub colors: CardColors,
    /// HTML-encoded card header title.
    pub title: String,
    /// Optional custom CSS inserted into `<style>`.
    pub css: String,
    /// Horizontal padding (`25`).
    pub padding_x: f64,
    /// Vertical title baseline (`35`).
    pub padding_y: f64,
    /// Optional 16x16 SVG path prefix icon placed before the title.
    pub title_prefix_icon: Option<&'static str>,
    /// Whether border is hidden (`stroke-opacity="0"`).
    pub hide_border: bool,
    /// Whether title header is hidden (also shrinks `height` by `30.0`).
    pub hide_title: bool,
    /// Whether animations are enabled (`disable_animations` sets `false`).
    pub animations: bool,
    /// Global animation policy (production keyframes vs test omission).
    pub animation_policy: AnimationPolicy,
    /// SVG `<title id="titleId">` text.
    pub a11y_title: String,
    /// SVG `<desc id="descId">` text.
    pub a11y_desc: String,
}

impl Card {
    /// Creates a new [`Card`] with defaults matching `new Card(...)`.
    pub fn new(
        width: f64,
        height: f64,
        border_radius: Option<&str>,
        colors: CardColors,
        custom_title: Option<&str>,
        default_title: &str,
        title_prefix_icon: Option<&'static str>,
    ) -> Self {
        let title = match custom_title {
            Some(ct) => crate::fmt::encode_html(ct),
            None => crate::fmt::encode_html(default_title),
        };
        let normalized_border_radius = border_radius
            .filter(|v| v.parse::<f64>().is_ok_and(f64::is_finite))
            .unwrap_or("4.5")
            .to_owned();
        Self {
            width,
            height,
            border_radius: normalized_border_radius,
            colors,
            title,
            css: String::new(),
            padding_x: 25.0,
            padding_y: 35.0,
            title_prefix_icon,
            hide_border: false,
            hide_title: false,
            animations: true,
            animation_policy: AnimationPolicy::IncludeKeyframes,
            a11y_title: String::new(),
            a11y_desc: String::new(),
        }
    }

    /// Disables CSS animations on this card (`disableAnimations()`).
    pub fn disable_animations(&mut self) {
        self.animations = false;
    }

    /// Sets accessibility `<title>` and `<desc>` labels (`setAccessibilityLabel({ title, desc })`).
    pub fn set_accessibility_label(&mut self, title: impl Into<String>, desc: impl Into<String>) {
        self.a11y_title = title.into();
        self.a11y_desc = desc.into();
    }

    /// Sets custom CSS inside the card `<style>` block (`setCSS(value)`).
    pub fn set_css(&mut self, css: impl Into<String>) {
        self.css = css.into();
    }

    /// Sets whether the outer border stroke is hidden (`setHideBorder(value)`).
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "mirrors Card.prototype.setHideBorder(boolean) in src/common/Card.js"
    )]
    pub fn set_hide_border(&mut self, hide_border: bool) {
        self.hide_border = hide_border;
    }

    /// Hides the card title and subtracts `30` from card height (`setHideTitle(true)`).
    pub fn hide_title(&mut self) {
        self.hide_title = true;
        self.height -= 30.0;
    }

    /// Ensures the card title is visible without modifying height (matches `setHideTitle(false)`).
    pub fn show_title(&mut self) {
        self.hide_title = false;
    }

    /// Overwrites the card title directly without HTML re-encoding (`setTitle(text)`).
    pub fn set_title(&mut self, text: impl Into<String>) {
        self.title = text.into();
    }

    /// Renders the card title header (`renderTitle()`).
    pub fn render_title(&self) -> String {
        let title_text = format!(
            "\n      <text\n        x=\"0\"\n        y=\"0\"\n        class=\"header\"\n        data-testid=\"header\"\n      >{}</text>\n    ",
            self.title
        );

        let prefix_icon = match self.title_prefix_icon {
            Some(icon) => format!(
                "\n      <svg\n        class=\"icon\"\n        x=\"0\"\n        y=\"-13\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        {icon}\n      </svg>\n    "
            ),
            None => String::new(),
        };

        let layout = flex_layout(&FlexLayoutArgs {
            items: &[prefix_icon, title_text],
            gap: 25.0,
            direction: FlexDirection::Row,
            sizes: &[],
        })
        .join("");

        let px = crate::fmt::format_js_number(self.padding_x);
        let py = crate::fmt::format_js_number(self.padding_y);
        format!(
            "\n      <g\n        data-testid=\"card-title\"\n        transform=\"translate({px}, {py})\"\n      >\n        {layout}\n      </g>\n    "
        )
    }

    /// Renders `<defs><linearGradient>...</linearGradient></defs>` when background is a gradient (`renderGradient()`).
    ///
    /// Preserves JS `Array.prototype.toString()` comma join between `<stop ... />` elements per `PARITY-CONTRACT.md`.
    pub fn render_gradient(&self) -> String {
        let crate::fmt::Background::Gradient { angle, stops } = &self.colors.bg_color else {
            return String::new();
        };

        let len_minus_one = stops.len().saturating_sub(1);
        let stops_svg = stops
            .iter()
            .enumerate()
            .map(|(index, grad)| {
                #[expect(
                    clippy::as_conversions,
                    clippy::cast_precision_loss,
                    reason = "gradient stop count is tiny"
                )]
                let offset = (index as f64 * 100.0) / (len_minus_one as f64);
                let offset_str = crate::fmt::format_js_number(offset);
                format!("<stop offset=\"{offset_str}%\" stop-color=\"#{grad}\" />")
            })
            .collect::<Vec<_>>()
            .join(",");

        format!(
            "\n        <defs>\n          <linearGradient\n            id=\"gradient\"\n            gradientTransform=\"rotate({angle})\"\n            gradientUnits=\"userSpaceOnUse\"\n          >\n            {stops_svg}\n          </linearGradient>\n        </defs>\n        "
        )
    }

    /// Returns the `@keyframes scaleInAnimation` and `@keyframes fadeInAnimation` CSS block (`getAnimations()`).
    pub fn get_animations() -> &'static str {
        "\n      /* Animations */\n      @keyframes scaleInAnimation {\n        from {\n          transform: translate(-5px, 5px) scale(0);\n        }\n        to {\n          transform: translate(-5px, 5px) scale(1);\n        }\n      }\n      @keyframes fadeInAnimation {\n        from {\n          opacity: 0;\n        }\n        to {\n          opacity: 1;\n        }\n      }\n    "
    }

    /// Renders the complete `<svg>...</svg>` card wrapping `body`.
    pub fn render(&self, body: &str) -> String {
        let width = crate::fmt::format_js_number(self.width);
        let height = crate::fmt::format_js_number(self.height);
        let inner_width = crate::fmt::format_js_number(self.width - 1.0);
        let animations_css = match self.animation_policy {
            AnimationPolicy::IncludeKeyframes => Self::get_animations(),
            AnimationPolicy::OmitKeyframesForTest => "",
        };
        let disable_css = if self.animations {
            ""
        } else {
            "* { animation-duration: 0s !important; animation-delay: 0s !important; }"
        };
        let gradient_defs = self.render_gradient();
        let stroke_opacity = i32::from(!self.hide_border);
        let title_svg = if self.hide_title {
            String::new()
        } else {
            self.render_title()
        };
        let body_y = if self.hide_title {
            self.padding_x
        } else {
            self.padding_y + 20.0
        };
        let body_y_str = crate::fmt::format_js_number(body_y);

        let a11y_title = crate::fmt::encode_html(&self.a11y_title);
        let a11y_desc = crate::fmt::encode_xml_text(&self.a11y_desc);
        let title_color = &self.colors.title_color;
        let css = &self.css;
        let border_radius = &self.border_radius;
        let border_color = &self.colors.border_color;
        let bg_fill = self.colors.bg_color.svg_fill();

        format!(
            "\n      <svg\n        width=\"{width}\"\n        height=\"{height}\"\n        viewBox=\"0 0 {width} {height}\"\n        fill=\"none\"\n        xmlns=\"http://www.w3.org/2000/svg\"\n        role=\"img\"\n        aria-labelledby=\"descId\"\n      >\n        <title id=\"titleId\">{a11y_title}</title>\n        <desc id=\"descId\">{a11y_desc}</desc>\n        <style>\n          .header {{\n            font: 600 18px 'Segoe UI', Ubuntu, Sans-Serif;\n            fill: {title_color};\n            animation: fadeInAnimation 0.8s ease-in-out forwards;\n          }}\n          @supports(-moz-appearance: auto) {{\n            /* Selector detects Firefox */\n            .header {{ font-size: 15.5px; }}\n          }}\n          {css}\n\n          {animations_css}\n          {disable_css}\n        </style>\n\n        {gradient_defs}\n\n        <rect\n          data-testid=\"card-bg\"\n          x=\"0.5\"\n          y=\"0.5\"\n          rx=\"{border_radius}\"\n          height=\"99%\"\n          stroke=\"{border_color}\"\n          width=\"{inner_width}\"\n          fill=\"{bg_fill}\"\n          stroke-opacity=\"{stroke_opacity}\"\n        />\n\n        {title_svg}\n\n        <g\n          data-testid=\"main-card-body\"\n          transform=\"translate(0, {body_y_str})\"\n        >\n          {body}\n        </g>\n      </svg>\n    "
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmt::{Background, resolve_card_colors};

    fn test_colors() -> CardColors {
        CardColors {
            title_color: "#2f80ed".to_owned(),
            icon_color: "#4c71f2".to_owned(),
            text_color: "#434d58".to_owned(),
            bg_color: Background::Solid("#fffefe".to_owned()),
            border_color: "#e4e2e2".to_owned(),
            ring_color: "#2f80ed".to_owned(),
        }
    }

    #[test]
    fn test_flex_layout() {
        let items = vec!["<text>1</text>".to_owned(), "<text>2</text>".to_owned()];
        let row = flex_layout(&FlexLayoutArgs {
            items: &items,
            gap: 60.0,
            direction: FlexDirection::Row,
            sizes: &[],
        });
        assert_eq!(
            row,
            vec![
                "<g transform=\"translate(0, 0)\"><text>1</text></g>",
                "<g transform=\"translate(60, 0)\"><text>2</text></g>",
            ]
        );

        let col = flex_layout(&FlexLayoutArgs {
            items: &items,
            gap: 60.0,
            direction: FlexDirection::Column,
            sizes: &[],
        });
        assert_eq!(
            col,
            vec![
                "<g transform=\"translate(0, 0)\"><text>1</text></g>",
                "<g transform=\"translate(0, 60)\"><text>2</text></g>",
            ]
        );

        let sized_items = vec![
            "<text>1</text>".to_owned(),
            "<text>2</text>".to_owned(),
            "<text>3</text>".to_owned(),
            "<text>4</text>".to_owned(),
        ];
        let sized = flex_layout(&FlexLayoutArgs {
            items: &sized_items,
            gap: 20.0,
            direction: FlexDirection::Row,
            sizes: &[200.0, 100.0, 55.0, 25.0],
        });
        assert_eq!(
            sized,
            vec![
                "<g transform=\"translate(0, 0)\"><text>1</text></g>",
                "<g transform=\"translate(220, 0)\"><text>2</text></g>",
                "<g transform=\"translate(340, 0)\"><text>3</text></g>",
                "<g transform=\"translate(415, 0)\"><text>4</text></g>",
            ]
        );

        let filtered = flex_layout(&FlexLayoutArgs {
            items: &["a".to_owned(), String::new(), "b".to_owned()],
            gap: 10.0,
            direction: FlexDirection::Row,
            sizes: &[100.0, 200.0, 300.0],
        });
        assert_eq!(
            filtered,
            vec![
                "<g transform=\"translate(0, 0)\">a</g>",
                "<g transform=\"translate(110, 0)\">b</g>",
            ]
        );
    }

    #[test]
    fn test_create_progress_node_and_icon_with_label() {
        let progress = create_progress_node(&ProgressNodeArgs {
            x: 0.0,
            y: 10.0,
            width: 100.0,
            color: "#fff",
            progress: 1.0,
            progress_bar_background_color: "#000",
            delay_ms: 450,
        });
        assert_eq!(
            progress,
            "\n    <svg width=\"100\" x=\"0\" y=\"10\">\n      <rect rx=\"5\" ry=\"5\" x=\"0\" y=\"0\" width=\"100\" height=\"8\" fill=\"#000\"></rect>\n      <svg data-testid=\"lang-progress\" width=\"2%\">\n        <rect\n            height=\"8\"\n            fill=\"#fff\"\n            rx=\"5\" ry=\"5\" x=\"0\" y=\"0\"\n            class=\"lang-progress\"\n            style=\"animation-delay: 450ms;\"\n        />\n      </svg>\n    </svg>\n  "
        );

        assert_eq!(
            icon_with_label("<path/>", "1.2k", None, "stars", 16),
            "<g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        y=\"-12\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        <path/>\n      </svg>\n    </g><g transform=\"translate(20, 0)\"><text data-testid=\"stars\" class=\"gray\">1.2k</text></g>"
        );
        assert_eq!(icon_with_label("<path/>", "0", Some(0), "stars", 16), "");
    }

    #[test]
    fn test_render_error_parity() {
        let svg = render_error(
            "Msg <1>",
            "Sec <2>",
            &ErrorRenderOptions {
                colors: ColorOverrides::default(),
                show_repo_link: true,
            },
        )
        .unwrap();
        assert_eq!(
            svg,
            "\n    <svg width=\"576.5\"  height=\"120\" viewBox=\"0 0 576.5 120\" fill=\"#fffefe\" xmlns=\"http://www.w3.org/2000/svg\">\n    <style>\n    .text { font: 600 16px 'Segoe UI', Ubuntu, Sans-Serif; fill: #2f80ed }\n    .small { font: 600 12px 'Segoe UI', Ubuntu, Sans-Serif; fill: #434d58 }\n    .gray { fill: #858585 }\n    </style>\n    <rect x=\"0.5\" y=\"0.5\" width=\"575.5\" height=\"99%\" rx=\"4.5\" fill=\"#fffefe\" stroke=\"#e4e2e2\"/>\n    <text x=\"25\" y=\"45\" class=\"text\">Something went wrong! file an issue at https://tiny.one/readme-stats</text>\n    <text data-testid=\"message\" x=\"25\" y=\"55\" class=\"text small\">\n      <tspan x=\"25\" dy=\"18\">Msg &#60;1&#62;</tspan>\n      <tspan x=\"25\" dy=\"18\" class=\"gray\">Sec &#60;2&#62;</tspan>\n    </text>\n    </svg>\n  "
        );

        let grad_svg = render_error(
            "Test",
            "",
            &ErrorRenderOptions {
                colors: ColorOverrides {
                    bg_color: Some("90,fff,000,f00".to_owned()),
                    ..ColorOverrides::default()
                },
                show_repo_link: true,
            },
        )
        .unwrap();
        assert!(grad_svg.contains("fill=\"90,fff,000,f00\""));
        assert!(!grad_svg.contains("<defs>"));

        let upstream = render_error(
            "Rate limited",
            crate::error::TRY_AGAIN_LATER,
            &ErrorRenderOptions {
                colors: ColorOverrides::default(),
                show_repo_link: true,
            },
        )
        .unwrap();
        assert!(!upstream.contains("file an issue"));

        let err = CardError::missing_params(["username"], Some("Please pass username"));
        let missing_svg = render_card_error(&err, ColorOverrides::default()).unwrap();
        assert!(!missing_svg.contains("file an issue"));
        assert!(missing_svg.contains("Please pass username"));
    }

    #[test]
    fn test_card_render_and_helpers() {
        let mut card = Card::new(
            300.0,
            150.0,
            Some("10"),
            CardColors {
                title_color: "#111".to_owned(),
                icon_color: "#222".to_owned(),
                text_color: "#333".to_owned(),
                bg_color: Background::Solid("#444".to_owned()),
                border_color: "#555".to_owned(),
                ring_color: "#111".to_owned(),
            },
            Some("My <Custom> & Title"),
            "Default",
            Some("<path d=\"M0 0\"/>"),
        );
        card.set_accessibility_label("A11y Title", "A11y Desc");
        card.set_css(".foo { fill: red; }");
        card.set_hide_border(true);
        card.disable_animations();
        let full_svg = card.render("<g>body</g>");
        assert_eq!(
            full_svg,
            "\n      <svg\n        width=\"300\"\n        height=\"150\"\n        viewBox=\"0 0 300 150\"\n        fill=\"none\"\n        xmlns=\"http://www.w3.org/2000/svg\"\n        role=\"img\"\n        aria-labelledby=\"descId\"\n      >\n        <title id=\"titleId\">A11y Title</title>\n        <desc id=\"descId\">A11y Desc</desc>\n        <style>\n          .header {\n            font: 600 18px 'Segoe UI', Ubuntu, Sans-Serif;\n            fill: #111;\n            animation: fadeInAnimation 0.8s ease-in-out forwards;\n          }\n          @supports(-moz-appearance: auto) {\n            /* Selector detects Firefox */\n            .header { font-size: 15.5px; }\n          }\n          .foo { fill: red; }\n\n          \n      /* Animations */\n      @keyframes scaleInAnimation {\n        from {\n          transform: translate(-5px, 5px) scale(0);\n        }\n        to {\n          transform: translate(-5px, 5px) scale(1);\n        }\n      }\n      @keyframes fadeInAnimation {\n        from {\n          opacity: 0;\n        }\n        to {\n          opacity: 1;\n        }\n      }\n    \n          * { animation-duration: 0s !important; animation-delay: 0s !important; }\n        </style>\n\n        \n\n        <rect\n          data-testid=\"card-bg\"\n          x=\"0.5\"\n          y=\"0.5\"\n          rx=\"10\"\n          height=\"99%\"\n          stroke=\"#555\"\n          width=\"299\"\n          fill=\"#444\"\n          stroke-opacity=\"0\"\n        />\n\n        \n      <g\n        data-testid=\"card-title\"\n        transform=\"translate(25, 35)\"\n      >\n        <g transform=\"translate(0, 0)\">\n      <svg\n        class=\"icon\"\n        x=\"0\"\n        y=\"-13\"\n        viewBox=\"0 0 16 16\"\n        version=\"1.1\"\n        width=\"16\"\n        height=\"16\"\n      >\n        <path d=\"M0 0\"/>\n      </svg>\n    </g><g transform=\"translate(25, 0)\">\n      <text\n        x=\"0\"\n        y=\"0\"\n        class=\"header\"\n        data-testid=\"header\"\n      >My &#60;Custom&#62; &#38; Title</text>\n    </g>\n      </g>\n    \n\n        <g\n          data-testid=\"main-card-body\"\n          transform=\"translate(0, 55)\"\n        >\n          <g>body</g>\n        </g>\n      </svg>\n    "
        );

        let mut hidden = Card::new(100.0, 100.0, None, test_colors(), None, "", None);
        hidden.hide_title();
        assert_eq!(hidden.height, 70.0);
        let hidden_svg = hidden.render("");
        assert!(hidden_svg.contains("height=\"70\""));
        assert!(hidden_svg.contains("transform=\"translate(0, 25)\""));
        assert!(!hidden_svg.contains("data-testid=\"card-title\""));

        let grad_colors = resolve_card_colors(&ColorOverrides {
            title_color: Some("f00".to_owned()),
            icon_color: Some("0f0".to_owned()),
            text_color: Some("00f".to_owned()),
            bg_color: Some("90,fff,000,f00".to_owned()),
            ..ColorOverrides::default()
        })
        .unwrap();
        let grad_card = Card::new(400.0, 200.0, None, grad_colors, None, "Test", None);
        let grad_svg = grad_card.render("<text>Hi</text>");
        assert!(grad_svg.contains("fill=\"url(#gradient)\""));
        assert!(grad_svg.contains("gradientTransform=\"rotate(90)\""));
        assert!(grad_svg.contains(
            "<stop offset=\"0%\" stop-color=\"#fff\" />,<stop offset=\"50%\" stop-color=\"#000\" />,<stop offset=\"100%\" stop-color=\"#f00\" />"
        ));

        let mut test_policy_card = Card::new(100.0, 100.0, None, test_colors(), None, "T", None);
        test_policy_card.animation_policy = AnimationPolicy::OmitKeyframesForTest;
        let test_policy_svg = test_policy_card.render("");
        assert!(!test_policy_svg.contains("@keyframes scaleInAnimation"));
        assert!(!test_policy_svg.contains("@keyframes fadeInAnimation"));
    }

    #[test]
    fn test_svg_injection_payloads_neutralized() {
        // 1. border_radius injection payload falls back to "4.5" and strips <script>.
        let br_card = Card::new(
            300.0,
            150.0,
            Some(r#"4.5"/><script>alert(1)</script>"#),
            test_colors(),
            None,
            "Title",
            None,
        );
        assert_eq!(br_card.border_radius, "4.5");
        let br_svg = br_card.render("");
        assert!(br_svg.contains(r#"rx="4.5""#));
        assert!(!br_svg.contains("<script>"));

        // Non-finite numeric border_radius also falls back to "4.5".
        let nan_card = Card::new(300.0, 150.0, Some("NaN"), test_colors(), None, "T", None);
        assert_eq!(nan_card.border_radius, "4.5");
        let inf_card = Card::new(
            300.0,
            150.0,
            Some("Infinity"),
            test_colors(),
            None,
            "T",
            None,
        );
        assert_eq!(inf_card.border_radius, "4.5");

        // 2. Gradient bg_color with script payload in angle falls back and emits no <script>.
        let injected_bg = r##""/><script>alert(2)</script>,ff0000,00ff00"##;
        let grad_colors = resolve_card_colors(&ColorOverrides {
            bg_color: Some(injected_bg.to_owned()),
            ..ColorOverrides::default()
        })
        .unwrap();
        assert_eq!(
            grad_colors.bg_color,
            Background::Solid("#fffefe".to_owned())
        );
        let grad_card = Card::new(300.0, 150.0, None, grad_colors, None, "Title", None);
        let grad_svg = grad_card.render("");
        assert!(!grad_svg.contains("<script>"));
        assert!(!grad_svg.contains("<linearGradient"));

        let err_grad_svg = render_error(
            "Err",
            "",
            &ErrorRenderOptions {
                colors: ColorOverrides {
                    bg_color: Some(injected_bg.to_owned()),
                    ..ColorOverrides::default()
                },
                show_repo_link: false,
            },
        )
        .unwrap();
        assert!(!err_grad_svg.contains("<script>"));
        assert!(err_grad_svg.contains(r##"fill="#fffefe""##));

        // 3. render_error secondary_message injection payload is HTML-encoded.
        let err_svg = render_error(
            "Primary",
            "</tspan><script>alert(3)</script>",
            &ErrorRenderOptions::default(),
        )
        .unwrap();
        assert!(!err_svg.contains("<script>"));
        assert!(
            err_svg.contains("&#60;/tspan&#62;&#60;script&#62;alert(3)&#60;/script&#62;")
        );

        // 4. Accessibility title and desc payloads are encoded at render time while stored raw.
        let mut a11y_card = Card::new(300.0, 150.0, None, test_colors(), None, "Title", None);
        a11y_card.set_accessibility_label(
            "<script>alert(4)</script>",
            "</desc><script>alert(5)</script>",
        );
        assert_eq!(a11y_card.a11y_title, "<script>alert(4)</script>");
        assert_eq!(a11y_card.a11y_desc, "</desc><script>alert(5)</script>");
        let a11y_svg = a11y_card.render("");
        assert!(!a11y_svg.contains("<script>"));
        assert!(
            a11y_svg.contains("<title id=\"titleId\">&#60;script&#62;alert(4)&#60;/script&#62;</title>")
        );
        assert!(
            a11y_svg.contains(
                "<desc id=\"descId\">&#60;/desc&#62;&#60;script&#62;alert(5)&#60;/script&#62;</desc>"
            )
        );

        // 5. create_language_node encodes lang_name and validates lang_color.
        let lang_node = create_language_node(
            "<script>alert(6)</script>",
            r##"#fff"/><script>alert(7)</script>"##,
        );
        assert!(!lang_node.contains("<script>"));
        assert!(lang_node.contains(r##"fill="#858585""##));
        assert!(lang_node.contains("&#60;script&#62;alert(6)&#60;/script&#62;"));
    }
}
