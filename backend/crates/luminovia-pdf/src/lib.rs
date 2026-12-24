//! Private rendering of authorized document lines.

pub mod pdf;

pub use pdf::{PdfError, render_pdf, render_pdf_bytes, render_pdf_value};
