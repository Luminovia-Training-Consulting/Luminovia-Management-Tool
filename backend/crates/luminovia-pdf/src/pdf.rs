//! Private rendering of authorized document lines. No external fonts, URLs,
//! templates or file paths can be supplied by a caller.
mod draw {
    use krilla::{
        Document,
        color::rgb,
        geom::{PathBuilder, Point, Rect},
        num::NormalizedF32,
        page::PageSettings,
        paint::Fill,
        surface::Surface,
        text::{Font, TextDirection},
    };

    const PAGE_WIDTH: f32 = 595.28;
    const PAGE_HEIGHT: f32 = 841.89;
    const MAX_PAGES: usize = 500;
    const LEFT: f32 = 44.0;

    fn rect(surface: &mut Surface<'_>, x: f32, y: f32, w: f32, h: f32, color: rgb::Color) {
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let mut builder = PathBuilder::new();
        builder.push_rect(rect);
        let Some(path) = builder.finish() else { return };
        surface.set_fill(Some(Fill {
            paint: color.into(),
            opacity: NormalizedF32::ONE,
            rule: Default::default(),
        }));
        surface.draw_path(&path);
        surface.set_fill(None);
    }

    fn header(
        surface: &mut Surface<'_>,
        font: &Font,
        heading: &str,
        footer: &str,
        accent: rgb::Color,
        number: usize,
    ) {
        let navy = rgb::Color::new(19, 31, 61);
        rect(surface, 0.0, 0.0, 596.0, 57.0, navy);
        surface.set_fill(Some(Fill {
            paint: rgb::Color::new(255, 255, 255).into(),
            opacity: NormalizedF32::ONE,
            rule: Default::default(),
        }));
        surface.draw_text(
            Point::from_xy(LEFT, 35.89),
            font.clone(),
            20.0,
            heading,
            false,
            TextDirection::Auto,
        );
        rect(surface, 0.0, 57.0, 596.0, 5.0, accent);
        rect(
            surface,
            32.0,
            771.89,
            531.0,
            38.0,
            rgb::Color::new(251, 249, 242),
        );
        surface.set_fill(Some(Fill {
            paint: navy.into(),
            opacity: NormalizedF32::ONE,
            rule: Default::default(),
        }));
        let label = format!("{footer}  |  {number}");
        surface.draw_text(
            Point::from_xy(LEFT, 794.89),
            font.clone(),
            8.0,
            &label,
            false,
            TextDirection::Auto,
        );
        surface.set_fill(None);
    }

    pub(super) fn draw(
        doc: &mut Document,
        font: &Font,
        heading: &str,
        footer: &str,
        accent: [u8; 3],
        lines: &[(String, f32)],
    ) -> Option<()> {
        let accent = rgb::Color::new(accent[0], accent[1], accent[2]);
        let mut next = 0;
        for number in 1..=MAX_PAGES {
            let mut page = doc.start_page_with(PageSettings::from_wh(PAGE_WIDTH, PAGE_HEIGHT)?);
            let mut surface = page.surface();
            header(&mut surface, font, heading, footer, accent, number);
            surface.set_fill(Some(Fill {
                paint: rgb::Color::new(19, 31, 61).into(),
                ..Default::default()
            }));
            let mut y = PAGE_HEIGHT - 750.;
            while let Some((text, size)) = lines.get(next) {
                if y > PAGE_HEIGHT - 92. {
                    break;
                }
                if !text.is_empty() {
                    surface.draw_text(
                        Point::from_xy(LEFT, y),
                        font.clone(),
                        *size,
                        text,
                        false,
                        TextDirection::Auto,
                    );
                }
                y += size + 7.;
                next += 1;
                if *size == 16. && lines.get(next).is_some_and(|(_, size)| *size == 10.) {
                    y += 15.;
                }
            }
            surface.finish();
            page.finish();
            if next == lines.len() {
                return Some(());
            }
        }
        None
    }
}
mod input {
    use serde_json::Value;
    use unicode_normalization::UnicodeNormalization;

