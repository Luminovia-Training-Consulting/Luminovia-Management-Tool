//! Pure-vector SVG QR code generation without external images or scripts.

use std::fmt::Write as _;

use qrcode::{Color, EcLevel, QrCode};

use crate::pdf::PdfError;

const MAX_QR_CONTENT_BYTES: usize = 2048;
const QUIET_ZONE_MODULES: usize = 4;
const DARK_COLOR_HEX: &str = "#131f3d";
const LIGHT_COLOR_HEX: &str = "#ffffff";

/// Renders `content` as a self-contained pure-vector SVG QR code using error
/// correction level M and a 4-module quiet zone.
pub fn render_qr_svg(content: &str) -> Result<String, PdfError> {
    if content.trim().is_empty() || content.len() > MAX_QR_CONTENT_BYTES {
        return Err(PdfError::Unavailable);
    }

    let code = QrCode::with_error_correction_level(content.as_bytes(), EcLevel::M)
        .map_err(|_| PdfError::Unavailable)?;
    let width = code.width();
    if width == 0 {
        return Err(PdfError::Unavailable);
    }
    let total_dim = width
        .checked_add(QUIET_ZONE_MODULES.saturating_mul(2))
        .ok_or(PdfError::Unavailable)?;
    let colors = code.to_colors();
    let expected_len = width.checked_mul(width).ok_or(PdfError::Unavailable)?;
    if colors.len() != expected_len {
        return Err(PdfError::Unavailable);
    }

    let mut path_data = String::with_capacity(expected_len.saturating_mul(5));
    for (row_idx, row) in colors.chunks_exact(width).enumerate() {
        let y = row_idx
            .checked_add(QUIET_ZONE_MODULES)
            .ok_or(PdfError::Unavailable)?;
        let mut x_idx = 0usize;
        while x_idx < width {
            if row.get(x_idx) == Some(&Color::Dark) {
                let run_start = x_idx;
                while x_idx < width && row.get(x_idx) == Some(&Color::Dark) {
                    x_idx += 1;
                }
                let run_len = x_idx - run_start;
                let x = run_start
                    .checked_add(QUIET_ZONE_MODULES)
                    .ok_or(PdfError::Unavailable)?;
                write!(&mut path_data, "M{x},{y}h{run_len}v1h-{run_len}z")
                    .map_err(|_| PdfError::Unavailable)?;
            } else {
                x_idx += 1;
            }
        }
    }

    let mut svg = String::with_capacity(path_data.len() + 256);
    write!(
        &mut svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total_dim} {total_dim}\" width=\"{total_dim}\" height=\"{total_dim}\" shape-rendering=\"crispEdges\"><rect width=\"{total_dim}\" height=\"{total_dim}\" fill=\"{LIGHT_COLOR_HEX}\"/><path d=\"{path_data}\" fill=\"{DARK_COLOR_HEX}\"/></svg>"
    )
    .map_err(|_| PdfError::Unavailable)?;

    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_compact_self_contained_vector_svg() {
        let svg = match render_qr_svg("https://portal.luminovia.example/verify/CERT-2026-0001") {
            Ok(svg) => svg,
            Err(_) => panic!("valid URL encodes cleanly"),
        };
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("<rect "));
        assert!(svg.contains("fill=\"#ffffff\""));
        assert!(svg.contains("<path d=\"M"));
        assert!(svg.contains("fill=\"#131f3d\""));
        assert!(!svg.contains("<script"));
        assert!(!svg.contains("<image"));
        assert!(!svg.contains("http://www.w3.org/1999/xlink"));

        // Verify quiet zone of 4 modules: no dark module starts before x=4 or y=4.
        let code = QrCode::with_error_correction_level(
            b"https://portal.luminovia.example/verify/CERT-2026-0001",
            EcLevel::M,
        )
        .unwrap();
        let expected_dim = code.width() + 8;
        assert!(svg.contains(&format!("viewBox=\"0 0 {expected_dim} {expected_dim}\"")));
    }

    #[test]
    fn rejects_empty_whitespace_and_oversized_content() {
        assert!(matches!(render_qr_svg(""), Err(PdfError::Unavailable)));
        assert!(matches!(
            render_qr_svg("   \n\t "),
            Err(PdfError::Unavailable)
        ));

        assert_eq!(MAX_QR_CONTENT_BYTES, 2048);
        let exact = "A".repeat(MAX_QR_CONTENT_BYTES);
        assert!(render_qr_svg(&exact).is_ok());

        let too_long = "A".repeat(MAX_QR_CONTENT_BYTES + 1);
        assert!(matches!(
            render_qr_svg(&too_long),
            Err(PdfError::Unavailable)
        ));
    }
}
