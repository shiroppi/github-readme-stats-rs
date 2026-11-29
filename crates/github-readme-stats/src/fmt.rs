//! Color resolution, numeric/text formatting, HTML encoding, and text measurement.

use crate::error::CardError;

/// Resolved card background color: either a single `#hex` string or a linear gradient.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Background {
    /// Solid `#rrggbb` (or 3/4/8-digit hex) color string.
    Solid(String),
    /// Linear gradient: rotation angle string followed by 2+ hex stops (without `#`).
    Gradient {
        /// Rotation angle string (first comma-separated element of `bg_color`).
        angle: String,
        /// Gradient stop hex strings (without `#`).
        stops: Vec<String>,
    },
}

impl Background {
    /// Formats the SVG `fill` attribute value (`#...` or `url(#gradient)`).
    pub fn svg_fill(&self) -> &str {
        match self {
            Self::Solid(hex) => hex.as_str(),
            Self::Gradient { .. } => "url(#gradient)",
        }
    }
}

/// Optional user-supplied color overrides and theme selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColorOverrides {
    /// Optional title hex color (without `#`).
    pub title_color: Option<String>,
    /// Optional text hex color (without `#`).
    pub text_color: Option<String>,
    /// Optional icon hex color (without `#`).
    pub icon_color: Option<String>,
    /// Optional background hex color or gradient spec (`angle,c1,c2,...`).
    pub bg_color: Option<String>,
    /// Optional border hex color (without `#`).
    pub border_color: Option<String>,
    /// Optional rank ring hex color (without `#`).
    pub ring_color: Option<String>,
    /// Optional theme name (defaults to `"default"` when `None`).
    pub theme: Option<String>,
}

/// Fully resolved card color palette matching `getCardColors`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardColors {
    /// Title `#hex` color.
    pub title_color: String,
    /// Icon `#hex` color.
    pub icon_color: String,
    /// Body text `#hex` color.
    pub text_color: String,
    /// Card background (solid `#hex` or linear gradient).
    pub bg_color: Background,
    /// Card border `#hex` color.
    pub border_color: String,
    /// Rank progress ring `#hex` color.
    pub ring_color: String,
}

/// Checks whether `hex_color` has 3, 4, 6, or 8 ASCII hex digits (`isValidHexColor`).
pub fn is_valid_hex_color(hex_color: &str) -> bool {
    matches!(hex_color.len(), 3 | 4 | 6 | 8) && hex_color.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Checks whether comma-split parts form a valid gradient (`colors.len() > 2`, finite numeric
/// angle in `colors[0]`, and all stops are valid hex).
pub fn is_valid_gradient(colors: &[&str]) -> bool {
    colors.len() > 2
        && colors[0].parse::<f64>().is_ok_and(f64::is_finite)
        && colors[1..].iter().all(|c| is_valid_hex_color(c))
}

/// Validates a `#hex` color string (leading `#` followed by 3, 4, 6, or 8 hex digits)
/// using [`is_valid_hex_color`], returning `fallback` when invalid.
pub(crate) fn sanitize_hex_color<'a>(color: &'a str, fallback: &'a str) -> &'a str {
    if color.strip_prefix('#').is_some_and(is_valid_hex_color) {
        color
    } else {
        fallback
    }
}

/// Internal representation of JS `fallbackColor(color, fallback)` returning either a `#hex` string
/// or a gradient (`Vec<String>`).
enum ColorValue {
    Solid(String),
    Gradient { angle: String, stops: Vec<String> },
}

impl ColorValue {
    fn into_background(self) -> Background {
        match self {
            Self::Solid(hex) => Background::Solid(hex),
            Self::Gradient { angle, stops } => Background::Gradient { angle, stops },
        }
    }

    fn into_solid(self) -> Result<String, CardError> {
        match self {
            Self::Solid(hex) => Ok(hex),
            Self::Gradient { .. } => Err(CardError::custom(
                crate::error::ErrorKind::InvalidColorOrTheme,
                "Unexpected behavior, all colors except background should be string.",
                None,
            )),
        }
    }
}

/// Mirrors `fallbackColor(color, fallbackColor)` in `src/common/color.js`.
fn resolve_color_or_fallback(color: &str, fallback: ColorValue) -> ColorValue {
    let parts: Vec<&str> = if color.is_empty() {
        Vec::new()
    } else {
        color.split(',').collect()
    };

    if parts.len() > 1 && is_valid_gradient(&parts) {
        return ColorValue::Gradient {
            angle: parts[0].to_owned(),
            stops: parts[1..].iter().map(|s| (*s).to_owned()).collect(),
        };
    }

    if is_valid_hex_color(color) {
        ColorValue::Solid(format!("#{color}"))
    } else {
        fallback
    }
}

/// Resolves theme-based colors with query parameter overrides and defaults (`getCardColors`).
///
/// # Errors
/// Returns [`CardError`] when `theme` is unknown or a non-background color is a gradient.
pub fn resolve_card_colors(overrides: &ColorOverrides) -> Result<CardColors, CardError> {
    let default_theme = crate::assets::themes::default_theme();
    let selected_theme = match overrides.theme.as_deref() {
        Some(theme_name) => crate::assets::themes::find_theme(theme_name).ok_or_else(|| {
            CardError::custom(
                crate::error::ErrorKind::InvalidColorOrTheme,
                format!("Theme '{theme_name}' not found"),
                None,
            )
        })?,
        None => default_theme,
    };

    let default_border_color = selected_theme
        .border_color
        .or(default_theme.border_color)
        .unwrap_or("e4e2e2");

    let title_color = resolve_color_or_fallback(
        pick_color_str(overrides.title_color.as_deref(), selected_theme.title_color),
        ColorValue::Solid(format!("#{}", default_theme.title_color)),
    );

    let ring_raw = match overrides.ring_color.as_deref() {
        Some(s) if !s.is_empty() => s,
        _ => selected_theme.ring_color.unwrap_or(""),
    };
    let ring_fallback = match &title_color {
        ColorValue::Solid(s) => ColorValue::Solid(s.clone()),
        ColorValue::Gradient { angle, stops } => ColorValue::Gradient {
            angle: angle.clone(),
            stops: stops.clone(),
        },
    };
    let ring_color = resolve_color_or_fallback(ring_raw, ring_fallback);

    let icon_color = resolve_color_or_fallback(
        pick_color_str(overrides.icon_color.as_deref(), selected_theme.icon_color),
        ColorValue::Solid(format!("#{}", default_theme.icon_color)),
    );
    let text_color = resolve_color_or_fallback(
        pick_color_str(overrides.text_color.as_deref(), selected_theme.text_color),
        ColorValue::Solid(format!("#{}", default_theme.text_color)),
    );
    let bg_color = resolve_color_or_fallback(
        pick_color_str(overrides.bg_color.as_deref(), selected_theme.bg_color),
        ColorValue::Solid(format!("#{}", default_theme.bg_color)),
    );
    let border_color = resolve_color_or_fallback(
        pick_color_str(overrides.border_color.as_deref(), default_border_color),
        ColorValue::Solid(format!("#{default_border_color}")),
    );

    let title_color = title_color.into_solid()?;
    let text_color = text_color.into_solid()?;
    let ring_color = ring_color.into_solid()?;
    let icon_color = icon_color.into_solid()?;
    let border_color = border_color.into_solid()?;

    Ok(CardColors {
        title_color,
        icon_color,
        text_color,
        bg_color: bg_color.into_background(),
        border_color,
        ring_color,
    })
}

fn pick_color_str<'a>(override_val: Option<&'a str>, theme_val: &'a str) -> &'a str {
    match override_val {
        Some(s) if !s.is_empty() => s,
        _ => theme_val,
    }
}

/// Encodes HTML-sensitive and BMP characters `0x00A0..=0x9999` not followed by `#`,
/// removing `\u{0008}` (`encodeHTML`).
pub fn encode_html(input: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{0008}' {
            continue;
        }
        let next_is_hash = chars.peek() == Some(&'#');
        let should_encode =
            !next_is_hash && matches!(ch, '<' | '>' | '&' | '\u{00A0}'..='\u{9999}');
        if should_encode {
            let code = u32::from(ch);
            let _ = write!(out, "&#{code};");
        } else {
            out.push(ch);
        }
    }
    out
}

