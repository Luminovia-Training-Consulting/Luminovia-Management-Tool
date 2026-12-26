//! Structured Typst PDF document renderers for certificates, DIN-5008
//! ZUGFeRD / Factur-X (PDF/A-3b) invoices, and German dunning notices.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::pdf::PdfError;
use crate::qr::render_qr_svg;
use crate::typst_engine::{
    FONT_FAMILY, HARD_MAX_BYTES, HARD_MAX_PAGES, TypstCompileOptions, compile_typst_pdf,
    typst_string_literal,
};

const DEFAULT_BRAND_NAME: &str = "Luminovia Training & Consulting";
const DEFAULT_BRAND_SHORT: &str = "Luminovia Portal";
const DEFAULT_ACCENT_HEX: &str = "#1747b5";
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_XML_BYTES: usize = 2 * 1024 * 1024;
const MAX_ITEMS: usize = 10_000;

/// Optional branding applied to generated PDF documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfBrand {
    /// Full organization or academy name shown in document headers.
    pub name: String,
    /// Short name shown in footers and compact labels.
    pub short_name: String,
    /// Six-digit RGB hex color (`#rrggbb`).
    pub accent_hex: String,
}

/// Owned input for [`render_certificate_pdf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDocument {
    pub certificate_id: String,
    pub holder_name: String,
    pub course_title: String,
    pub hours_label: Option<String>,
    pub issuer_name: String,
    pub issued_on: String,
    pub expires_on: Option<String>,
    pub verify_url: String,
    /// `"de"` or `"en"`.
    pub locale: String,
    pub brand: Option<PdfBrand>,
}

/// Single line item for [`ZugferdPdfDocument`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZugferdPdfLine {
    pub id: String,
    pub description: String,
    pub quantity_label: String,
    pub unit_label: String,
    pub unit_price_label: String,
    pub tax_rate_label: String,
    pub net_total_label: String,
}

/// Tax breakdown group for [`ZugferdPdfDocument`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZugferdPdfTaxGroup {
    pub label: String,
    pub basis_label: String,
    pub vat_label: String,
    pub notice: Option<String>,
}

/// Owned input for [`render_zugferd_invoice_pdf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZugferdPdfDocument {
    pub invoice_number: String,
    pub document_title: String,
    pub issue_date: String,
    pub due_date: String,
    pub currency: String,
    pub buyer_reference: Option<String>,
    pub seller_lines: Vec<String>,
    pub buyer_lines: Vec<String>,
    pub lines: Vec<ZugferdPdfLine>,
    pub tax_groups: Vec<ZugferdPdfTaxGroup>,
    pub net_total_label: String,
    pub vat_total_label: String,
    pub gross_total_label: String,
    pub payment_terms: Option<String>,
    pub bank_lines: Vec<String>,
    pub notes: Option<String>,
    pub factur_x_xml: String,
    pub brand: Option<PdfBrand>,
}

/// Owned input for [`render_dunning_notice_pdf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DunningNoticeDocument {
    /// Dunning stage (`1`, `2`, or `3`).
    pub stage_number: u8,
    pub stage_label: String,
    pub invoice_number: String,
    pub recipient_name: String,
    pub due_date: String,
    pub as_of_date: String,
    pub new_due_date: String,
    pub overdue_days: i64,
    pub currency: String,
    pub principal_label: String,
    pub dunning_fee_label: String,
    pub interest_label: String,
    pub interest_rate_label: String,
    pub b2b_flat_fee_label: Option<String>,
    pub total_due_label: String,
    pub subject: String,
    pub body: String,
    pub bank_lines: Vec<String>,
    pub brand: Option<PdfBrand>,
}

struct ResolvedBrand<'a> {
    name: &'a str,
    short_name: &'a str,
    accent_hex: String,
}

fn resolve_brand(brand: Option<&PdfBrand>) -> Result<ResolvedBrand<'_>, PdfError> {
    let Some(brand) = brand else {
        return Ok(ResolvedBrand {
            name: DEFAULT_BRAND_NAME,
            short_name: DEFAULT_BRAND_SHORT,
            accent_hex: DEFAULT_ACCENT_HEX.to_owned(),
        });
    };
    let name = brand.name.trim();
    let short_name = brand.short_name.trim();
    if name.is_empty() || short_name.is_empty() {
        return Err(PdfError::Unavailable);
    }
    let hex = validate_hex_color(&brand.accent_hex)?;
    Ok(ResolvedBrand {
        name,
        short_name,
        accent_hex: hex,
    })
}

fn validate_hex_color(raw: &str) -> Result<String, PdfError> {
    let trimmed = raw.trim();
    if trimmed.len() != 7
        || !trimmed.starts_with('#')
        || !trimmed[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(PdfError::Unavailable);
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn check_total_bytes(texts: &[&str]) -> Result<(), PdfError> {
    let mut total = 0usize;
    for text in texts {
        total = total.checked_add(text.len()).ok_or(PdfError::Unavailable)?;
        if total > MAX_TEXT_BYTES {
            return Err(PdfError::Unavailable);
        }
    }
    Ok(())
}

fn push_opt<'a>(out: &mut Vec<&'a str>, value: &'a Option<String>) {
    if let Some(text) = value.as_deref() {
        out.push(text);
    }
}

fn push_slice<'a>(out: &mut Vec<&'a str>, values: &'a [String]) {
    for value in values {
        out.push(value.as_str());
    }
}

fn fmt_err(_: std::fmt::Error) -> PdfError {
    PdfError::Unavailable
}

fn typst_string_array(items: &[String]) -> String {
    let mut out = String::from("(");
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&typst_string_literal(item));
    }
    if items.len() == 1 {
        out.push(',');
    }
    out.push(')');
    out
}

