//! Sandboxed in-process Typst PDF compiler backed solely by embedded fonts and
//! explicit virtual assets. No filesystem, package, or network access is allowed.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration as TypstDuration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards, Timestamp};
use unicode_normalization::UnicodeNormalization;

use crate::pdf::PdfError;

pub(crate) const FONT_BYTES: &[u8] = include_bytes!("../../../src/assets/DejaVuSans.ttf");
pub(crate) const FONT_FAMILY: &str = "DejaVu Sans";
pub(crate) const HARD_MAX_PAGES: usize = 500;
pub(crate) const HARD_MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_CONCURRENT_RENDERS: usize = 2;
const SLOT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(15);
const MAIN_VIRTUAL_PATH: &str = "/main.typ";

static FONT_BUNDLE: OnceLock<Option<(LazyHash<FontBook>, Vec<Font>)>> = OnceLock::new();
static LIBRARY: OnceLock<LazyHash<Library>> = OnceLock::new();
static SHAPING_FACE: OnceLock<Option<rustybuzz::Face<'static>>> = OnceLock::new();
static TYPST_SLOTS: RenderSlots = RenderSlots::new();

struct RenderSlots {
    active: Mutex<usize>,
    available: Condvar,
}

struct RenderSlotGuard<'a>(&'a RenderSlots);

impl Drop for RenderSlotGuard<'_> {
    fn drop(&mut self) {
        let mut active = self.0.active.lock().unwrap_or_else(PoisonError::into_inner);
        *active = active.saturating_sub(1);
        self.0.available.notify_one();
    }
}

impl RenderSlots {
    const fn new() -> Self {
        Self {
            active: Mutex::new(0),
            available: Condvar::new(),
        }
    }

    fn acquire(&self, timeout: Duration) -> Result<RenderSlotGuard<'_>, PdfError> {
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
        Ok(RenderSlotGuard(self))
    }
}

/// Drop guard that unconditionally evicts Typst's global `comemo` cache on exit.
pub struct EvictGuard;

impl EvictGuard {
    /// Creates a new eviction guard.
    pub fn new() -> Self {
        Self
    }
}

impl Default for EvictGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for EvictGuard {
    fn drop(&mut self) {
        comemo::evict(0);
    }
}

/// Compilation options for [`compile_typst_pdf`].
#[derive(Debug, Clone)]
pub struct TypstCompileOptions {
    /// Optional ISO-8601 date (`YYYY-MM-DD`) or timestamp used for deterministic
    /// `today()` and PDF creation/modification metadata. Falls back to `2000-01-01`.
    pub issued_on: Option<String>,
    /// Enforce PDF/A-3b archival conformance (required for ZUGFeRD / Factur-X).
    pub pdf_a3b: bool,
    /// Document metadata title.
    pub title: String,
    /// Document metadata author / creator.
    pub author: String,
    /// Maximum allowed page count (clamped to `1..=500`).
    pub max_pages: usize,
    /// Maximum allowed output PDF size in bytes (clamped to `1..=5 MiB`).
    pub max_bytes: usize,
}

impl Default for TypstCompileOptions {
    fn default() -> Self {
        Self {
            issued_on: None,
            pdf_a3b: false,
            title: String::new(),
            author: "Luminovia Training & Consulting".to_owned(),
            max_pages: HARD_MAX_PAGES,
            max_bytes: HARD_MAX_BYTES,
        }
    }
}

/// A strictly isolated `typst::World` serving only `/main.typ` and explicitly
/// attached in-memory virtual assets. All other paths return `FileError::AccessDenied`.
pub struct SandboxedWorld {
    library: &'static LazyHash<Library>,
    book: &'static LazyHash<FontBook>,
    fonts: &'static [Font],
    main_id: FileId,
    main_source: Source,
    assets: BTreeMap<String, Bytes>,
    today: Datetime,
}