/// Encodes HTML/XML markup characters (`<`, `>`, `&` not followed by `#`) while preserving
/// non-ASCII UTF-8 text (e.g. localized accessibility descriptions), removing `\u{0008}`.
pub(crate) fn encode_xml_text(input: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{0008}' {
            continue;
        }
        let next_is_hash = chars.peek() == Some(&'#');
        let should_encode = match ch {
            '<' | '>' => true,
            '&' => !next_is_hash,
            _ => false,
        };
        if should_encode {
            let code = u32::from(ch);
            let _ = write!(out, "&#{code};");
        } else {
            out.push(ch);
        }
    }
    out
}

/// Encodes HTML-sensitive characters and attribute quotes (`"`, `'`) for safe insertion into
/// quoted SVG/HTML attribute values.
pub fn encode_attribute(input: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{0008}' {
            continue;
        }
        let next_is_hash = chars.peek() == Some(&'#');
        let should_encode = match ch {
            '"' | '\'' | '<' | '>' => true,
            '&' | '\u{00A0}'..='\u{9999}' => !next_is_hash,
            _ => false,
        };
        if should_encode {
            let code = u32::from(ch);
            let _ = write!(out, "&#{code};");
        } else {
            out.push(ch);
        }
    }
    out
}

/// Replaces `:word:` emoji shortcodes using `emoji-name-map` (`parseEmojis`).
///
/// # Errors
/// Returns [`CardError`] with [`ErrorKind::EmptyEmojiInput`](crate::error::ErrorKind::EmptyEmojiInput)
/// when `input` is empty.
pub fn parse_emojis(input: &str) -> Result<String, CardError> {
    if input.is_empty() {
        return Err(CardError::custom(
            crate::error::ErrorKind::EmptyEmojiInput,
            "[parseEmoji]: str argument not provided",
            None,
        ));
    }

    // Match JS `/:\w+:/gm` which matches ASCII `[A-Za-z0-9_]+` bounded by `:`.
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b':' {
                let token = &input[i..=j];
                if let Some(emoji) = crate::assets::emoji::emoji_for_name(token) {
                    out.push_str(emoji);
                }
                i = j + 1;
                continue;
            }
        }
        // Safe UTF-8 char step from current index `i`.
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok(out)
}

/// Parses `"true"` / `"false"` (case-insensitive) into `Some(bool)`, otherwise `None`.
pub fn parse_boolean(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// Splits a comma-separated query string into parts, returning empty `Vec` on empty/missing input.
pub fn parse_array(input: Option<&str>) -> Vec<String> {
    match input {
        Some(s) if !s.is_empty() => s.split(',').map(ToOwned::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// Parses a base-10 integer prefix matching JS `parseInt(s, 10)` (`"12px"` -> `Some(12)`).
pub fn parse_js_int(input: &str) -> Option<i64> {
    let trimmed = input.trim_start();
    let (sign, rest) = if let Some(r) = trimmed.strip_prefix('-') {
        (-1_i64, r)
    } else if let Some(r) = trimmed.strip_prefix('+') {
        (1_i64, r)
    } else {
        (1_i64, trimmed)
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|n| n.saturating_mul(sign))
}

/// Clamps an optional `f64` between `[min, max]`, falling back to `min` when `None` or `NaN`.
pub fn clamp_value(value: Option<f64>, min: f64, max: f64) -> f64 {
    let Some(v) = value else {
        return min;
    };
    if !v.is_finite() {
        // Mirrors `Number.isNaN(parseInt(Infinity, 10))` -> `true` -> `min`.
        return min;
    }
    v.min(max).max(min)
}

/// Lowercases and trims ASCII/Unicode whitespace (`lowercaseTrim`).
pub fn lowercase_trim(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Splits `items` into chunks of size `per_chunk` (supports fractional `per_chunk` like `len / 2.0`).
pub fn chunk_array<T: Clone>(items: &[T], per_chunk: f64) -> Vec<Vec<T>> {
    if items.is_empty()
        || per_chunk.is_nan()
        || per_chunk <= 0.0
        || (per_chunk.is_finite() && per_chunk < 0.5)
    {
        return Vec::new();
    }
    if per_chunk.is_infinite() {
        return vec![items.to_vec()];
    }
    let mut chunks: Vec<Vec<T>> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        #[expect(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "mirrors JS Math.floor(index / perChunk) for slice indexing"
        )]
        let chunk_index = ((index as f64) / per_chunk).floor() as usize;
        while chunks.len() <= chunk_index {
            chunks.push(Vec::new());
        }
        chunks[chunk_index].push(item.clone());
    }
    chunks
}

/// Formats `num` with `k` suffix (`kFormatter`).
///
/// Mirrors JS `kFormatter(num, precision)`: numbers with `|num| < 1000` and no
/// `precision` format without `k`, otherwise divide by `1000` with optional precision.
pub fn k_formatter(num: f64, precision: Option<usize>) -> String {
    let abs = num.abs();
    // JS `Math.sign(-0.0)` is `-0.0`, `Math.sign(0.0)` is `0.0`, `Math.sign(NaN)` is `NaN`.
    let sign = if num.is_nan() {
        f64::NAN
    } else if num == 0.0 {
        num
    } else if num < 0.0 {
        -1.0
    } else {
        1.0
    };

    if let Some(prec) = precision {
        let scaled = sign * (abs / 1000.0);
        return format!("{}k", js_to_fixed(scaled, prec));
    }

    if abs < 1000.0 {
        // JS returns `sign * abs` as a Number; when interpolated in templates `-0` renders `"0"`.
        return format_js_number(sign * abs);
    }

    let rounded = js_to_fixed(abs / 1000.0, 1);
    let parsed = rounded.parse::<f64>().unwrap_or(abs / 1000.0);
    format!("{}k", format_js_number(sign * parsed))
}

/// Converts a byte count into base-1024 human-readable units (`formatBytes`).
///
/// # Errors
/// Returns [`CardError`] with [`ErrorKind::InvalidByteSize`](crate::error::ErrorKind::InvalidByteSize)
/// if `bytes < 0.0` or exceeds `"EB"`.
pub fn format_bytes(bytes: f64) -> Result<String, CardError> {
    const SIZES: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    const BASE: f64 = 1024.0;

    if bytes < 0.0 {
        return Err(CardError::custom(
            crate::error::ErrorKind::InvalidByteSize,
            "Bytes must be a non-negative number",
            None,
        ));
    }

    if bytes == 0.0 {
        return Ok("0 B".to_owned());
    }

    let raw_i = (bytes.ln() / BASE.ln()).floor();
    if raw_i < 0.0 {
        return Err(CardError::custom(
            crate::error::ErrorKind::InvalidByteSize,
            "Bytes is too large to convert to a human-readable string",
            None,
        ));
    }
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "raw_i is finite and >= 0; checked against SIZES.len()"
    )]
    let idx = raw_i as usize;
    let Some(unit) = SIZES.get(idx) else {
        return Err(CardError::custom(
            crate::error::ErrorKind::InvalidByteSize,
            "Bytes is too large to convert to a human-readable string",
            None,
        ));
    };

    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "idx < 7 fits in i32"
    )]
    let scaled = bytes / BASE.powi(idx as i32);
    Ok(format!("{} {unit}", js_to_fixed(scaled, 1)))
}