    pub(super) struct Input {
        pub(super) title: String,
        pub(super) lines: Vec<String>,
        pub(super) brand: Option<String>,
        pub(super) short_name: Option<String>,
        pub(super) accent: [u8; 3],
        pub(super) issued_at: Option<String>,
    }

    pub(super) const MAX_INPUT_JSON_BYTES: usize = 4 * 1024 * 1024;
    pub(super) const MAX_INPUT_TEXT_BYTES: usize = 2 * 1024 * 1024;

    pub(super) fn parse(body: &[u8]) -> Option<Input> {
        if body.len() > MAX_INPUT_JSON_BYTES {
            return None;
        }
        let value: Value = serde_json::from_slice(body).ok()?;
        parse_value(&value)
    }

    pub(super) fn total_text_bytes(input: &Input) -> Option<usize> {
        let mut total = input.title.len();
        if let Some(brand) = &input.brand {
            total = total.checked_add(brand.len())?;
        }
        if let Some(short) = &input.short_name {
            total = total.checked_add(short.len())?;
        }
        if let Some(issued_at) = &input.issued_at {
            total = total.checked_add(issued_at.len())?;
        }
        for line in &input.lines {
            total = total.checked_add(line.len())?;
        }
        Some(total)
    }

    pub(super) fn parse_value(value: &Value) -> Option<Input> {
        let object = value.as_object()?;
        if object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "kind" | "render_lines" | "locale" | "academy_pdf_brand" | "issued_at"
            )
        }) {
            return None;
        }
        let kind = value["kind"].as_str()?;
        let locale = value["locale"].as_str();
        if locale.is_some_and(|value| !matches!(value, "de" | "en")) {
            return None;
        }
        let title = match kind {
            "completion" => "Teilnahmebestätigung / Completion record",
            "attendance" => "Anwesenheitsbericht / Attendance report",
            "earnings_statement" => "Honorarübersicht / Earnings statement",
            "assignment_confirmation" => match locale.unwrap_or("default") {
                "de" => "Auftragsbestätigung",
                "en" => "Assignment confirmation",
                "default" => "Auftragsbestätigung / Assignment confirmation",
                _ => return None,
            },
            "qualification_passport" => match locale? {
                "en" => "Qualification passport",
                "de" => "Qualifikationspass",
                _ => return None,
            },
            _ => return None,
        }
        .to_owned();
        let raw_lines = value["render_lines"].as_array()?;
        if raw_lines.is_empty() || raw_lines.len() > 10_000 {
            return None;
        }
        let mut raw_text_bytes = title.len();
        let mut lines = Vec::with_capacity(raw_lines.len() + 1);
        for raw in raw_lines {
            let line = raw.as_str()?;
            raw_text_bytes = raw_text_bytes.checked_add(line.len())?;
            if raw_text_bytes > MAX_INPUT_TEXT_BYTES || line.encode_utf16().count() > 20_000 {
                return None;
            }
            lines.push(
                line.chars()
                    .filter(|c| !matches!(*c as u32, 0..=8 | 11..=12 | 14..=31 | 127))
                    .collect::<String>()
                    .nfc()
                    .collect(),
            );
        }
        let (brand, short_name, accent) = match value.get("academy_pdf_brand") {
            None => (None, None, [23, 71, 181]),
            Some(brand_value) if matches!(kind, "attendance" | "completion") => {
                let brand_obj = brand_value.as_object()?;
                if brand_obj.len() != 3
                    || brand_obj
                        .keys()
                        .any(|k| !matches!(k.as_str(), "name" | "short_name" | "theme_color"))
                {
                    return None;
                }
                let name = safe_brand(brand_obj.get("name")?.as_str()?, 72)?;
                let short = safe_brand(brand_obj.get("short_name")?.as_str()?, 20)?;
                let color = brand_obj.get("theme_color")?.as_str()?;
                if color.len() != 7
                    || !color.starts_with('#')
                    || !color[1..]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return None;
                }
                let accent = [
                    u8::from_str_radix(&color[1..3], 16).ok()?,
                    u8::from_str_radix(&color[3..5], 16).ok()?,
                    u8::from_str_radix(&color[5..7], 16).ok()?,
                ];
                lines.insert(0, format!("Herausgeber / Issuer: {name}"));
                (Some(name), Some(short), accent)
            }
            Some(_) => return None,
        };
        let max_lines = 10_000 + usize::from(brand.is_some());
        if lines.len() > max_lines
            || lines
                .iter()
                .any(|line| line.encode_utf16().count() > 20_000)
        {
            return None;
        }
        let issued_at = match value.get("issued_at") {
            None => None,
            Some(text) => Some(text.as_str()?.to_owned()),
        };
        let input = Input {
            title,
            lines,
            brand,
            short_name,
            accent,
            issued_at,
        };
        if total_text_bytes(&input).is_none_or(|total| total > MAX_INPUT_TEXT_BYTES) {
            return None;
        }
        Some(input)
    }

    fn safe_brand(value: &str, max: usize) -> Option<String> {
        if value.trim() != value
        || value.is_empty()
        || value.chars().count() > max
        || value.chars().any(|c| c.is_control() || matches!(c as u32, 0x7f..=0x9f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f) || matches!(c, '<' | '>'))
    {
        return None;
    }
        Some(value.nfc().collect())
    }
}
mod layout {
    use rustybuzz::{Face, UnicodeBuffer, shape};