/// Renders a formal A4 landscape certificate PDF containing a brand header,
/// recipient details, course title, issuer metadata, verification ID, and an
/// embedded pure-vector QR SVG encoding `doc.verify_url`.
pub fn render_certificate_pdf(doc: &CertificateDocument) -> Result<Vec<u8>, PdfError> {
    let brand = resolve_brand(doc.brand.as_ref())?;
    let is_de = match doc.locale.as_str() {
        "de" => true,
        "en" => false,
        _ => return Err(PdfError::Unavailable),
    };

    let qr_svg = render_qr_svg(&doc.verify_url)?;
    let mut assets = BTreeMap::new();
    assets.insert("/qr.svg".to_owned(), qr_svg.into_bytes());

    let mut texts = vec![
        brand.name,
        brand.short_name,
        doc.certificate_id.as_str(),
        doc.holder_name.as_str(),
        doc.course_title.as_str(),
        doc.issuer_name.as_str(),
        doc.issued_on.as_str(),
        doc.verify_url.as_str(),
    ];
    push_opt(&mut texts, &doc.hours_label);
    push_opt(&mut texts, &doc.expires_on);
    check_total_bytes(&texts)?;

    let (
        title_label,
        subtitle_label,
        awarded_label,
        completed_label,
        hours_title,
        issued_title,
        expires_title,
        issuer_title,
        verify_id_title,
        verify_hint,
    ) = if is_de {
        (
            "ZERTIFIKAT",
            "Teilnahmebestätigung & Nachweis",
            "Hiermit wird bestätigt, dass",
            "folgende Schulung erfolgreich absolviert hat:",
            "Umfang",
            "Ausstellungsdatum",
            "Gültig bis",
            "Ausgestellt durch",
            "Zertifikats-ID",
            "Echtheit online prüfen:",
        )
    } else {
        (
            "CERTIFICATE",
            "Record of Completion & Achievement",
            "This certifies that",
            "has successfully completed the following course:",
            "Duration",
            "Issued on",
            "Valid until",
            "Issued by",
            "Certificate ID",
            "Verify authenticity online:",
        )
    };

    let mut src = String::with_capacity(4096);
    let doc_title = format!("{title_label} - {}", doc.holder_name);
    writeln!(
        &mut src,
        "#set document(title: {}, author: {}, date: auto)",
        typst_string_literal(&doc_title),
        typst_string_literal(brand.name),
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set text(font: \"{FONT_FAMILY}\", lang: {}, fill: rgb(\"#131f3d\"), size: 10pt)",
        typst_string_literal(if is_de { "de" } else { "en" }),
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set page(paper: \"a4\", flipped: true, margin: (x: 16mm, y: 14mm), fill: rgb(\"#ffffff\"))"
    )
    .map_err(fmt_err)?;

    writeln!(&mut src, "#let accent = rgb(\"{}\")", brand.accent_hex).map_err(fmt_err)?;
    writeln!(&mut src, "#let navy = rgb(\"#131f3d\")").map_err(fmt_err)?;
    writeln!(&mut src, "#let muted = rgb(\"#52607a\")").map_err(fmt_err)?;
    writeln!(&mut src, "#let paper-tint = rgb(\"#fbf9f2\")").map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let brand-name = {}",
        typst_string_literal(brand.name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let brand-short = {}",
        typst_string_literal(brand.short_name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let holder = {}",
        typst_string_literal(&doc.holder_name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let course = {}",
        typst_string_literal(&doc.course_title)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let issuer = {}",
        typst_string_literal(&doc.issuer_name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let issued-on = {}",
        typst_string_literal(&doc.issued_on)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let cert-id = {}",
        typst_string_literal(&doc.certificate_id)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let verify-url = {}",
        typst_string_literal(&doc.verify_url)
    )
    .map_err(fmt_err)?;

    let hours_expr = doc
        .hours_label
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    let expires_expr = doc
        .expires_on
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    writeln!(&mut src, "#let hours-label = {hours_expr}").map_err(fmt_err)?;
    writeln!(&mut src, "#let expires-on = {expires_expr}").map_err(fmt_err)?;

    writeln!(
        &mut src,
        r##"#rect(width: 100%, height: 100%, stroke: (paint: accent, thickness: 1.5pt), inset: 4mm, fill: paper-tint)[
  #rect(width: 100%, height: 100%, stroke: (paint: navy, thickness: 0.5pt), inset: 0pt, fill: white)[
    #block(width: 100%, fill: navy, inset: (x: 12mm, y: 7mm))[
      #grid(columns: (1fr, auto), align: horizon,
        text(fill: white, size: 15pt, tracking: 1.2pt, brand-name),
        text(fill: rgb("#dbe4f7"), size: 9pt, cert-id),
      )
    ]
    #rect(width: 100%, height: 3.5pt, fill: accent)
    #pad(x: 16mm, top: 10mm, bottom: 8mm)[
      #align(center)[
        #text(size: 10pt, fill: accent, tracking: 3pt, {})
        #v(2mm)
        #text(size: 28pt, fill: navy, tracking: 1.5pt, {})
        #v(7mm)
        #text(size: 11pt, fill: muted, {})
        #v(4mm)
        #text(size: 26pt, fill: navy, holder)
        #v(2mm)
        #line(length: 55%, stroke: (paint: accent, thickness: 1pt))
        #v(5mm)
        #text(size: 11pt, fill: muted, {})
        #v(3mm)
        #text(size: 17pt, fill: navy, course)
        #if hours-label != none [
          #v(3mm)
          #text(size: 10.5pt, fill: muted, {} + ": " + hours-label)
        ]
      ]
      #v(1fr)
      #line(length: 100%, stroke: (paint: rgb("#d5dce8"), thickness: 0.6pt))
      #v(5mm)
      #grid(
        columns: (1fr, 1fr, 1fr, auto),
        gutter: 6mm,
        align: bottom,
        [
          #text(size: 7.5pt, fill: muted, {})
          #linebreak()
          #text(size: 10pt, fill: navy, issuer)
          #v(2mm)
          #text(size: 7.5pt, fill: muted, {})
          #linebreak()
          #text(size: 9pt, fill: navy, cert-id)
        ],
        [
          #text(size: 7.5pt, fill: muted, {})
          #linebreak()
          #text(size: 10pt, fill: navy, issued-on)
          #if expires-on != none [
            #v(2mm)
            #text(size: 7.5pt, fill: muted, {})
            #linebreak()
            #text(size: 9.5pt, fill: navy, expires-on)
          ]
        ],
        [
          #text(size: 7.5pt, fill: muted, {})
          #linebreak()
          #text(size: 7pt, fill: muted, verify-url)
          #v(2mm)
          #text(size: 8pt, fill: navy, brand-short)
        ],
        box(
          stroke: (paint: rgb("#d5dce8"), thickness: 0.5pt),
          inset: 1.5mm,
          fill: white,
          image("/qr.svg", width: 25mm, height: 25mm),
        ),
      )
    ]
  ]
]"##,
        typst_string_literal(title_label),
        typst_string_literal(subtitle_label),
        typst_string_literal(awarded_label),
        typst_string_literal(completed_label),
        typst_string_literal(hours_title),
        typst_string_literal(issuer_title),
        typst_string_literal(verify_id_title),
        typst_string_literal(issued_title),
        typst_string_literal(expires_title),
        typst_string_literal(verify_hint),
    )
    .map_err(fmt_err)?;

    let opts = TypstCompileOptions {
        issued_on: Some(doc.issued_on.clone()),
        pdf_a3b: false,
        title: doc_title,
        author: brand.name.to_owned(),
        max_pages: HARD_MAX_PAGES,
        max_bytes: HARD_MAX_BYTES,
    };
    compile_typst_pdf(&src, assets, &opts, &texts)
}