/// Checks whether a char matches JS `\s` or `\u200B` (zero-width space), matching `word-wrap@1.2.5`.
fn is_wrap_ws_or_zwsp(ch: char) -> bool {
    ch == '\u{200B}' || ch.is_whitespace()
}

/// Checks whether a char matches JS `.` in a non-dotAll regex (`[^\n\r\u2028\u2029]`).
const fn is_js_dot(ch: char) -> bool {
    !matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Implements `word-wrap@1.2.5` matching `/.\{1,width\}([\s\u200B]+|$)|[^\s\u200B]+?([\s\u200B]+|$)/g`
/// over UTF-16 code units, with default `indent = "  "`.
fn word_wrap_js(input: &str, width: usize) -> String {
    let width = if width == 0 { 50 } else { width };
    let chars: Vec<(usize, char, usize)> = input
        .char_indices()
        .map(|(byte_idx, ch)| (byte_idx, ch, ch.len_utf16()))
        .collect();

    let mut matches: Vec<String> = Vec::new();
    let mut pos = 0_usize;

    while pos < chars.len() {
        // Branch 1: `.{1,width}([\s\u200B]+|$)`
        // Find maximal prefix of JS-dot chars starting at `pos` whose total UTF-16 length <= `width`,
        // or if a surrogate pair would cross `width` (since JS `.` matches a single UTF-16 code unit,
        // wait: in JS without `/u` flag, `.` matches a UTF-16 code unit; if a surrogate pair sits
        // at UTF-16 offset `width - 1`, `.{1,width}` can take just the high surrogate if followed
        // by ws? No, a low surrogate is never ws/end-of-string! So `.{1,width}` only succeeds when
        // followed by `[\s\u200B]+` or end of string, which is always on a scalar boundary!).
        let mut max_dot_end = pos;
        let mut utf16_len = 0_usize;
        while max_dot_end < chars.len() {
            let (_, ch, u16) = chars[max_dot_end];
            if !is_js_dot(ch) || utf16_len + u16 > width {
                break;
            }
            utf16_len += u16;
            max_dot_end += 1;
        }

        let mut found_match = false;
        // Backtrack `k` from `max_dot_end` down to `pos + 1` (greedy `.{1,width}`).
        if max_dot_end > pos {
            for k in (pos + 1..=max_dot_end).rev() {
                if k == chars.len() {
                    let start_byte = chars[pos].0;
                    matches.push(input[start_byte..].to_owned());
                    pos = chars.len();
                    found_match = true;
                    break;
                }
                if is_wrap_ws_or_zwsp(chars[k].1) {
                    let mut end = k;
                    while end < chars.len() && is_wrap_ws_or_zwsp(chars[end].1) {
                        end += 1;
                    }
                    let start_byte = chars[pos].0;
                    let end_byte = if end < chars.len() {
                        chars[end].0
                    } else {
                        input.len()
                    };
                    matches.push(input[start_byte..end_byte].to_owned());
                    pos = end;
                    found_match = true;
                    break;
                }
            }
        }

        if found_match {
            continue;
        }

        // Branch 2: `[^\s\u200B]+?([\s\u200B]+|$)`
        // Advance at least 1 char (non-ws/zwsp) until ws/zwsp or end.
        // Note: if `chars[pos]` IS a non-dot newline (`\n`, `\r`, `\u{2028}`, `\u{2029}`),
        // it IS `\s`, so `[^\s\u200B]+?` cannot match! Wait: in JS, `\n` does NOT match `.` AND
        // does NOT match `[^\s\u200B]`, so regex advances past `\n` without matching!
        if is_wrap_ws_or_zwsp(chars[pos].1) {
            pos += 1;
            continue;
        }

        let mut end = pos + 1;
        while end < chars.len() && !is_wrap_ws_or_zwsp(chars[end].1) {
            end += 1;
        }
        while end < chars.len() && is_wrap_ws_or_zwsp(chars[end].1) {
            end += 1;
        }
        let start_byte = chars[pos].0;
        let end_byte = if end < chars.len() {
            chars[end].0
        } else {
            input.len()
        };
        matches.push(input[start_byte..end_byte].to_owned());
        pos = end;
    }

    let indent = "  ";
    let newline = "\n  ";
    let joined = matches
        .into_iter()
        .map(|line| {
            if let Some(stripped) = line.strip_suffix('\n') {
                stripped.to_owned()
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join(newline);
    format!("{indent}{joined}")
}

/// Wraps text across multiple lines matching `wrapTextMultiline` (`word-wrap@1.2.5` + Chinese comma split).
pub fn wrap_text_multiline(text: &str, width: usize, max_lines: usize) -> Vec<String> {
    const FULL_WIDTH_COMMA: char = '，';
    let encoded = encode_html(text);
    let wrapped: Vec<String> = if encoded.contains(FULL_WIDTH_COMMA) {
        encoded
            .split(FULL_WIDTH_COMMA)
            .map(ToOwned::to_owned)
            .collect()
    } else {
        word_wrap_js(&encoded, width)
            .split('\n')
            .map(ToOwned::to_owned)
            .collect()
    };

    let mut lines: Vec<String> = wrapped
        .iter()
        .take(max_lines)
        .map(|line| line.trim().to_owned())
        .collect();

    if wrapped.len() > max_lines && max_lines > 0 {
        lines[max_lines - 1].push_str("...");
    }

    lines.into_iter().filter(|l| !l.is_empty()).collect()
}

/// Estimates rendered text width using the exact `Segoe UI` ASCII character width table (`measureText`).
pub fn measure_text(text: &str, font_size: f64) -> f64 {
    #[rustfmt::skip]
    const WIDTHS: [f64; 127] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.279_687_5, 0.276_562_5,
        0.354_687_5, 0.554_687_5, 0.554_687_5, 0.889_062_5, 0.665_625, 0.190_625,
        0.332_812_5, 0.332_812_5, 0.389_062_5, 0.582_812_5, 0.276_562_5, 0.332_812_5,
        0.276_562_5, 0.301_562_5, 0.554_687_5, 0.554_687_5, 0.554_687_5, 0.554_687_5,
        0.554_687_5, 0.554_687_5, 0.554_687_5, 0.554_687_5, 0.554_687_5, 0.554_687_5,
        0.276_562_5, 0.276_562_5, 0.584_375, 0.582_812_5, 0.584_375, 0.554_687_5,
        1.014_062_5, 0.665_625, 0.665_625, 0.721_875, 0.721_875, 0.665_625,
        0.609_375, 0.776_562_5, 0.721_875, 0.276_562_5, 0.5, 0.665_625,
        0.554_687_5, 0.832_812_5, 0.721_875, 0.776_562_5, 0.665_625, 0.776_562_5,
        0.721_875, 0.665_625, 0.609_375, 0.721_875, 0.665_625, 0.943_75,
        0.665_625, 0.665_625, 0.609_375, 0.276_562_5, 0.354_687_5, 0.276_562_5,
        0.476_562_5, 0.554_687_5, 0.332_812_5, 0.554_687_5, 0.554_687_5, 0.5,
        0.554_687_5, 0.554_687_5, 0.276_562_5, 0.554_687_5, 0.554_687_5, 0.221_875,
        0.240_625, 0.5, 0.221_875, 0.832_812_5, 0.554_687_5, 0.554_687_5,
        0.554_687_5, 0.554_687_5, 0.332_812_5, 0.5, 0.276_562_5, 0.554_687_5,
        0.5, 0.721_875, 0.5, 0.5, 0.5, 0.354_687_5, 0.259_375, 0.353_125, 0.589_062_5,
    ];
    const AVG: f64 = 0.527_927_631_578_947_1;

    // Note: JS `reduce` throws TypeError on empty string; returning 0.0 avoids crashing.
    let sum: f64 = text
        .encode_utf16()
        .map(|code| {
            let idx = usize::from(code);
            WIDTHS.get(idx).copied().unwrap_or(AVG)
        })
        .sum();
    sum * font_size
}

/// Computes rounded difference in whole minutes `(d1 - d2)` (`dateDiff`).
pub fn date_diff_minutes(
    d1: chrono::DateTime<chrono::Utc>,
    d2: chrono::DateTime<chrono::Utc>,
) -> i64 {
    let diff_ms = (d1 - d2).num_milliseconds();
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "epoch millisecond delta fits safely within exact f64 significand for human dates"
    )]
    let mins = (diff_ms as f64) / 60_000.0;
    // JS `Math.round(x)` equals `(x + 0.5).floor()`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "minute diff fits cleanly in i64"
    )]
    {
        (mins + 0.5).floor() as i64
    }
}