    const MAX_WIDTH: f32 = 506.0;

    pub(super) fn has_notdef(text: &str, face: &Face<'_>) -> bool {
        if text.chars().any(|ch| {
            !matches!(ch, '\r' | '\n' | '\t') && face.glyph_index(ch).is_none_or(|g| g.0 == 0)
        }) {
            return true;
        }
        for segment in text.split('\n') {
            if segment.is_empty() {
                continue;
            }
            let normalized: String = segment
                .chars()
                .map(|ch| if matches!(ch, '\r' | '\t') { ' ' } else { ch })
                .collect();
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(&normalized);
            let shaped = shape(face, &[], buffer);
            if shaped.glyph_infos().iter().any(|glyph| glyph.glyph_id == 0) {
                return true;
            }
        }
        false
    }

    pub(super) fn width(text: &str, size: f32, face: &Face<'_>) -> Option<f32> {
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        let shaped = shape(face, &[], buffer);
        if shaped.glyph_infos().iter().any(|glyph| glyph.glyph_id == 0) {
            return None;
        }
        let advance: i64 = shaped
            .glyph_positions()
            .iter()
            .map(|position| i64::from(position.x_advance))
            .sum();
        let upem = face.units_per_em();
        if upem <= 0 {
            return None;
        }
        let result = advance as f32 * size / upem as f32;
        result.is_finite().then_some(result)
    }

    /// Wrap at a fixed width, retaining all non-linebreak characters. Tabs and CR
    /// match the renderer's replacement with spaces; LF creates an explicit line.
    pub(super) fn wrap(text: &str, size: f32, face: &Face<'_>) -> Option<Vec<String>> {
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let normalized: Vec<char> = text
            .chars()
            .map(|character| {
                if matches!(character, '\r' | '\t') {
                    ' '
                } else {
                    character
                }
            })
            .collect();
        let mut output = Vec::new();
        let mut paragraph_start = 0usize;
        for paragraph_end in (0..=normalized.len())
            .filter(|index| *index == normalized.len() || normalized[*index] == '\n')
        {
            wrap_paragraph(
                &normalized[paragraph_start..paragraph_end],
                size,
                face,
                &mut output,
            )?;
            paragraph_start = paragraph_end.saturating_add(1);
        }
        Some(output)
    }