/// Renders a DIN-5008 German invoice PDF conforming to PDF/A-3b with the
/// supplied `doc.factur_x_xml` attached as `factur-x.xml` (`text/xml`).
pub fn render_zugferd_invoice_pdf(doc: &ZugferdPdfDocument) -> Result<Vec<u8>, PdfError> {
    let brand = resolve_brand(doc.brand.as_ref())?;
    if doc.factur_x_xml.trim().is_empty() || doc.factur_x_xml.len() > MAX_XML_BYTES {
        return Err(PdfError::Unavailable);
    }
    if doc.lines.len() > MAX_ITEMS
        || doc.tax_groups.len() > MAX_ITEMS
        || doc.seller_lines.len() > MAX_ITEMS
        || doc.buyer_lines.len() > MAX_ITEMS
        || doc.bank_lines.len() > MAX_ITEMS
    {
        return Err(PdfError::Unavailable);
    }

    let mut texts = vec![
        brand.name,
        brand.short_name,
        doc.invoice_number.as_str(),
        doc.document_title.as_str(),
        doc.issue_date.as_str(),
        doc.due_date.as_str(),
        doc.currency.as_str(),
        doc.net_total_label.as_str(),
        doc.vat_total_label.as_str(),
        doc.gross_total_label.as_str(),
    ];
    push_opt(&mut texts, &doc.buyer_reference);
    push_slice(&mut texts, &doc.seller_lines);
    push_slice(&mut texts, &doc.buyer_lines);
    for line in &doc.lines {
        texts.push(line.id.as_str());
        texts.push(line.description.as_str());
        texts.push(line.quantity_label.as_str());
        texts.push(line.unit_label.as_str());
        texts.push(line.unit_price_label.as_str());
        texts.push(line.tax_rate_label.as_str());
        texts.push(line.net_total_label.as_str());
    }
    for tax in &doc.tax_groups {
        texts.push(tax.label.as_str());
        texts.push(tax.basis_label.as_str());
        texts.push(tax.vat_label.as_str());
        push_opt(&mut texts, &tax.notice);
    }
    push_opt(&mut texts, &doc.payment_terms);
    push_slice(&mut texts, &doc.bank_lines);
    push_opt(&mut texts, &doc.notes);
    check_total_bytes(&texts)?;

    let mut assets = BTreeMap::new();
    assets.insert(
        "/factur-x.xml".to_owned(),
        doc.factur_x_xml.as_bytes().to_vec(),
    );

    let seller_compact = doc.seller_lines.join(" · ");
    let mut src = String::with_capacity(8192);
    let doc_title = format!("{} {}", doc.document_title, doc.invoice_number);

    writeln!(
        &mut src,
        "#set document(title: {}, author: {}, date: auto)",
        typst_string_literal(&doc_title),
        typst_string_literal(brand.name),
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set text(font: \"{FONT_FAMILY}\", lang: \"de\", fill: rgb(\"#131f3d\"), size: 9pt)"
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set page(paper: \"a4\", margin: (top: 18mm, bottom: 20mm, left: 25mm, right: 20mm), footer: context [\n  #line(length: 100%, stroke: (paint: rgb(\"#d5dce8\"), thickness: 0.5pt))\n  #v(2mm)\n  #grid(columns: (1fr, auto),\n    text(size: 7.5pt, fill: rgb(\"#52607a\"), {}),\n    text(size: 7.5pt, fill: rgb(\"#52607a\"), \"Seite \" + str(counter(page).get().first()) + \" von \" + str(counter(page).final().first())),\n  )\n])",
        typst_string_literal(brand.short_name),
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#pdf.attach(\"/factur-x.xml\", relationship: \"alternative\", mime-type: \"text/xml\", description: \"Factur-X / ZUGFeRD XML invoice\")"
    )
    .map_err(fmt_err)?;

    writeln!(&mut src, "#let accent = rgb(\"{}\")", brand.accent_hex).map_err(fmt_err)?;
    writeln!(&mut src, "#let navy = rgb(\"#131f3d\")").map_err(fmt_err)?;
    writeln!(&mut src, "#let muted = rgb(\"#52607a\")").map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let brand-name = {}",
        typst_string_literal(brand.name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let doc-title = {}",
        typst_string_literal(&doc.document_title)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let invoice-no = {}",
        typst_string_literal(&doc.invoice_number)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let issue-date = {}",
        typst_string_literal(&doc.issue_date)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let due-date = {}",
        typst_string_literal(&doc.due_date)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let currency = {}",
        typst_string_literal(&doc.currency)
    )
    .map_err(fmt_err)?;
    let buyer_ref_expr = doc
        .buyer_reference
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    writeln!(&mut src, "#let buyer-ref = {buyer_ref_expr}").map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let seller-compact = {}",
        typst_string_literal(&seller_compact)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let seller-lines = {}",
        typst_string_array(&doc.seller_lines)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let buyer-lines = {}",
        typst_string_array(&doc.buyer_lines)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let bank-lines = {}",
        typst_string_array(&doc.bank_lines)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let net-total = {}",
        typst_string_literal(&doc.net_total_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let vat-total = {}",
        typst_string_literal(&doc.vat_total_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let gross-total = {}",
        typst_string_literal(&doc.gross_total_label)
    )
    .map_err(fmt_err)?;

    let payment_terms_expr = doc
        .payment_terms
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    let notes_expr = doc
        .notes
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    writeln!(&mut src, "#let payment-terms = {payment_terms_expr}").map_err(fmt_err)?;
    writeln!(&mut src, "#let notes = {notes_expr}").map_err(fmt_err)?;

    src.push_str(
        r##"#block(width: 100%, fill: navy, inset: (x: 6mm, y: 4.5mm))[
  #grid(columns: (1fr, auto), align: horizon,
    text(size: 13pt, fill: white, brand-name),
    text(size: 8.5pt, fill: rgb("#dbe4f7"), invoice-no),
  )
]
#rect(width: 100%, height: 2.5pt, fill: accent)
#v(9mm)
// DIN-5008 address window (left 85mm) + metadata box (right)
#grid(
  columns: (85mm, 1fr),
  gutter: 8mm,
  [
    #text(size: 6.5pt, fill: muted, seller-compact)
    #v(2pt)
    #line(length: 100%, stroke: (paint: rgb("#cfd6e2"), thickness: 0.4pt))
    #v(4mm)
    #for line in buyer-lines [
      #text(size: 9.5pt, fill: navy, line)
      #linebreak()
    ]
  ],
  block(
    width: 100%,
    fill: rgb("#fbf9f2"),
    stroke: (paint: rgb("#d5dce8"), thickness: 0.5pt),
    inset: 4mm,
  )[
    #grid(
      columns: (auto, 1fr),
      row-gutter: 2.5pt,
      column-gutter: 4mm,
      text(size: 8pt, fill: muted, "Rechnungsnr.:"), align(right, text(size: 8pt, fill: navy, invoice-no)),
      text(size: 8pt, fill: muted, "Rechnungsdatum:"), align(right, text(size: 8pt, fill: navy, issue-date)),
      text(size: 8pt, fill: muted, "Fälligkeitsdatum:"), align(right, text(size: 8pt, fill: navy, due-date)),
      text(size: 8pt, fill: muted, "Währung:"), align(right, text(size: 8pt, fill: navy, currency)),
    )
    #if buyer-ref != none [
      #v(2.5pt)
      #grid(
        columns: (auto, 1fr),
        column-gutter: 4mm,
        text(size: 8pt, fill: muted, "Referenz:"), align(right, text(size: 8pt, fill: navy, buyer-ref)),
      )
    ]
  ],
)
#v(10mm)
#text(size: 16pt, fill: navy, doc-title)
#v(4mm)
#table(
  columns: (12mm, 1fr, 16mm, 14mm, 24mm, 16mm, 24mm),
  align: (left, left, right, left, right, right, right),
  inset: (x: 4pt, y: 5pt),
  stroke: (x: none, y: (paint: rgb("#dfe4ee"), thickness: 0.4pt)),
  fill: (_, row) => if row == 0 { rgb("#eef2f8") } else if calc.even(row) { rgb("#fafbfd") } else { none },
  table.header(
    text(size: 7.5pt, fill: navy, "Pos."),
    text(size: 7.5pt, fill: navy, "Beschreibung"),
    text(size: 7.5pt, fill: navy, "Menge"),
    text(size: 7.5pt, fill: navy, "Einheit"),
    text(size: 7.5pt, fill: navy, "Einzelpreis"),
    text(size: 7.5pt, fill: navy, "USt."),
    text(size: 7.5pt, fill: navy, "Netto"),
  ),