/// Formats an `f64` using JS `Number.prototype.toFixed(digits)` semantics (preserving `"-0"`).
pub fn js_to_fixed(value: f64, digits: usize) -> String {
    let digits = digits.min(100);
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        };
    }
    let abs = value.abs();
    if abs >= 1e21 {
        return format_js_number(value);
    }

    // ECMA-262 Number.prototype.toFixed(f) operates on the exact IEEE-754 value, not decimal
    // approximation, and rounds half away from zero (`floor(abs * 10^f + 0.5)`).
    // For values in our domain (up to `digits <= 100` and `abs < 1e21`), extracting the exact
    // decimal digits of `abs` gives 100% ECMA-262 parity including `-0.0` vs `-1e-10` -> `"-0"`.
    //
    // Note: in ECMA-262, `-0.0` has `value == 0.0` so `toFixed` emits `"0"` / `"0.00"` (NOT `"-0"`),
    // whereas negative tiny nonzero values like `-0.001` rounding to `0` emit `"-0"` / `"-0.0"`.
    let is_negative_nonzero = value < 0.0;
    let formatted_abs = format_abs_to_fixed_exact(abs, digits);

    if is_negative_nonzero {
        format!("-{formatted_abs}")
    } else {
        formatted_abs
    }
}

/// Truncates `s` to at most `max_units` UTF-16 code units, appending `"..."` if exceeded.
pub(crate) fn truncate_utf16_with_ellipsis(s: &str, max_units: usize) -> String {
    let mut units = 0_usize;
    let mut byte_end = s.len();
    let mut exceeded = false;
    for (idx, ch) in s.char_indices() {
        let ch_units = ch.len_utf16();
        if units + ch_units > max_units {
            byte_end = idx;
            exceeded = true;
            break;
        }
        units += ch_units;
    }
    if exceeded {
        format!("{}...", &s[..byte_end])
    } else {
        s.to_owned()
    }
}

/// Exact decimal representation of a finite non-negative `f64 < 1e21` rounded half-away-from-zero
/// at `digits` fractional places, matching ECMA-262 `Number.prototype.toFixed`.
fn format_abs_to_fixed_exact(abs: f64, digits: usize) -> String {
    if abs == 0.0 {
        return if digits == 0 {
            "0".to_owned()
        } else {
            format!("0.{}", "0".repeat(digits))
        };
    }

    // Decompose IEEE-754 `abs = mant * 2^exp` with `mant: u64` (53-bit significand).
    let bits = abs.to_bits();
    let exp_bits = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let frac_bits = bits & ((1_u64 << 52) - 1);
    let (mant, exp2) = if exp_bits == 0 {
        (frac_bits, 1 - 1023 - 52)
    } else {
        (frac_bits | (1_u64 << 52), exp_bits - 1023 - 52)
    };

    // We need `round(mant * 2^exp2 * 10^digits)`.
    // Represent exact rational `mant * 2^exp2 * 10^digits = num / den` using base-10^9 big uints.
    let (mut num, den) = exact_scaled_rational(mant, exp2, digits);
    let mut int_digits = big_div_round_half_up(&mut num, &den);

    // Format integer digits `int_digits` with `digits` trailing fractional digits.
    if digits == 0 {
        return big_to_decimal(&int_digits);
    }

    let mut s = big_to_decimal(&int_digits);
    let _ = &mut int_digits;
    if s.len() <= digits {
        let zeros = "0".repeat(digits + 1 - s.len());
        s.insert_str(0, &zeros);
    }
    let split = s.len() - digits;
    format!("{}.{}", &s[..split], &s[split..])
}

/// Base `10^9` big unsigned integer (little-endian limbs).
const LIMB_BASE: u64 = 1_000_000_000;

fn big_from_u64(mut v: u64) -> Vec<u32> {
    if v == 0 {
        return vec![0];
    }
    let mut limbs = Vec::new();
    while v > 0 {
        limbs.push(u32::try_from(v % LIMB_BASE).unwrap_or(0));
        v /= LIMB_BASE;
    }
    limbs
}