    fn wrap_paragraph(
        paragraph: &[char],
        size: f32,
        face: &Face<'_>,
        output: &mut Vec<String>,
    ) -> Option<()> {
        if paragraph.is_empty() {
            output.push(String::new());
            return Some(());
        }
        // Per-scalar advances provide a linear-time wrap estimate. Each finished
        // line is shaped again below, so kerning and ligatures determine the final
        // 506pt boundary without repeatedly shaping every growing prefix.
        let mut advances = Vec::with_capacity(paragraph.len());
        for character in paragraph {
            let glyph = face.glyph_index(*character).filter(|g| g.0 != 0)?;
            let advance = face.glyph_hor_advance(glyph)?;
            advances.push(f32::from(advance) * size / face.units_per_em() as f32);
        }
        let mut start = 0usize;
        while start < paragraph.len() {
            let mut end = start;
            let mut estimate = 0.0f32;
            let mut overflow = false;
            while end < paragraph.len() {
                let next = estimate + advances[end];
                if end > start && next > MAX_WIDTH {
                    overflow = true;
                    break;
                }
                estimate = next;
                end += 1;
            }
            if end == start {
                end += 1;
            }
            let mut candidate_end = if overflow {
                whitespace_break(paragraph, start, end).unwrap_or(end)
            } else {
                end
            };
            if candidate_end <= start {
                candidate_end = end;
            }
            loop {
                let candidate = chars_to_string(&paragraph[start..candidate_end]);
                if width(&candidate, size, face)? <= MAX_WIDTH || candidate_end == start + 1 {
                    output.push(candidate);
                    start = candidate_end;
                    break;
                }
                // Prefix shaping is only used to correct the rare kerning/ligature
                // overflow after the linear estimate. Binary search bounds retries.
                let mut low = start + 1;
                let mut high = candidate_end;
                while low < high {
                    let mid = low + (high - low).div_ceil(2);
                    let prefix = chars_to_string(&paragraph[start..mid]);
                    if width(&prefix, size, face)? <= MAX_WIDTH {
                        low = mid;
                    } else {
                        high = mid - 1;
                    }
                }
                let corrected = whitespace_break(paragraph, start, low).unwrap_or(low);
                candidate_end = if corrected > start {
                    corrected
                } else {
                    low.max(start + 1)
                };
            }
        }
        Some(())
    }

    fn whitespace_break(text: &[char], start: usize, end: usize) -> Option<usize> {
        text[start..end]
            .iter()
            .rposition(|character| *character == ' ')
            .map(|relative| start + relative + 1)
            .filter(|break_after| *break_after > start)
    }

    fn chars_to_string(chars: &[char]) -> String {
        chars.iter().collect()
    }
}
mod metadata {
    use krilla::metadata::{DateTime, Metadata};

    pub(super) fn parse_issued_at(issued_at: Option<&str>) -> Option<jiff::civil::DateTime> {
        let Some(value) = issued_at else {
            return "2000-01-01T00:00:00Z"
                .parse::<jiff::Timestamp>()
                .ok()
                .map(|instant| jiff::tz::TimeZone::UTC.to_datetime(instant));
        };
        let normalized = value.replace(' ', "T");
        if let Ok(instant) = normalized.parse::<jiff::Timestamp>() {
            return Some(jiff::tz::TimeZone::UTC.to_datetime(instant));
        }
        value
            .parse::<jiff::civil::Date>()
            .ok()
            .map(|date| date.to_datetime(jiff::civil::Time::midnight()))
    }

