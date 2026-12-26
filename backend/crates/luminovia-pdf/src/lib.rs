//! Private rendering of authorized document lines and structured Typst PDFs.

pub mod documents;
pub mod pdf;
pub mod qr;
pub mod typst_engine;

pub use documents::{
    CertificateDocument, DunningNoticeDocument, PdfBrand, ZugferdPdfDocument, ZugferdPdfLine,
    ZugferdPdfTaxGroup, render_certificate_pdf, render_dunning_notice_pdf,
    render_zugferd_invoice_pdf,
};
pub use pdf::{PdfError, render_pdf, render_pdf_bytes, render_pdf_value};
pub use qr::render_qr_svg;
pub use typst_engine::{
    EvictGuard, TypstCompileOptions, compile_typst_pdf, escape_typst, typst_string_literal,
};