fn big_mul_u64(a: &mut Vec<u32>, m: u64) {
    let mut carry: u64 = 0;
    for limb in a.iter_mut() {
        let prod = u64::from(*limb) * m + carry;
        *limb = u32::try_from(prod % LIMB_BASE).unwrap_or(0);
        carry = prod / LIMB_BASE;
    }
    while carry > 0 {
        limbs_push(a, u32::try_from(carry % LIMB_BASE).unwrap_or(0));
        carry /= LIMB_BASE;
    }
}

fn limbs_push(a: &mut Vec<u32>, v: u32) {
    a.push(v);
}

fn big_mul_pow2(a: &mut Vec<u32>, mut pow2: u32) {
    while pow2 >= 30 {
        big_mul_u64(a, 1_u64 << 30);
        pow2 -= 30;
    }
    if pow2 > 0 {
        big_mul_u64(a, 1_u64 << pow2);
    }
}

fn big_mul_pow5(a: &mut Vec<u32>, mut pow5: u32) {
    while pow5 >= 12 {
        big_mul_u64(a, 5_u64.pow(12));
        pow5 -= 12;
    }
    if pow5 > 0 {
        big_mul_u64(a, 5_u64.pow(pow5));
    }
}

fn big_trim(a: &mut Vec<u32>) {
    while a.len() > 1 && a.last() == Some(&0) {
        a.pop();
    }
}

fn big_cmp(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for (x, y) in a.iter().rev().zip(b.iter().rev()) {
        if x != y {
            return x.cmp(y);
        }
    }
    std::cmp::Ordering::Equal
}

fn big_add_u32(a: &mut Vec<u32>, mut carry: u32) {
    for limb in a.iter_mut() {
        if carry == 0 {
            break;
        }
        let sum = u64::from(*limb) + u64::from(carry);
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "sum % 10^9 < 2^30 fits in u32"
        )]
        {
            *limb = (sum % LIMB_BASE) as u32;
            carry = (sum / LIMB_BASE) as u32;
        }
    }
    if carry > 0 {
        a.push(carry);
    }
}

fn big_sub_in_place(a: &mut Vec<u32>, b: &[u32]) {
    let mut borrow: i64 = 0;
    for (i, limb) in a.iter_mut().enumerate() {
        let b_limb = i64::from(b.get(i).copied().unwrap_or(0));
        let mut diff = i64::from(*limb) - b_limb - borrow;
        if diff < 0 {
            #[expect(
                clippy::as_conversions,
                clippy::cast_possible_wrap,
                reason = "LIMB_BASE = 10^9 fits in i64"
            )]
            {
                diff += LIMB_BASE as i64;
            }
            borrow = 1;
        } else {
            borrow = 0;
        }
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "0 <= diff < 10^9"
        )]
        {
            *limb = diff as u32;
        }
    }
    big_trim(a);
}

fn big_mul_u32_slice(a: &[u32], m: u32) -> Vec<u32> {
    let mut out = a.to_vec();
    big_mul_u64(&mut out, u64::from(m));
    big_trim(&mut out);
    out
}

/// Computes `mant * 2^exp2 * 10^digits = num / den` with exact integers.
fn exact_scaled_rational(mant: u64, exp2: i32, digits: usize) -> (Vec<u32>, Vec<u32>) {
    let mut num = big_from_u64(mant);
    let mut den = vec![1_u32];

    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "digits is small (<= 100)"
    )]
    let d_i32 = digits.min(100) as i32;
    // 10^d = 2^d * 5^d
    let total_pow2 = exp2 + d_i32;
    if total_pow2 >= 0 {
        #[expect(
            clippy::as_conversions,
            clippy::cast_sign_loss,
            reason = "checked >= 0"
        )]
        big_mul_pow2(&mut num, total_pow2 as u32);
    } else {
        #[expect(clippy::as_conversions, clippy::cast_sign_loss, reason = "checked < 0")]
        big_mul_pow2(&mut den, (-total_pow2) as u32);
    }

    if d_i32 > 0 {
        #[expect(clippy::as_conversions, clippy::cast_sign_loss, reason = "checked > 0")]
        big_mul_pow5(&mut num, d_i32 as u32);
    }

    big_trim(&mut num);
    big_trim(&mut den);
    (num, den)
}

/// Computes `floor(num / den + 0.5)` using schoolbook limb division (`2 * rem >= den`).
fn big_div_round_half_up(num: &mut [u32], den: &[u32]) -> Vec<u32> {
    if den.len() == 1 && den[0] == 1 {
        return num.to_vec();
    }

    let mut q = vec![0_u32; num.len()];
    let mut rem = vec![0_u32];

    for i in (0..num.len()).rev() {
        // rem = rem * 10^9 + num[i]
        if rem.len() == 1 && rem[0] == 0 {
            rem[0] = num[i];
        } else {
            rem.insert(0, num[i]);
        }
        big_trim(&mut rem);

        if big_cmp(&rem, den) == std::cmp::Ordering::Less {
            q[i] = 0;
            continue;
        }

        // Binary search quotient digit in 1..LIMB_BASE
        let mut lo: u32 = 1;
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            reason = "LIMB_BASE - 1 fits in u32"
        )]
        let mut hi: u32 = (LIMB_BASE - 1) as u32;
        let mut best: u32 = 0;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let prod = big_mul_u32_slice(den, mid);
            match big_cmp(&prod, &rem) {
                std::cmp::Ordering::Less | std::cmp::Ordering::Equal => {
                    best = mid;
                    lo = mid + 1;
                }
                std::cmp::Ordering::Greater => {
                    hi = mid - 1;
                }
            }
        }
        q[i] = best;
        if best > 0 {
            let prod = big_mul_u32_slice(den, best);
            big_sub_in_place(&mut rem, &prod);
        }
    }

    big_trim(&mut q);
    // Round half away from zero: if 2 * rem >= den, increment q.
    big_mul_u64(&mut rem, 2);
    if big_cmp(&rem, den) != std::cmp::Ordering::Less {
        big_add_u32(&mut q, 1);
    }
    q
}

fn big_to_decimal(a: &[u32]) -> String {
    use std::fmt::Write as _;

    let Some((&most_sig, rest)) = a.split_last() else {
        return "0".to_owned();
    };
    let mut s = most_sig.to_string();
    for &limb in rest.iter().rev() {
        let _ = write!(s, "{limb:09}");
    }
    s
}