    /// Apply the same user-facing metadata as the TypeScript PDF renderer.
    pub(super) fn set(
        doc: &mut krilla::Document,
        title: &str,
        brand: Option<&str>,
        issued_at: Option<&str>,
    ) -> Option<()> {
        let utc = parse_issued_at(issued_at)?;
        let date = DateTime::new(utc.year().try_into().ok()?)
            .month(utc.month() as u8)
            .day(utc.day() as u8)
            .hour(utc.hour() as u8)
            .minute(utc.minute() as u8)
            .second(utc.second() as u8)
            .utc_offset_hour(0);
        let brand = brand.map(str::trim).filter(|value| !value.is_empty());
        let organization = brand
            .unwrap_or("Luminovia Training & Consulting")
            .to_owned();
        let creator = brand.unwrap_or("Luminovia Portal").to_owned();
        let metadata = Metadata::new()
            .title(title.to_owned())
            .authors(vec![organization])
            .creator(creator.clone())
            .producer(creator)
            .creation_date(date);
        doc.set_metadata(metadata);
        Some(())
    }
}
use base64::{Engine as _, engine::general_purpose::STANDARD};
use krilla::{Document, text::Font};
use serde_json::Value;
use std::{
    sync::{Condvar, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

const FONT_BYTES: &[u8] = include_bytes!("../../../src/assets/DejaVuSans.ttf");
const MAX_PDF: usize = 5 * 1024 * 1024;
const MAX_CONCURRENT_RENDERS: usize = 2;
const SLOT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(15);
static FONT: OnceLock<Option<Font>> = OnceLock::new();
static SHAPING_FACE: OnceLock<Option<rustybuzz::Face<'static>>> = OnceLock::new();
static PDF_SLOTS: PdfSlots = PdfSlots::new();

struct PdfSlots {
    active: Mutex<usize>,
    available: Condvar,
}

struct PdfSlotGuard<'a>(&'a PdfSlots);

impl Drop for PdfSlotGuard<'_> {
    fn drop(&mut self) {
        let mut active = self.0.active.lock().unwrap_or_else(PoisonError::into_inner);
        *active = active.saturating_sub(1);
        self.0.available.notify_one();
    }
}

impl PdfSlots {
    const fn new() -> Self {
        Self {
            active: Mutex::new(0),
            available: Condvar::new(),
        }
    }

    fn acquire(&self, timeout: Duration) -> Result<PdfSlotGuard<'_>, PdfError> {
        let deadline = Instant::now() + timeout;
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        while *active >= MAX_CONCURRENT_RENDERS {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(PdfError::Unavailable);
            }
            let (guard, wait_result) = self
                .available
                .wait_timeout(active, remaining)
                .unwrap_or_else(PoisonError::into_inner);
            active = guard;
            if wait_result.timed_out() && *active >= MAX_CONCURRENT_RENDERS {
                return Err(PdfError::Unavailable);
            }
        }
        *active += 1;
        Ok(PdfSlotGuard(self))
    }
}

pub fn render_pdf(body: &[u8]) -> Value {
    match render_pdf_bytes(body) {
        Ok(bytes) => Value::String(STANDARD.encode(bytes)),
        Err(PdfError::UnsupportedGlyph) => serde_json::json!({"error":"unsupported_glyph"}),
        Err(PdfError::Unavailable) => Value::Null,
    }
}

pub enum PdfError {
    UnsupportedGlyph,
    Unavailable,
}

pub fn render_pdf_bytes(body: &[u8]) -> Result<Vec<u8>, PdfError> {
    let Some(input) = input::parse(body) else {
        return Err(PdfError::Unavailable);
    };
    render_input(input)
}

/// Render already-decoded JSON for native callers while keeping the raw-byte
/// entry point for the private worker wire adapter.
pub fn render_pdf_value(value: &Value) -> Result<Vec<u8>, PdfError> {
    let Some(input) = input::parse_value(value) else {
        return Err(PdfError::Unavailable);
    };
    render_input(input)
}

#[derive(Debug, PartialEq, Eq)]
enum RenderError {
    UnsupportedGlyph,
    BrandTooWide,
    Unavailable,
}

