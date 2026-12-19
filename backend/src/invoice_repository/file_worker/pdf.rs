//! Private rendering of authorized document lines. No external fonts, URLs,
//! templates or file paths can be supplied by a caller.
mod draw;
mod input;
mod layout;
mod metadata;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use krilla::{Document, text::Font};
use serde_json::Value;
use std::sync::OnceLock;

const FONT_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/assets/DejaVuSans.ttf"
));
const MAX_PDF: usize = 5 * 1024 * 1024;
static FONT: OnceLock<Option<Font>> = OnceLock::new();
static SHAPING_FACE: OnceLock<Option<rustybuzz::Face<'static>>> = OnceLock::new();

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

fn render_input(input: input::Input) -> Result<Vec<u8>, PdfError> {
    let Some(face) = SHAPING_FACE
        .get_or_init(|| rustybuzz::Face::from_slice(FONT_BYTES, 0))
        .as_ref()
    else {
        return Err(PdfError::Unavailable);
    };
    if let Some(bytes) = render(&input, face) {
        return Ok(bytes);
    }
    // Preserve the API's 422 response only for an actual missing glyph.
    // Successful renders already inspected the glyphs during layout.
    let mut texts = input
        .lines
        .iter()
        .chain(input.brand.iter())
        .chain(input.short_name.iter());
    if texts.any(|line| {
        line.chars()
            .any(|ch| !matches!(ch, '\r' | '\n' | '\t') && face.glyph_index(ch).is_none())
    }) {
        return Err(PdfError::UnsupportedGlyph);
    }
    Err(PdfError::Unavailable)
}

fn render(input: &input::Input, face: &rustybuzz::Face<'_>) -> Option<Vec<u8>> {
    let font = FONT
        .get_or_init(|| Font::new(FONT_BYTES.into(), 0))
        .as_ref()?;
    let mut document = Document::new();
    metadata::set(
        &mut document,
        &input.title,
        input.brand.as_deref(),
        input.issued_at.as_deref(),
    )?;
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
    if layout::width(heading, 20., face)? > 506. {
        heading = footer;
    }
    if layout::width(heading, 20., face)? > 506. || layout::width(footer, 8., face)? > 470. {
        return None;
    }
    let mut lines = Vec::new();
    for (text, size) in std::iter::once((input.title.as_str(), 16.0))
        .chain(input.lines.iter().map(|s| (s.as_str(), 10.0)))
    {
        let wrapped = layout::wrap(text, size, face)?;
        if lines.len() + wrapped.len() > 20_000 {
            return None;
        }
        lines.extend(wrapped.into_iter().map(|s| (s, size)));
    }
    draw::draw(&mut document, font, heading, footer, input.accent, &lines)?;
    document.finish().ok().filter(|pdf| pdf.len() <= MAX_PDF)
}
