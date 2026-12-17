//! Course chat has distinct read-only company access and active poster
//! membership. Inspection is a separate, audited administrative path.
use super::{Projection, commands::Commands};
use luminovia_backend::file_verification::{
    ACADEMY_FORMAT, FILE_VALIDATION_RECEIPT, SCANNER_PREFIX,
};
use sea_query::{Expr, ExprTrait};

fn file_receipt() -> Expr {
    Expr::col(("v", "scanner_version"))
        .like(format!("{SCANNER_PREFIX}%"))
        .or(Expr::col(("v", "scanner_version")).eq(FILE_VALIDATION_RECEIPT))
}

fn academy_receipt() -> Expr {
    Expr::col(("v", "scanner_version")).eq(ACADEMY_FORMAT)
}

#[path = "discussions/identity.rs"]
mod identity;
#[path = "discussions/inspection.rs"]
mod inspection;
#[path = "discussions/scope.rs"]
mod scope;
#[cfg(test)]
#[path = "discussions/tests.rs"]
mod tests;
#[path = "discussions/upload.rs"]
mod upload;
#[path = "discussions/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("discussion_actor", identity::discussion_actor()),
    built_view!("discussion_course", identity::discussion_course()),
    built_view!("discussion_rooms", identity::discussion_rooms()),
    built_view!("discussion_inspection", inspection::discussion_inspection()),
    built_view!("discussion_messages", inspection::discussion_messages()),
    built_view!("discussion_files", inspection::discussion_files()),
    built_view!("discussion_protection", scope::discussion_protection()),
    built_view!("discussion_settings", scope::discussion_settings()),
    built_view!("discussion_managed", scope::discussion_managed()),
    built_view!("discussion_assignment", scope::discussion_assignment()),
    built_view!("discussion_poster", scope::discussion_poster()),
    built_view!("discussion_upload", upload::discussion_upload()),
    built_view!("course_chat_write_scope", scope::course_chat_write_scope()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