fn render_input(input: input::Input) -> Result<Vec<u8>, PdfError> {
    if input::total_text_bytes(&input).is_none_or(|total| total > input::MAX_INPUT_TEXT_BYTES) {
        return Err(PdfError::Unavailable);
    }
    let _permit = PDF_SLOTS.acquire(SLOT_ACQUIRE_TIMEOUT)?;
    let Some(face) = SHAPING_FACE
        .get_or_init(|| rustybuzz::Face::from_slice(FONT_BYTES, 0))
        .as_ref()
    else {
        return Err(PdfError::Unavailable);
    };
    match render(&input, face) {
        Ok(bytes) => Ok(bytes),
        // Preserve HTTP 422 in callers that match `PdfError` exhaustively.
        // External crates (`luminovia-workers`, `luminovia-ops`) map
        // `PdfError::UnsupportedGlyph => 422` and `PdfError::Unavailable => 503`.
        Err(RenderError::UnsupportedGlyph | RenderError::BrandTooWide) => {
            Err(PdfError::UnsupportedGlyph)
        }
        Err(RenderError::Unavailable) => {
            let mut texts = input
                .lines
                .iter()
                .chain(input.brand.iter())
                .chain(input.short_name.iter())
                .chain(std::iter::once(&input.title));
            if texts.any(|line| layout::has_notdef(line, face)) {
                Err(PdfError::UnsupportedGlyph)
            } else {
                Err(PdfError::Unavailable)
            }
        }
    }
}

fn checked_width(text: &str, size: f32, face: &rustybuzz::Face<'_>) -> Result<f32, RenderError> {
    layout::width(text, size, face).ok_or_else(|| {
        if layout::has_notdef(text, face) {
            RenderError::UnsupportedGlyph
        } else {
            RenderError::Unavailable
        }
    })
}