/// Formats an `f64` matching JS `String(n)` shortest decimal formatting (e.g. `100` not `100.0`).
pub fn format_js_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        };
    }
    if value == 0.0 {
        return "0".to_owned();
    }

    let neg = value < 0.0;
    let abs = value.abs();

    // Rust's `f64::to_string()` uses Ryū (shortest decimal representation that roundtrips to IEEE-754).
    // Differences from ECMA-262 `Number::toString` (base 10):
    // 1. JS switches to scientific notation at `abs < 1e-6` or `abs >= 1e21`, emitting `e+N`/`e-N`.
    // 2. Rust `abs.to_string()` prints fixed-point for `1e-4 <= abs < 1e21`? Let's verify & normalize!
    // In fact, Rust `{:e}` always outputs `<digits>e<exp>` using Ryū shortest digits!
    // We can obtain exact `(digits, exp10)` from `format!("{abs:e}")` and format per ECMA-262 rules!
    let sci = format!("{abs:e}");
    let (mant_str, exp_str) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp10: i32 = exp_str.parse().unwrap_or(0);
    let mut digits = String::with_capacity(mant_str.len());
    for ch in mant_str.chars() {
        if ch != '.' {
            digits.push(ch);
        }
    }
    // `n` in ECMA-262 Number::toString: `abs = 0.{digits} * 10^n` -> `n = exp10 + 1`.
    let n = exp10 + 1;
    let k = digits.len();
    let k_i32 = i32::try_from(k).unwrap_or(i32::MAX);

    let body = if k_i32 <= n && n <= 21 {
        let n_usize = usize::try_from(n).unwrap_or(0);
        let zeros = "0".repeat(n_usize - k);
        format!("{digits}{zeros}")
    } else if 0 < n && n <= 21 {
        let split = usize::try_from(n).unwrap_or(0);
        format!("{}.{}", &digits[..split], &digits[split..])
    } else if -6 < n && n <= 0 {
        let zeros = "0".repeat(usize::try_from(-n).unwrap_or(0));
        format!("0.{zeros}{digits}")
    } else if k == 1 {
        let sign_ch = if n > 0 { "+" } else { "" };
        format!("{digits}e{sign_ch}{}", n - 1)
    } else {
        let sign_ch = if n > 0 { "+" } else { "" };
        format!("{}.{}e{sign_ch}{}", &digits[..1], &digits[1..], n - 1)
    };

    if neg { format!("-{body}") } else { body }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_hex_color() {
        assert!(!is_valid_hex_color(""));
        assert!(is_valid_hex_color("fff"));
        assert!(is_valid_hex_color("ffff"));
        assert!(!is_valid_hex_color("fffff"));
        assert!(is_valid_hex_color("ffffff"));
        assert!(!is_valid_hex_color("fffffff"));
        assert!(is_valid_hex_color("ffffffff"));
        assert!(!is_valid_hex_color("#fff"));
        assert!(!is_valid_hex_color("ggg"));
    }

    #[test]
    fn test_is_valid_gradient() {
        assert!(is_valid_gradient(&["35", "fff", "000"]));
        assert!(is_valid_gradient(&["-45.5", "fff", "000"]));
        assert!(!is_valid_gradient(&["invalid", "fff", "000"]));
        assert!(!is_valid_gradient(&["NaN", "fff", "000"]));
        assert!(!is_valid_gradient(&["Infinity", "fff", "000"]));
        assert!(!is_valid_gradient(&["35", "fff"]));
        assert!(!is_valid_gradient(&["35", "fff", "zzz"]));
    }

    #[test]
    fn test_encode_html_parity() {
        assert_eq!(
            encode_html("<html>hello world<,.#4^&^@%!))"),
            "&#60;html&#62;hello world&#60;,.#4^&#38;^@%!))"
        );
        assert_eq!(
            encode_html("a💩b\u{0008}c<#&<#\u{00a0}\u{9999}\u{999a}"),
            "a💩bc<#&#38;<#&#160;&#39321;馚"
        );
        // Idempotent on already-encoded entities because `&` before `#` is untouched.
        assert_eq!(
            encode_html(&encode_html("<html>&foo")),
            "&#60;html&#62;&#38;foo"
        );
    }

    #[test]
    fn test_encode_attribute_and_xml_text() {
        assert_eq!(
            encode_attribute(r#"Rust" onmouseover='alert(1)' <tag>&foo"#),
            "Rust&#34; onmouseover=&#39;alert(1)&#39; &#60;tag&#62;&#38;foo"
        );
        assert_eq!(encode_attribute("TypeScript"), "TypeScript");
        assert_eq!(encode_attribute("C++"), "C++");
        assert_eq!(encode_attribute("C#"), "C#");

        assert_eq!(
            encode_xml_text("スターされた数: 100 & <script>"),
            "スターされた数: 100 &#38; &#60;script&#62;"
        );
        assert_eq!(
            sanitize_hex_color("#3572A5", "#858585"),
            "#3572A5"
        );
        assert_eq!(
            sanitize_hex_color("#333", "#858585"),
            "#333"
        );
        assert_eq!(
            sanitize_hex_color(r##"#fff"/><script>alert(1)</script>"##, "#858585"),
            "#858585"
        );
        assert_eq!(sanitize_hex_color("fff", "#858585"), "#858585");
    }

    #[test]
    fn test_ops_helpers() {
        // parseBoolean
        assert_eq!(parse_boolean("true"), Some(true));
        assert_eq!(parse_boolean("false"), Some(false));
        assert_eq!(parse_boolean("True"), Some(true));
        assert_eq!(parse_boolean("False"), Some(false));
        assert_eq!(parse_boolean("TRUE"), Some(true));
        assert_eq!(parse_boolean("FALSE"), Some(false));
        assert_eq!(parse_boolean("1"), None);
        assert_eq!(parse_boolean("0"), None);
        assert_eq!(parse_boolean(""), None);

        // parseArray
        assert_eq!(parse_array(Some("a,b,c")), vec!["a", "b", "c"]);
        assert_eq!(parse_array(Some("a, b, c")), vec!["a", " b", " c"]);
        assert_eq!(parse_array(Some("")), Vec::<String>::new());
        assert_eq!(parse_array(None), Vec::<String>::new());

        // clampValue
        assert_eq!(clamp_value(Some(5.0), 1.0, 10.0), 5.0);
        assert_eq!(clamp_value(Some(0.0), 1.0, 10.0), 1.0);
        assert_eq!(clamp_value(Some(15.0), 1.0, 10.0), 10.0);
        assert_eq!(clamp_value(Some(89.38), 2.0, 100.0), 89.38);
        assert_eq!(clamp_value(Some(f64::NAN), 2.0, 5.0), 2.0);
        assert_eq!(clamp_value(Some(f64::INFINITY), 2.0, 100.0), 2.0);
        assert_eq!(clamp_value(None, 2.0, 5.0), 2.0);

        // parse_js_int
        assert_eq!(parse_js_int("12px"), Some(12));
        assert_eq!(parse_js_int("  -42abc"), Some(-42));
        assert_eq!(parse_js_int("abc"), None);

        // lowercaseTrim
        assert_eq!(lowercase_trim("  Hello World  "), "hello world");
        assert_eq!(lowercase_trim("already lower"), "already lower");

        // chunkArray
        assert_eq!(
            chunk_array(&[1, 2, 3, 4, 5], 2.0),
            vec![vec![1, 2], vec![3, 4], vec![5]]
        );
        assert_eq!(
            chunk_array(&[1, 2, 3, 4, 5], 1.0),
            vec![vec![1], vec![2], vec![3], vec![4], vec![5]]
        );
        assert_eq!(
            chunk_array(&[1, 2, 3, 4, 5], 10.0),
            vec![vec![1, 2, 3, 4, 5]]
        );
        assert_eq!(
            chunk_array(&[1, 2, 3, 4, 5], 2.5),
            vec![vec![1, 2, 3], vec![4, 5]]
        );
        assert_eq!(chunk_array(&[1, 2, 3, 4, 5], 0.0), Vec::<Vec<i32>>::new());
        assert_eq!(chunk_array(&[1, 2, 3], 1e-300), Vec::<Vec<i32>>::new());
        assert_eq!(chunk_array(&[1, 2], f64::INFINITY), vec![vec![1, 2]]);
    }

    #[test]
    fn test_parse_emojis() {
        assert_eq!(parse_emojis("Hello :nonexistent:").unwrap(), "Hello ");
        let heart = parse_emojis("I :heart: OSS").unwrap();
        assert!(!heart.contains(":heart:"));
        assert!(heart.starts_with("I "));
        assert!(heart.ends_with(" OSS"));

        // Non-word tokens (`-`, `+`) pass through untouched per `/:\w+:/gm`.
        let quirks = parse_emojis(":flag-us: :+1: :heart: :nope:").unwrap();
        assert!(quirks.starts_with(":flag-us: :+1: "));
        assert!(quirks.ends_with(' '));

        let err = parse_emojis("").unwrap_err();
        assert!(err.message().contains("parseEmoji"));
    }

    #[test]
    fn test_date_diff_minutes() {
        let a = chrono::DateTime::parse_from_rfc3339("2020-01-01T00:10:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let b = chrono::DateTime::parse_from_rfc3339("2020-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(date_diff_minutes(a, b), 10);

        let c = chrono::DateTime::parse_from_rfc3339("2020-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let d = chrono::DateTime::parse_from_rfc3339("2020-01-01T00:10:30Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(date_diff_minutes(c, d), -10);
    }

    #[test]
    fn test_k_formatter() {
        // default
        assert_eq!(k_formatter(1.0, None), "1");
        assert_eq!(k_formatter(-1.0, None), "-1");
        assert_eq!(k_formatter(500.0, None), "500");
        assert_eq!(k_formatter(1000.0, None), "1k");
        assert_eq!(k_formatter(1200.0, None), "1.2k");
        assert_eq!(k_formatter(1999.0, None), "2k");
        assert_eq!(k_formatter(-1999.0, None), "-2k");
        assert_eq!(k_formatter(10000.0, None), "10k");
        assert_eq!(k_formatter(12345.0, None), "12.3k");
        assert_eq!(k_formatter(99900.0, None), "99.9k");
        assert_eq!(k_formatter(9_900_000.0, None), "9900k");

        // 0 precision
        assert_eq!(k_formatter(1.0, Some(0)), "0k");
        assert_eq!(k_formatter(-1.0, Some(0)), "-0k");
        assert_eq!(k_formatter(500.0, Some(0)), "1k");
        assert_eq!(k_formatter(1000.0, Some(0)), "1k");
        assert_eq!(k_formatter(1200.0, Some(0)), "1k");
        assert_eq!(k_formatter(10000.0, Some(0)), "10k");
        assert_eq!(k_formatter(12345.0, Some(0)), "12k");
        assert_eq!(k_formatter(99000.0, Some(0)), "99k");
        assert_eq!(k_formatter(99900.0, Some(0)), "100k");
        assert_eq!(k_formatter(9_900_000.0, Some(0)), "9900k");

        // 1 precision
        assert_eq!(k_formatter(1.0, Some(1)), "0.0k");
        assert_eq!(k_formatter(-1.0, Some(1)), "-0.0k");
        assert_eq!(k_formatter(500.0, Some(1)), "0.5k");
        assert_eq!(k_formatter(1000.0, Some(1)), "1.0k");
        assert_eq!(k_formatter(1200.0, Some(1)), "1.2k");
        assert_eq!(k_formatter(10000.0, Some(1)), "10.0k");
        assert_eq!(k_formatter(12345.0, Some(1)), "12.3k");
        assert_eq!(k_formatter(99900.0, Some(1)), "99.9k");
        assert_eq!(k_formatter(9_900_000.0, Some(1)), "9900.0k");

        // 2 precision
        assert_eq!(k_formatter(1.0, Some(2)), "0.00k");
        assert_eq!(k_formatter(-1.0, Some(2)), "-0.00k");
        assert_eq!(k_formatter(500.0, Some(2)), "0.50k");
        assert_eq!(k_formatter(1000.0, Some(2)), "1.00k");
        assert_eq!(k_formatter(1200.0, Some(2)), "1.20k");
        assert_eq!(k_formatter(10000.0, Some(2)), "10.00k");
        assert_eq!(k_formatter(12345.0, Some(2)), "12.35k");
        assert_eq!(k_formatter(99900.0, Some(2)), "99.90k");
        assert_eq!(k_formatter(9_900_000.0, Some(2)), "9900.00k");

        // IEEE-754 V8 toFixed tie edge cases
        assert_eq!(k_formatter(1050.0, Some(1)), "1.1k");
        assert_eq!(k_formatter(1150.0, Some(1)), "1.1k");
        assert_eq!(k_formatter(1250.0, Some(1)), "1.3k");
        assert_eq!(k_formatter(1450.0, Some(1)), "1.4k");
        assert_eq!(k_formatter(1950.0, Some(1)), "1.9k");
        assert_eq!(k_formatter(0.0, Some(0)), "0k");
        assert_eq!(k_formatter(-0.0, Some(0)), "0k");
    }

    #[test]
    fn test_js_to_fixed_and_format_js_number() {
        assert_eq!(js_to_fixed(-0.001, 0), "-0");
        assert_eq!(js_to_fixed(-0.001, 1), "-0.0");
        assert_eq!(js_to_fixed(-0.0, 0), "0");
        assert_eq!(js_to_fixed(-0.0, 2), "0.00");
        assert_eq!(js_to_fixed(1.005, 2), "1.00");
        assert_eq!(js_to_fixed(8.005, 2), "8.01");
        assert_eq!(js_to_fixed(1.5, 0), "2");
        assert_eq!(js_to_fixed(2.5, 0), "3");
        assert_eq!(js_to_fixed(-1.5, 0), "-2");
        assert_eq!(js_to_fixed(-2.5, 0), "-3");
        assert_eq!(js_to_fixed(0.0005, 3), "0.001");
        assert_eq!(js_to_fixed(0.0045, 3), "0.004");
        assert_eq!(js_to_fixed(1e21, 2), "1e+21");
        let expected_100 = format!("1.5{}", "0".repeat(99));
        assert_eq!(js_to_fixed(1.5, 101), expected_100);
        assert_eq!(js_to_fixed(1.5, usize::MAX), expected_100);

        assert_eq!(format_js_number(5.0), "5");
        assert_eq!(format_js_number(-0.0), "0");
        assert_eq!(format_js_number(f64::NAN), "NaN");
        assert_eq!(format_js_number(f64::INFINITY), "Infinity");
        assert_eq!(format_js_number(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(format_js_number(1e-6), "0.000001");
        assert_eq!(format_js_number(1e-7), "1e-7");
        assert_eq!(format_js_number(1e20), "100000000000000000000");
        assert_eq!(format_js_number(1e21), "1e+21");
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0.0).unwrap(), "0 B");
        assert_eq!(format_bytes(100.0).unwrap(), "100.0 B");
        assert_eq!(format_bytes(1024.0).unwrap(), "1.0 KB");
        assert_eq!(format_bytes(1024.0 * 1024.0).unwrap(), "1.0 MB");
        assert_eq!(format_bytes(1024.0 * 1024.0 * 1024.0).unwrap(), "1.0 GB");
        assert_eq!(format_bytes(1024.0_f64.powi(4)).unwrap(), "1.0 TB");
        assert_eq!(format_bytes(1024.0_f64.powi(5)).unwrap(), "1.0 PB");
        assert_eq!(format_bytes(1024.0_f64.powi(6)).unwrap(), "1.0 EB");
        assert_eq!(format_bytes(1234.0 * 1024.0).unwrap(), "1.2 MB");
        assert_eq!(format_bytes(123.4 * 1024.0).unwrap(), "123.4 KB");

        assert!(format_bytes(-1.0).is_err());
        assert!(format_bytes(1024.0_f64.powi(7)).is_err());
    }

    #[test]
    fn test_wrap_text_multiline() {
        assert_eq!(
            wrap_text_multiline("Small text should not wrap", 59, 3),
            vec!["Small text should not wrap"]
        );
        assert_eq!(
            wrap_text_multiline("Hello world long long long text", 20, 3),
            vec!["Hello world long", "long long text"]
        );
        assert_eq!(
            wrap_text_multiline("Hello world long long long text", 10, 2),
            vec!["Hello", "world long..."]
        );

        let cn = wrap_text_multiline(
            "专门为刚开始刷题的同学准备的算法基地，没有最细只有更细，立志用动画将晦涩难懂的算法说的通俗易懂！",
            59,
            3,
        );
        assert_eq!(cn.len(), 3);
        assert_eq!(cn[0].len(), 18 * 8);

        assert_eq!(
            wrap_text_multiline("1234567890 ab cd ef", 10, 3),
            vec!["1234567890", "ab cd ef"]
        );
        assert_eq!(
            wrap_text_multiline("123456789012 34 56", 10, 3),
            vec!["123456789012", "34 56"]
        );
        assert_eq!(
            wrap_text_multiline("123456789💩 a bc", 12, 3),
            vec!["123456789💩", "a bc"]
        );
        assert_eq!(
            wrap_text_multiline("123456789💩 a bc", 13, 3),
            vec!["123456789💩 a", "bc"]
        );
        assert_eq!(
            wrap_text_multiline("123456789💩a b", 10, 3),
            vec!["123456789💩a", "b"]
        );
        assert_eq!(
            wrap_text_multiline("a\nb\nc\nd", 10, 3),
            vec!["a", "b", "c..."]
        );
        assert_eq!(wrap_text_multiline("a\n\nb\nc", 10, 3), vec!["a", "b..."]);
        assert_eq!(
            wrap_text_multiline("hello\u{200B}world foo bar", 10, 3),
            vec!["hello&#8203;world", "foo bar"]
        );
        assert_eq!(wrap_text_multiline("", 59, 3), Vec::<String>::new());
        assert_eq!(wrap_text_multiline("   ", 59, 3), Vec::<String>::new());
        assert_eq!(wrap_text_multiline("a\u{0008}b", 10, 3), vec!["ab"]);
    }

    #[test]
    fn test_measure_text() {
        assert!((measure_text("Hello", 10.0) - 22.750_000_000_000_004).abs() < 1e-12);
        assert!((measure_text("TypeScript", 11.0) - 52.473_437_5).abs() < 1e-12);
        assert!((measure_text("💩", 10.0) - 10.558_552_631_578_94).abs() < 1e-12);
        assert_eq!(measure_text("", 10.0), 0.0);
    }

    #[test]
    fn test_resolve_card_colors() {
        let colors = resolve_card_colors(&ColorOverrides {
            title_color: Some("f00".to_owned()),
            text_color: Some("0f0".to_owned()),
            ring_color: Some("0000ff".to_owned()),
            icon_color: Some("00f".to_owned()),
            bg_color: Some("fff".to_owned()),
            border_color: Some("fff".to_owned()),
            theme: Some("dark".to_owned()),
        })
        .unwrap();
        assert_eq!(
            colors,
            CardColors {
                title_color: "#f00".to_owned(),
                text_color: "#0f0".to_owned(),
                icon_color: "#00f".to_owned(),
                ring_color: "#0000ff".to_owned(),
                bg_color: Background::Solid("#fff".to_owned()),
                border_color: "#fff".to_owned(),
            }
        );

        let fallback = resolve_card_colors(&ColorOverrides {
            title_color: Some("invalidcolor".to_owned()),
            text_color: Some("0f0".to_owned()),
            icon_color: Some("00f".to_owned()),
            bg_color: Some("fff".to_owned()),
            border_color: Some("invalidColor".to_owned()),
            ring_color: None,
            theme: Some("dark".to_owned()),
        })
        .unwrap();
        assert_eq!(fallback.title_color, "#2f80ed");
        assert_eq!(fallback.ring_color, "#2f80ed");
        assert_eq!(fallback.border_color, "#e4e2e2");

        let dark_only = resolve_card_colors(&ColorOverrides {
            theme: Some("dark".to_owned()),
            ..ColorOverrides::default()
        })
        .unwrap();
        assert_eq!(dark_only.title_color, "#fff");
        assert_eq!(dark_only.text_color, "#9f9f9f");
        assert_eq!(dark_only.ring_color, "#fff");
        assert_eq!(dark_only.icon_color, "#79ff97");
        assert_eq!(dark_only.bg_color, Background::Solid("#151515".to_owned()));
        assert_eq!(dark_only.border_color, "#e4e2e2");

        let ring_from_title = resolve_card_colors(&ColorOverrides {
            title_color: Some("f00".to_owned()),
            text_color: Some("0f0".to_owned()),
            icon_color: Some("00f".to_owned()),
            bg_color: Some("fff".to_owned()),
            border_color: Some("fff".to_owned()),
            ring_color: None,
            theme: Some("dark".to_owned()),
        })
        .unwrap();
        assert_eq!(ring_from_title.ring_color, "#f00");

        let gradient = resolve_card_colors(&ColorOverrides {
            bg_color: Some("90,fff,000,f00".to_owned()),
            ..ColorOverrides::default()
        })
        .unwrap();
        assert_eq!(
            gradient.bg_color,
            Background::Gradient {
                angle: "90".to_owned(),
                stops: vec!["fff".to_owned(), "000".to_owned(), "f00".to_owned()],
            }
        );

        let err = resolve_card_colors(&ColorOverrides {
            title_color: Some("90,fff,000".to_owned()),
            ..ColorOverrides::default()
        })
        .unwrap_err();
        assert_eq!(
            err.message(),
            "Unexpected behavior, all colors except background should be string."
        );

        assert!(
            resolve_card_colors(&ColorOverrides {
                theme: Some("nonexistent".to_owned()),
                ..ColorOverrides::default()
            })
            .is_err()
        );
    }
}