"##,
    );

    for line in &doc.lines {
        writeln!(
            &mut src,
            "  {}, {}, {}, {}, {}, {}, {},",
            typst_string_literal(&line.id),
            typst_string_literal(&line.description),
            typst_string_literal(&line.quantity_label),
            typst_string_literal(&line.unit_label),
            typst_string_literal(&line.unit_price_label),
            typst_string_literal(&line.tax_rate_label),
            typst_string_literal(&line.net_total_label),
        )
        .map_err(fmt_err)?;
    }
    writeln!(&mut src, ")").map_err(fmt_err)?;
    writeln!(&mut src, "#v(5mm)").map_err(fmt_err)?;

    if !doc.tax_groups.is_empty() {
        writeln!(
            &mut src,
            r##"#text(size: 8.5pt, fill: navy, "Umsatzsteuer-Aufschlüsselung")
#v(2mm)
#table(
  columns: (1fr, 34mm, 34mm),
  align: (left, right, right),
  inset: (x: 4pt, y: 4pt),
  stroke: (x: none, y: (paint: rgb("#dfe4ee"), thickness: 0.4pt)),
  fill: (_, row) => if row == 0 {{ rgb("#eef2f8") }} else {{ none }},
  table.header(
    text(size: 7.5pt, fill: navy, "Steuerkategorie"),
    text(size: 7.5pt, fill: navy, "Bemessungsgrundlage"),
    text(size: 7.5pt, fill: navy, "Steuerbetrag"),
  ),"##
        )
        .map_err(fmt_err)?;
        for group in &doc.tax_groups {
            let label_cell = match group.notice.as_deref().filter(|s| !s.trim().is_empty()) {
                Some(notice) => format!(
                    "[#({}) #linebreak() #text(size: 7pt, fill: muted, {})]",
                    typst_string_literal(&group.label),
                    typst_string_literal(notice),
                ),
                None => typst_string_literal(&group.label),
            };
            writeln!(
                &mut src,
                "  {label_cell}, {}, {},",
                typst_string_literal(&group.basis_label),
                typst_string_literal(&group.vat_label),
            )
            .map_err(fmt_err)?;
        }
        writeln!(&mut src, ")").map_err(fmt_err)?;
        writeln!(&mut src, "#v(4mm)").map_err(fmt_err)?;
    }

    writeln!(
        &mut src,
        r##"#align(right)[
  #block(
    width: 78mm,
    fill: rgb("#fbf9f2"),
    stroke: (paint: accent, thickness: 0.8pt),
    inset: 4mm,
  )[
    #grid(
      columns: (1fr, auto),
      row-gutter: 3pt,
      text(size: 8.5pt, fill: muted, "Nettobetrag:"), text(size: 8.5pt, fill: navy, net-total),
      text(size: 8.5pt, fill: muted, "Umsatzsteuer:"), text(size: 8.5pt, fill: navy, vat-total),
      grid.cell(colspan: 2, line(length: 100%, stroke: (paint: rgb("#cfd6e2"), thickness: 0.5pt))),
      text(size: 10.5pt, fill: navy, "Gesamtbetrag:"), text(size: 10.5pt, fill: navy, gross-total),
    )
  ]
]
#if payment-terms != none [
  #v(5mm)
  #text(size: 8.5pt, fill: navy, "Zahlungsbedingungen")
  #linebreak()
  #text(size: 8.5pt, fill: muted, payment-terms)
]
#if notes != none [
  #v(4mm)
  #text(size: 8.5pt, fill: navy, "Hinweise")
  #linebreak()
  #text(size: 8.5pt, fill: muted, notes)
]
#v(6mm)
#grid(
  columns: (1fr, 1fr),
  gutter: 8mm,
  [
    #text(size: 7.5pt, fill: muted, "Absender")
    #linebreak()
    #for line in seller-lines [
      #text(size: 7.5pt, fill: navy, line)
      #linebreak()
    ]
  ],
  [
    #if bank-lines.len() > 0 [
      #text(size: 7.5pt, fill: muted, "Bankverbindung")
      #linebreak()
      #for line in bank-lines [
        #text(size: 7.5pt, fill: navy, line)
        #linebreak()
      ]
    ]
  ],
)"##
    )
    .map_err(fmt_err)?;

    let opts = TypstCompileOptions {
        issued_on: Some(doc.issue_date.clone()),
        pdf_a3b: true,
        title: doc_title,
        author: brand.name.to_owned(),
        max_pages: HARD_MAX_PAGES,
        max_bytes: HARD_MAX_BYTES,
    };
    compile_typst_pdf(&src, assets, &opts, &texts)
}

