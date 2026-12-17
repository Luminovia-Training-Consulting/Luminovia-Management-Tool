//! Every grant is bound to the exact signed-in request and selected revision.
//! Only the three legacy path-bearing contracts project storage keys.
use super::{Projection, commands::Commands};
#[path = "access_files/documents.rs"]
mod documents;
#[path = "access_files/exam.rs"]
mod exam;
#[path = "access_files/keys.rs"]
mod keys;
#[path = "access_files/material.rs"]
mod material;
#[path = "access_files/retained.rs"]
mod retained;
#[path = "access_files/verified.rs"]
mod verified;
#[path = "access_files/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("access_file_keys", keys::access_file_keys()),
    built_view!("access_file_request", keys::access_file_request()),
    built_view!("access_file_portfolio", verified::portfolio()),
    built_view!("access_file_chat", verified::chat()),
    built_view!(
        "access_file_retained_run",
        retained::access_file_retained_run()
    ),
    built_view!("access_file_retained", retained::access_file_retained()),
    built_view!("access_file_material", material::access_file_material()),
    // Include in the installer's optional website attachment exclusion list.
    built_view!(
        "access_file_exam_revisions",
        exam::access_file_exam_revisions()
    ),
    built_view!("access_file_exam_window", exam::access_file_exam_window()),
    built_view!("access_file_exam", exam::access_file_exam()),
    built_view!("access_file_scan", verified::scan()),
    built_view!("access_file_brand", documents::access_file_brand()),
    built_view!(
        "access_file_completion",
        documents::access_file_completion()
    ),
    built_view!("access_file_report", documents::access_file_report()),
    built_view!("access_file_minutes", documents::access_file_minutes()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