impl SandboxedWorld {
    /// Builds a sandboxed world containing `main_source` at `/main.typ` and
    /// validated virtual assets keyed by normalized absolute paths (e.g. `"/qr.svg"`).
    pub fn new(
        main_source: &str,
        raw_assets: BTreeMap<String, Vec<u8>>,
        issued_on: Option<&str>,
    ) -> Result<Self, PdfError> {
        let library = LIBRARY.get_or_init(|| LazyHash::new(Library::default()));
        let Some((book, fonts)) = FONT_BUNDLE.get_or_init(load_embedded_fonts).as_ref() else {
            return Err(PdfError::Unavailable);
        };

        let main_vpath = VirtualPath::new(MAIN_VIRTUAL_PATH).map_err(|_| PdfError::Unavailable)?;
        let main_id = RootedPath::new(VirtualRoot::Project, main_vpath).intern();
        let main_source = Source::new(main_id, main_source.to_owned());

        let mut assets = BTreeMap::new();
        for (path, bytes) in raw_assets {
            let normalized = normalize_virtual_asset_path(&path)?;
            assets.insert(normalized, Bytes::new(bytes));
        }

        let dt = parse_issued_datetime(issued_on);
        let today = Datetime::from_ymd(dt.year().into(), dt.month() as u8, dt.day() as u8)
            .ok_or(PdfError::Unavailable)?;

        Ok(Self {
            library,
            book,
            fonts: fonts.as_slice(),
            main_id,
            main_source,
            assets,
            today,
        })
    }
}

impl World for SandboxedWorld {
    fn library(&self) -> &LazyHash<Library> {
        self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.book
    }

    fn main(&self) -> FileId {
        self.main_id
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main_id {
            Ok(self.main_source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id.root() != &VirtualRoot::Project {
            return Err(FileError::AccessDenied);
        }
        if id == self.main_id {
            return Ok(Bytes::from_string(self.main_source.text().to_owned()));
        }
        let path = id.vpath().get_with_slash();
        self.assets
            .get(path)
            .cloned()
            .ok_or(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<TypstDuration>) -> Option<Datetime> {
        Some(self.today)
    }
}

fn load_embedded_fonts() -> Option<(LazyHash<FontBook>, Vec<Font>)> {
    let mut book = FontBook::new();
    let mut fonts = Vec::new();
    for font in Font::iter(Bytes::new(FONT_BYTES)) {
        book.push(font.info().clone());
        fonts.push(font);
    }
    if fonts.is_empty() {
        return None;
    }
    Some((LazyHash::new(book), fonts))
}

fn normalize_virtual_asset_path(raw: &str) -> Result<String, PdfError> {
    if raw.is_empty()
        || !raw.starts_with('/')
        || raw.contains('\\')
        || raw.contains('\0')
        || raw == MAIN_VIRTUAL_PATH
    {
        return Err(PdfError::Unavailable);
    }
    for segment in raw[1..].split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(PdfError::Unavailable);
        }
    }
    let vpath = VirtualPath::new(raw).map_err(|_| PdfError::Unavailable)?;
    let normalized = vpath.get_with_slash();
    if normalized != raw {
        return Err(PdfError::Unavailable);
    }
    Ok(normalized.to_owned())
}

pub(crate) fn parse_issued_datetime(issued_on: Option<&str>) -> jiff::civil::DateTime {
    let fallback = jiff::civil::date(2000, 1, 1).at(0, 0, 0, 0);
    let Some(raw) = issued_on.map(str::trim).filter(|value| !value.is_empty()) else {
        return fallback;
    };
    let normalized = raw.replace(' ', "T");
    if let Ok(instant) = normalized.parse::<jiff::Timestamp>() {
        return jiff::tz::TimeZone::UTC.to_datetime(instant);
    }
    raw.parse::<jiff::civil::Date>()
        .map(|date| date.to_datetime(jiff::civil::Time::midnight()))
        .unwrap_or(fallback)
}

/// Strips disallowed control characters (preserving `\n`, `\t`, and spaces) and
/// applies Unicode NFC normalization.
pub(crate) fn sanitize_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            let code = *c as u32;
            !matches!(code, 0..=8 | 11..=13 | 14..=31 | 0x7f..=0x9f)
        })
        .collect::<String>()
        .nfc()
        .collect()
}