fn render(input: &input::Input, face: &rustybuzz::Face<'_>) -> Result<Vec<u8>, RenderError> {
    let font = FONT
        .get_or_init(|| Font::new(FONT_BYTES.into(), 0))
        .as_ref()
        .ok_or(RenderError::Unavailable)?;
    let mut document = Document::new();
    metadata::set(
        &mut document,
        &input.title,
        input.brand.as_deref(),
        input.issued_at.as_deref(),
    )
    .ok_or(RenderError::Unavailable)?;
    let footer = input
        .short_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Luminovia Portal");
    let mut heading = input
        .brand
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("LUMINOVIA");
    if checked_width(heading, 20., face)? > 506. {
        heading = footer;
    }
    if checked_width(heading, 20., face)? > 506. || checked_width(footer, 8., face)? > 470. {
        return Err(RenderError::BrandTooWide);
    }
    let mut lines = Vec::new();
    for (text, size) in std::iter::once((input.title.as_str(), 16.0))
        .chain(input.lines.iter().map(|s| (s.as_str(), 10.0)))
    {
        let wrapped = layout::wrap(text, size, face).ok_or_else(|| {
            if layout::has_notdef(text, face) {
                RenderError::UnsupportedGlyph
            } else {
                RenderError::Unavailable
            }
        })?;
        if lines.len() + wrapped.len() > 20_000 {
            return Err(RenderError::Unavailable);
        }
        lines.extend(wrapped.into_iter().map(|s| (s, size)));
    }
    draw::draw(&mut document, font, heading, footer, input.accent, &lines)
        .ok_or(RenderError::Unavailable)?;
    document
        .finish()
        .ok()
        .filter(|pdf| pdf.len() <= MAX_PDF)
        .ok_or(RenderError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn issued_at_accepts_timestamp_and_civil_date_fallback() {
        let ts = metadata::parse_issued_at(Some("2026-12-25T10:20:30Z")).unwrap();
        assert_eq!(
            (ts.year(), ts.month(), ts.day(), ts.hour()),
            (2026, 12, 25, 10)
        );
        let spaced = metadata::parse_issued_at(Some("2026-12-25 10:20:30Z")).unwrap();
        assert_eq!(spaced, ts);
        let date_only = metadata::parse_issued_at(Some("2026-12-25")).unwrap();
        assert_eq!(
            (
                date_only.year(),
                date_only.month(),
                date_only.day(),
                date_only.hour()
            ),
            (2026, 12, 25, 0)
        );
        let default = metadata::parse_issued_at(None).unwrap();
        assert_eq!(
            (default.year(), default.month(), default.day()),
            (2000, 1, 1)
        );
        assert!(metadata::parse_issued_at(Some("not-a-date")).is_none());
    }

    #[test]
    fn branded_pdf_allows_10000_caller_lines_plus_issuer_header() {
        let brand = json!({
            "name": "Example Academy",
            "short_name": "Academy",
            "theme_color": "#1747b5"
        });
        let exact = json!({
            "kind": "attendance",
            "render_lines": vec!["row"; 10_000],
            "academy_pdf_brand": brand
        });
        let parsed = input::parse_value(&exact).expect("10,000 branded lines must fit");
        assert_eq!(parsed.lines.len(), 10_001);
        assert_eq!(parsed.lines[0], "Herausgeber / Issuer: Example Academy");

        let too_many = json!({
            "kind": "attendance",
            "render_lines": vec!["row"; 10_001],
            "academy_pdf_brand": brand
        });
        assert!(input::parse_value(&too_many).is_none());
    }

    #[test]
    fn oversized_short_name_and_notdef_glyphs_fail_with_422_validation_error() {
        let face = rustybuzz::Face::from_slice(FONT_BYTES, 0).expect("embedded font loads");

        // U+2030 (PER MILLE) exists in DejaVuSans (non-zero glyph ID), passes
        // safe_brand(20), and exceeds 506 pt when used as the 20 pt fallback heading.
        let wide_short_name = "\u{2030}".repeat(20);
        assert!(!layout::has_notdef(&wide_short_name, &face));
        let oversized = json!({
            "kind": "attendance",
            "render_lines": ["row"],
            "academy_pdf_brand": {
                "name": "W".repeat(40),
                "short_name": wide_short_name,
                "theme_color": "#1747b5"
            }
        });
        let parsed = input::parse_value(&oversized).expect("valid schema");
        assert_eq!(
            render(&parsed, &face).unwrap_err(),
            RenderError::BrandTooWide
        );
        assert!(matches!(
            render_pdf_value(&oversized),
            Err(PdfError::UnsupportedGlyph)
        ));

        // Unmapped / .notdef glyph in render_lines and short_name maps to UnsupportedGlyph.
        let missing = json!({
            "kind": "attendance",
            "render_lines": ["hello \u{10fffe}"],
        });
        let parsed_missing = input::parse_value(&missing).expect("valid schema");
        assert!(layout::has_notdef("hello \u{10fffe}", &face));
        assert_eq!(
            render(&parsed_missing, &face).unwrap_err(),
            RenderError::UnsupportedGlyph
        );
        assert!(matches!(
            render_pdf_value(&missing),
            Err(PdfError::UnsupportedGlyph)
        ));
    }

    #[test]
    fn rejects_excessive_total_text_bytes_before_layout() {
        let line = "a".repeat(16_000);
        let lines = vec![line; 140];
        let oversized = json!({
            "kind": "attendance",
            "render_lines": lines,
        });
        assert!(input::parse_value(&oversized).is_none());
        assert!(matches!(
            render_pdf_value(&oversized),
            Err(PdfError::Unavailable)
        ));
        let oversized_json = vec![b' '; input::MAX_INPUT_JSON_BYTES + 1];
        assert!(input::parse(&oversized_json).is_none());
    }

    #[test]
    fn pdf_slots_timeout_cleanly_when_saturated() {
        let slots = PdfSlots::new();
        let first = slots.acquire(Duration::from_millis(50));
        assert!(first.is_ok());
        let second = slots.acquire(Duration::from_millis(50));
        assert!(second.is_ok());
        let started = Instant::now();
        assert!(matches!(
            slots.acquire(Duration::from_millis(30)),
            Err(PdfError::Unavailable)
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(first);
        assert!(slots.acquire(Duration::from_millis(50)).is_ok());
        drop(second);
    }
}