/// Renders a formal German dunning notice (Mahnung Stufe 1/2/3) PDF.
pub fn render_dunning_notice_pdf(doc: &DunningNoticeDocument) -> Result<Vec<u8>, PdfError> {
    if !matches!(doc.stage_number, 1..=3) {
        return Err(PdfError::Unavailable);
    }
    if doc.bank_lines.len() > MAX_ITEMS {
        return Err(PdfError::Unavailable);
    }
    let brand = resolve_brand(doc.brand.as_ref())?;
    let stage_accent = match doc.stage_number {
        1 => brand.accent_hex.as_str(),
        2 => "#b45309",
        _ => "#b91c1c",
    };

    let mut texts = vec![
        brand.name,
        brand.short_name,
        doc.stage_label.as_str(),
        doc.invoice_number.as_str(),
        doc.recipient_name.as_str(),
        doc.due_date.as_str(),
        doc.as_of_date.as_str(),
        doc.new_due_date.as_str(),
        doc.currency.as_str(),
        doc.principal_label.as_str(),
        doc.dunning_fee_label.as_str(),
        doc.interest_label.as_str(),
        doc.interest_rate_label.as_str(),
        doc.total_due_label.as_str(),
        doc.subject.as_str(),
        doc.body.as_str(),
    ];
    push_opt(&mut texts, &doc.b2b_flat_fee_label);
    push_slice(&mut texts, &doc.bank_lines);
    check_total_bytes(&texts)?;

    let mut src = String::with_capacity(6144);
    let doc_title = format!("{} - {}", doc.stage_label, doc.invoice_number);
    let overdue_str = doc.overdue_days.to_string();

    writeln!(
        &mut src,
        "#set document(title: {}, author: {}, date: auto)",
        typst_string_literal(&doc_title),
        typst_string_literal(brand.name),
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set text(font: \"{FONT_FAMILY}\", lang: \"de\", fill: rgb(\"#131f3d\"), size: 9.5pt)"
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#set page(paper: \"a4\", margin: (top: 18mm, bottom: 20mm, left: 25mm, right: 20mm), footer: context [\n  #line(length: 100%, stroke: (paint: rgb(\"#d5dce8\"), thickness: 0.5pt))\n  #v(2mm)\n  #grid(columns: (1fr, auto),\n    text(size: 7.5pt, fill: rgb(\"#52607a\"), {}),\n    text(size: 7.5pt, fill: rgb(\"#52607a\"), \"Seite \" + str(counter(page).get().first()) + \" von \" + str(counter(page).final().first())),\n  )\n])",
        typst_string_literal(brand.short_name),
    )
    .map_err(fmt_err)?;

    writeln!(&mut src, "#let accent = rgb(\"{stage_accent}\")").map_err(fmt_err)?;
    writeln!(&mut src, "#let navy = rgb(\"#131f3d\")").map_err(fmt_err)?;
    writeln!(&mut src, "#let muted = rgb(\"#52607a\")").map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let brand-name = {}",
        typst_string_literal(brand.name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let stage-label = {}",
        typst_string_literal(&doc.stage_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let recipient = {}",
        typst_string_literal(&doc.recipient_name)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let invoice-no = {}",
        typst_string_literal(&doc.invoice_number)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let due-date = {}",
        typst_string_literal(&doc.due_date)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let as-of-date = {}",
        typst_string_literal(&doc.as_of_date)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let new-due-date = {}",
        typst_string_literal(&doc.new_due_date)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let overdue-days = {}",
        typst_string_literal(&overdue_str)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let currency = {}",
        typst_string_literal(&doc.currency)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let subject = {}",
        typst_string_literal(&doc.subject)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let body-text = {}",
        typst_string_literal(&doc.body)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let principal-label = {}",
        typst_string_literal(&doc.principal_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let dunning-fee-label = {}",
        typst_string_literal(&doc.dunning_fee_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let interest-label = {}",
        typst_string_literal(&doc.interest_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let interest-rate-label = {}",
        typst_string_literal(&doc.interest_rate_label)
    )
    .map_err(fmt_err)?;
    let b2b_expr = doc
        .b2b_flat_fee_label
        .as_deref()
        .map(typst_string_literal)
        .unwrap_or_else(|| "none".to_owned());
    writeln!(&mut src, "#let b2b-flat-fee = {b2b_expr}").map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let total-due = {}",
        typst_string_literal(&doc.total_due_label)
    )
    .map_err(fmt_err)?;
    writeln!(
        &mut src,
        "#let bank-lines = {}",
        typst_string_array(&doc.bank_lines)
    )
    .map_err(fmt_err)?;

    writeln!(
        &mut src,
        r##"#block(width: 100%, fill: navy, inset: (x: 6mm, y: 4.5mm))[
  #grid(columns: (1fr, auto), align: horizon,
    text(size: 13pt, fill: white, brand-name),
    box(fill: accent, inset: (x: 3mm, y: 1.5mm), radius: 2pt, text(size: 8pt, fill: white, stage-label)),
  )
]
#rect(width: 100%, height: 2.5pt, fill: accent)
#v(9mm)
#grid(
  columns: (85mm, 1fr),
  gutter: 8mm,
  [
    #text(size: 6.5pt, fill: muted, brand-name)
    #v(2pt)
    #line(length: 100%, stroke: (paint: rgb("#cfd6e2"), thickness: 0.4pt))
    #v(4mm)
    #text(size: 10pt, fill: navy, recipient)
  ],
  block(
    width: 100%,
    fill: rgb("#fbf9f2"),
    stroke: (paint: rgb("#d5dce8"), thickness: 0.5pt),
    inset: 4mm,
  )[
    #grid(
      columns: (auto, 1fr),
      row-gutter: 2.5pt,
      column-gutter: 4mm,
      text(size: 8pt, fill: muted, "Mahnstufe:"), align(right, text(size: 8pt, fill: accent, stage-label)),
      text(size: 8pt, fill: muted, "Rechnungsnr.:"), align(right, text(size: 8pt, fill: navy, invoice-no)),
      text(size: 8pt, fill: muted, "Urspr. Fälligkeit:"), align(right, text(size: 8pt, fill: navy, due-date)),
      text(size: 8pt, fill: muted, "Stand:"), align(right, text(size: 8pt, fill: navy, as-of-date)),
      text(size: 8pt, fill: muted, "Verzugstage:"), align(right, text(size: 8pt, fill: navy, overdue-days)),
      text(size: 8pt, fill: muted, "Neue Frist:"), align(right, text(size: 8pt, fill: accent, new-due-date)),
      text(size: 8pt, fill: muted, "Währung:"), align(right, text(size: 8pt, fill: navy, currency)),
    )
  ],
)
#v(10mm)
#text(size: 13pt, fill: navy, subject)
#v(4mm)
#text(size: 9.5pt, fill: navy, body-text)
#v(7mm)
#text(size: 9pt, fill: navy, "Forderungsaufstellung")
#v(2mm)
#table(
  columns: (1fr, 40mm),
  align: (left, right),
  inset: (x: 5pt, y: 5pt),
  stroke: (x: none, y: (paint: rgb("#dfe4ee"), thickness: 0.4pt)),
  fill: (_, row) => if row == 0 {{ rgb("#eef2f8") }} else {{ none }},
  table.header(
    text(size: 8pt, fill: navy, "Position"),
    text(size: 8pt, fill: navy, "Betrag"),
  ),
  "Offener Hauptbetrag (" + invoice-no + ")", principal-label,
  "Mahngebühr", dunning-fee-label,
  "Verzugszinsen (" + interest-rate-label + ")", interest-label,
)
#if b2b-flat-fee != none [
  #v(-1pt)
  #table(
    columns: (1fr, 40mm),
    align: (left, right),
    inset: (x: 5pt, y: 5pt),
    stroke: (x: none, y: (paint: rgb("#dfe4ee"), thickness: 0.4pt)),
    "Verzugspauschale (§ 288 Abs. 5 BGB)", b2b-flat-fee,
  )
]
#v(2mm)
#block(
  width: 100%,
  fill: rgb("#fbf9f2"),
  stroke: (paint: accent, thickness: 0.9pt),
  inset: (x: 5pt, y: 5pt),
)[
  #grid(columns: (1fr, auto),
    text(size: 10.5pt, fill: navy, "Gesamtforderung (zahlbar bis " + new-due-date + "):"),
    text(size: 10.5pt, fill: accent, total-due),
  )
]
#if bank-lines.len() > 0 [
  #v(7mm)
  #text(size: 8.5pt, fill: navy, "Bankverbindung")
  #linebreak()
  #for line in bank-lines [
    #text(size: 8.5pt, fill: muted, line)
    #linebreak()
  ]
]"##
    )
    .map_err(fmt_err)?;

    let opts = TypstCompileOptions {
        issued_on: Some(doc.as_of_date.clone()),
        pdf_a3b: false,
        title: doc_title,
        author: brand.name.to_owned(),
        max_pages: HARD_MAX_PAGES,
        max_bytes: HARD_MAX_BYTES,
    };
    compile_typst_pdf(&src, BTreeMap::new(), &opts, &texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_brand() -> PdfBrand {
        PdfBrand {
            name: "Luminovia Training & Consulting GmbH".to_owned(),
            short_name: "Luminovia".to_owned(),
            accent_hex: "#1747B5".to_owned(),
        }
    }

    fn sample_certificate() -> CertificateDocument {
        CertificateDocument {
            certificate_id: "LUM-2026-0042".to_owned(),
            holder_name: "Erika Mustermann".to_owned(),
            course_title: "Arbeitssicherheit & Brandschutz für Führungskräfte".to_owned(),
            hours_label: Some("16 UE (12 Zeitstunden)".to_owned()),
            issuer_name: "Luminovia Training & Consulting GmbH".to_owned(),
            issued_on: "2026-12-25".to_owned(),
            expires_on: Some("2028-12-25".to_owned()),
            verify_url: "https://portal.luminovia.example/verify/LUM-2026-0042".to_owned(),
            locale: "de".to_owned(),
            brand: Some(sample_brand()),
        }
    }

    fn sample_zugferd() -> ZugferdPdfDocument {
        ZugferdPdfDocument {
            invoice_number: "RE-2026-1001".to_owned(),
            document_title: "Rechnung".to_owned(),
            issue_date: "2026-12-25".to_owned(),
            due_date: "2027-01-08".to_owned(),
            currency: "EUR".to_owned(),
            buyer_reference: Some("991-12345-67".to_owned()),
            seller_lines: vec![
                "Luminovia Training & Consulting GmbH".to_owned(),
                "Musterstraße 10".to_owned(),
                "10115 Berlin".to_owned(),
                "USt-IdNr.: DE123456789".to_owned(),
            ],
            buyer_lines: vec![
                "Beispiel AG".to_owned(),
                "Einkauf / Buchhaltung".to_owned(),
                "Hauptstraße 42".to_owned(),
                "80331 München".to_owned(),
            ],
            lines: vec![
                ZugferdPdfLine {
                    id: "1".to_owned(),
                    description: "Inhouse-Seminar Kommunikation & Führung (Tagessatz)".to_owned(),
                    quantity_label: "2".to_owned(),
                    unit_label: "Tag".to_owned(),
                    unit_price_label: "1.200,00 €".to_owned(),
                    tax_rate_label: "19 %".to_owned(),
                    net_total_label: "2.400,00 €".to_owned(),
                },
                ZugferdPdfLine {
                    id: "2".to_owned(),
                    description: "Schulungsunterlagen & digitale Begleitmaterialien".to_owned(),
                    quantity_label: "12".to_owned(),
                    unit_label: "Stk.".to_owned(),
                    unit_price_label: "25,00 €".to_owned(),
                    tax_rate_label: "19 %".to_owned(),
                    net_total_label: "300,00 €".to_owned(),
                },
            ],
            tax_groups: vec![ZugferdPdfTaxGroup {
                label: "USt. 19 % (Regelsteuersatz)".to_owned(),
                basis_label: "2.700,00 €".to_owned(),
                vat_label: "513,00 €".to_owned(),
                notice: Some("Leistungsdatum entspricht Rechnungsdatum.".to_owned()),
            }],
            net_total_label: "2.700,00 €".to_owned(),
            vat_total_label: "513,00 €".to_owned(),
            gross_total_label: "3.213,00 €".to_owned(),
            payment_terms: Some("Zahlbar innerhalb von 14 Tagen ohne Abzug.".to_owned()),
            bank_lines: vec![
                "IBAN: DE89370400440532013000".to_owned(),
                "BIC: COBADEFFXXX".to_owned(),
            ],
            notes: Some("Vielen Dank für Ihren Auftrag!".to_owned()),
            factur_x_xml: r#"<?xml version="1.0" encoding="UTF-8"?><rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"></rsm:CrossIndustryInvoice>"#.to_owned(),
            brand: Some(sample_brand()),
        }
    }

    fn sample_dunning(stage: u8) -> DunningNoticeDocument {
        DunningNoticeDocument {
            stage_number: stage,
            stage_label: format!("{stage}. Mahnung"),
            invoice_number: "RE-2026-1001".to_owned(),
            recipient_name: "Beispiel AG".to_owned(),
            due_date: "2026-11-30".to_owned(),
            as_of_date: "2026-12-25".to_owned(),
            new_due_date: "2027-01-05".to_owned(),
            overdue_days: 25,
            currency: "EUR".to_owned(),
            principal_label: "3.213,00 €".to_owned(),
            dunning_fee_label: "5,00 €".to_owned(),
            interest_label: "26,95 €".to_owned(),
            interest_rate_label: "12,27 % p.a.".to_owned(),
            b2b_flat_fee_label: if stage >= 2 {
                Some("40,00 €".to_owned())
            } else {
                None
            },
            total_due_label: if stage >= 2 {
                "3.284,95 €".to_owned()
            } else {
                "3.244,95 €".to_owned()
            },
            subject: format!("{stage}. Mahnung zu Rechnung RE-2026-1001"),
            body: "Sehr geehrte Damen und Herren,\n\ntrotz Fälligkeit konnten wir bislang keinen Zahlungseingang feststellen. Bitte überweisen Sie den offenen Gesamtbetrag bis zur genannten Frist.".to_owned(),
            bank_lines: vec![
                "Kontoinhaber: Luminovia Training & Consulting GmbH".to_owned(),
                "IBAN: DE89370400440532013000".to_owned(),
            ],
            brand: Some(sample_brand()),
        }
    }

    fn unwrap_pdf(result: Result<Vec<u8>, PdfError>, label: &str) -> Vec<u8> {
        match result {
            Ok(bytes) => bytes,
            Err(PdfError::UnsupportedGlyph) => panic!("{label}: unexpected UnsupportedGlyph"),
            Err(PdfError::Unavailable) => panic!("{label}: unexpected Unavailable"),
        }
    }

    #[test]
    fn certificate_pdf_renders_valid_pdf_for_de_and_en() {
        let de_pdf = unwrap_pdf(
            render_certificate_pdf(&sample_certificate()),
            "de certificate",
        );
        assert!(de_pdf.starts_with(b"%PDF-"));
        assert!(de_pdf.len() <= HARD_MAX_BYTES);

        let mut en_cert = sample_certificate();
        en_cert.locale = "en".to_owned();
        en_cert.holder_name = r#"Jane #eval("x") $100 @ref <tag> "Doe""#.to_owned();
        en_cert.hours_label = None;
        en_cert.expires_on = None;
        en_cert.brand = None;
        let en_pdf = unwrap_pdf(render_certificate_pdf(&en_cert), "en certificate");
        assert!(en_pdf.starts_with(b"%PDF-"));
        assert!(en_pdf.len() <= HARD_MAX_BYTES);
    }

    #[test]
    fn certificate_pdf_rejects_notdef_glyph_and_bad_locale() {
        let mut missing = sample_certificate();
        missing.holder_name = "Alice \u{10fffe}".to_owned();
        assert!(matches!(
            render_certificate_pdf(&missing),
            Err(PdfError::UnsupportedGlyph)
        ));

        let mut bad_locale = sample_certificate();
        bad_locale.locale = "fr".to_owned();
        assert!(matches!(
            render_certificate_pdf(&bad_locale),
            Err(PdfError::Unavailable)
        ));
    }

    #[test]
    fn zugferd_pdf_contains_pdfa3b_and_factur_x_attachment_markers() {
        let pdf = unwrap_pdf(
            render_zugferd_invoice_pdf(&sample_zugferd()),
            "zugferd invoice",
        );
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() <= HARD_MAX_BYTES);

        let text = String::from_utf8_lossy(&pdf);
        assert!(
            text.contains("factur-x.xml"),
            "missing factur-x.xml attachment marker"
        );
        assert!(
            text.contains("/AFRelationship/Alternative")
                || text.contains("/AFRelationship /Alternative"),
            "missing /AFRelationship /Alternative marker"
        );
        assert!(
            text.contains("/Subtype/text#2Fxml") || text.contains("/Subtype /text#2Fxml"),
            "missing /Subtype /text#2Fxml MIME type on embedded file"
        );
        assert!(
            text.contains("<pdfaid:part>3</pdfaid:part>") || text.contains("pdfaid:part=\"3\""),
            "missing exact PDF/A part 3 XMP metadata"
        );
        assert!(
            text.contains("<pdfaid:conformance>B</pdfaid:conformance>")
                || text.contains("pdfaid:conformance=\"B\""),
            "missing exact PDF/A conformance B XMP metadata"
        );
    }

    #[test]
    fn zugferd_pdf_rejects_empty_xml() {
        let mut doc = sample_zugferd();
        doc.factur_x_xml = "   ".to_owned();
        assert!(matches!(
            render_zugferd_invoice_pdf(&doc),
            Err(PdfError::Unavailable)
        ));
    }

    #[test]
    fn dunning_notice_pdf_renders_all_three_stages_and_rejects_invalid_stage() {
        for stage in 1..=3 {
            let pdf = unwrap_pdf(
                render_dunning_notice_pdf(&sample_dunning(stage)),
                &format!("dunning stage {stage}"),
            );
            assert!(pdf.starts_with(b"%PDF-"));
            assert!(pdf.len() <= HARD_MAX_BYTES);
        }
        assert!(matches!(
            render_dunning_notice_pdf(&sample_dunning(0)),
            Err(PdfError::Unavailable)
        ));
        assert!(matches!(
            render_dunning_notice_pdf(&sample_dunning(4)),
            Err(PdfError::Unavailable)
        ));
    }
}