/// Sanitizes caller text and backslash-escapes Typst markup and code metacharacters.
pub fn escape_typst(raw: &str) -> String {
    let normalized = sanitize_text(raw);
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if matches!(
            ch,
            '\\' | '#'
                | '$'
                | '@'
                | '<'
                | '>'
                | '*'
                | '_'
                | '`'
                | '['
                | ']'
                | '~'
                | '"'
                | '='
                | '/'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Formats caller text as a quoted Typst string literal (`"..."`) so it is always
/// evaluated as inert string data and never parsed as Typst markup or code.
pub fn typst_string_literal(raw: &str) -> String {
    let normalized = sanitize_text(raw);
    let mut out = String::with_capacity(normalized.len() + 2);
    out.push('"');
    for ch in normalized.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn has_notdef(text: &str, face: &rustybuzz::Face<'_>) -> bool {
    let sanitized = sanitize_text(text);
    if sanitized.chars().any(|ch| {
        !matches!(ch, '\n' | '\t') && face.glyph_index(ch).is_none_or(|glyph| glyph.0 == 0)
    }) {
        return true;
    }
    for segment in sanitized.split('\n') {
        if segment.is_empty() {
            continue;
        }
        let spaced: String = segment
            .chars()
            .map(|ch| if ch == '\t' { ' ' } else { ch })
            .collect();
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(&spaced);
        let shaped = rustybuzz::shape(face, &[], buffer);
        if shaped.glyph_infos().iter().any(|glyph| glyph.glyph_id == 0) {
            return true;
        }
    }
    false
}

/// Validates that all caller-supplied strings shape without `.notdef` glyphs
/// against the embedded `DejaVuSans.ttf`.
pub(crate) fn validate_glyphs(texts: &[&str]) -> Result<(), PdfError> {
    let Some(face) = SHAPING_FACE
        .get_or_init(|| rustybuzz::Face::from_slice(FONT_BYTES, 0))
        .as_ref()
    else {
        return Err(PdfError::Unavailable);
    };
    for text in texts {
        if has_notdef(text, face) {
            return Err(PdfError::UnsupportedGlyph);
        }
    }
    Ok(())
}

fn compile_for_exporter<T: typst::foundations::Output>(
    world: &SandboxedWorld,
    _export: fn(&T, &PdfOptions) -> typst::diag::SourceResult<Vec<u8>>,
) -> Result<T, PdfError> {
    typst::compile::<T>(world)
        .output
        .map_err(|_| PdfError::Unavailable)
}

/// Compiles a Typst markup document inside [`SandboxedWorld`] into PDF bytes.
///
/// Validates `.notdef` glyphs on `text_to_validate` before acquiring a concurrency
/// slot (max 2, 15s timeout), then runs compilation with unconditional `comemo::evict(0)`
/// cleanup via [`EvictGuard`], page count limit, output byte limit, and optional PDF/A-3b conformance.
pub fn compile_typst_pdf(
    source: &str,
    assets: BTreeMap<String, Vec<u8>>,
    opts: &TypstCompileOptions,
    text_to_validate: &[&str],
) -> Result<Vec<u8>, PdfError> {
    if opts.max_pages == 0 || opts.max_bytes == 0 {
        return Err(PdfError::Unavailable);
    }
    let max_pages = opts.max_pages.min(HARD_MAX_PAGES);
    let max_bytes = opts.max_bytes.min(HARD_MAX_BYTES);

    validate_glyphs(text_to_validate)?;
    let _slot = TYPST_SLOTS.acquire(SLOT_ACQUIRE_TIMEOUT)?;

    let _evict = EvictGuard::new();
    let world = SandboxedWorld::new(source, assets, opts.issued_on.as_deref())?;
    let document = compile_for_exporter(&world, typst_pdf::pdf)?;

    if document.pages().len() > max_pages {
        return Err(PdfError::Unavailable);
    }

    let standards = if opts.pdf_a3b {
        PdfStandards::new(&[PdfStandard::A_3b]).map_err(|_| PdfError::Unavailable)?
    } else {
        PdfStandards::default()
    };

    let dt = parse_issued_datetime(opts.issued_on.as_deref());
    let typst_dt = Datetime::from_ymd_hms(
        dt.year().into(),
        dt.month() as u8,
        dt.day() as u8,
        dt.hour() as u8,
        dt.minute() as u8,
        dt.second() as u8,
    );
    let creator = {
        let author = sanitize_text(&opts.author);
        let trimmed = author.trim();
        if trimmed.is_empty() {
            "Luminovia Portal".to_owned()
        } else {
            trimmed.to_owned()
        }
    };
    let pdf_options = PdfOptions {
        ident: Smart::Auto,
        creator: Smart::Custom(Some(creator)),
        timestamp: typst_dt.map(Timestamp::new_utc),
        page_ranges: None,
        standards,
        tagged: true,
        pretty: false,
    };

    let bytes = typst_pdf::pdf(&document, &pdf_options).map_err(|_| PdfError::Unavailable)?;
    if bytes.len() > max_bytes {
        return Err(PdfError::Unavailable);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_blocks_host_filesystem_reads_and_traversal_assets() {
        let attempt = r#"#read("/etc/passwd")"#;
        let result = compile_typst_pdf(
            attempt,
            BTreeMap::new(),
            &TypstCompileOptions::default(),
            &[],
        );
        assert!(matches!(result, Err(PdfError::Unavailable)));

        let mut bad_assets = BTreeMap::new();
        bad_assets.insert("/../etc/passwd".to_owned(), b"x".to_vec());
        assert!(matches!(
            SandboxedWorld::new("hello", bad_assets, None),
            Err(PdfError::Unavailable)
        ));

        let mut relative_assets = BTreeMap::new();
        relative_assets.insert("qr.svg".to_owned(), b"<svg/>".to_vec());
        assert!(matches!(
            SandboxedWorld::new("hello", relative_assets, None),
            Err(PdfError::Unavailable)
        ));

        let mut main_override = BTreeMap::new();
        main_override.insert("/main.typ".to_owned(), b"evil".to_vec());
        assert!(matches!(
            SandboxedWorld::new("hello", main_override, None),
            Err(PdfError::Unavailable)
        ));

        let package_attempt = r#"#import "@preview/example:0.1.0": foo"#;
        assert!(matches!(
            compile_typst_pdf(
                package_attempt,
                BTreeMap::new(),
                &TypstCompileOptions::default(),
                &[],
            ),
            Err(PdfError::Unavailable)
        ));
    }

    #[test]
    fn escape_typst_and_string_literal_neutralize_markup_and_code() {
        let payload = r#"#eval("1+1") $x^2$ @ref <label> *b* _i_ `code` [box] ~ "q" \path = /a"#;
        let escaped = escape_typst(payload);
        assert!(escaped.contains(r"\#eval"));
        assert!(escaped.contains(r"\$x^2\$"));
        assert!(escaped.contains(r"\@ref"));
        assert!(escaped.contains(r"\<label\>"));
        assert!(escaped.contains(r"\*b\*"));
        assert!(escaped.contains(r"\_i\_"));
        assert!(escaped.contains(r"\`code\`"));
        assert!(escaped.contains(r"\[box\]"));
        assert!(escaped.contains(r"\~"));
        assert!(escaped.contains(r#"\"q\""#));
        assert!(escaped.contains(r"\\path"));
        assert!(escaped.contains(r"\="));
        assert!(escaped.contains(r"\/a"));

        let lit = typst_string_literal(payload);
        assert!(lit.starts_with('"'));
        assert!(lit.ends_with('"'));
        assert!(lit.contains(r#"\"1+1\""#));
        assert!(lit.contains(r#"\\path"#));

        // Compiling both escaped markup and quoted string literal inside Typst must
        // succeed without executing `#eval` or parsing `<label>` / `@ref` / `$x^2$`.
        let typst_src =
            format!("#set text(font: \"{FONT_FAMILY}\", size: 10pt)\n{escaped}\n#text({lit})\n");
        let pdf = match compile_typst_pdf(
            &typst_src,
            BTreeMap::new(),
            &TypstCompileOptions {
                title: "Escape Test".to_owned(),
                ..TypstCompileOptions::default()
            },
            &[payload],
        ) {
            Ok(bytes) => bytes,
            Err(_) => panic!("neutralized payload compiles cleanly"),
        };
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn deterministic_today_falls_back_to_2000_01_01() {
        let dt_none = parse_issued_datetime(None);
        assert_eq!(
            (dt_none.year(), dt_none.month(), dt_none.day()),
            (2000, 1, 1)
        );

        let dt_invalid = parse_issued_datetime(Some("not-a-date"));
        assert_eq!(
            (dt_invalid.year(), dt_invalid.month(), dt_invalid.day()),
            (2000, 1, 1)
        );

        let dt_date = parse_issued_datetime(Some("2026-12-25"));
        assert_eq!(
            (dt_date.year(), dt_date.month(), dt_date.day()),
            (2026, 12, 25)
        );
    }

    #[test]
    fn evict_guard_and_limits_work_cleanly() {
        let _guard = EvictGuard::new();
        drop(_guard);

        let too_many_pages = "#pagebreak()\n".repeat(3);
        let res = compile_typst_pdf(
            &too_many_pages,
            BTreeMap::new(),
            &TypstCompileOptions {
                max_pages: 2,
                ..TypstCompileOptions::default()
            },
            &[],
        );
        assert!(matches!(res, Err(PdfError::Unavailable)));

        let too_small = compile_typst_pdf(
            "hello",
            BTreeMap::new(),
            &TypstCompileOptions {
                max_bytes: 64,
                ..TypstCompileOptions::default()
            },
            &[],
        );
        assert!(matches!(too_small, Err(PdfError::Unavailable)));
    }
}
