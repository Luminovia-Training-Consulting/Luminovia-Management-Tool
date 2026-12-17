//! Catalogue snapshots. Read only the resource selected by the transaction.
//! Course dependencies are facts, not permission to read individual learners.
use super::{Projection, commands::Commands};
use crate::commands::path;
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

#[path = "catalogue_courses/dependencies.rs"]
mod dependencies;
#[path = "catalogue_courses/export.rs"]
mod export;
#[path = "catalogue_courses/library.rs"]
mod library;
#[path = "catalogue_courses/selected.rs"]
mod selected;
#[path = "catalogue_courses/write.rs"]
mod write;

fn library_scope() -> Expr {
    path().eq("/rpc/course_library").and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational"))
            .take(),
    ))
}

fn lms_company(company: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).eq(company))
            .take(),
    )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("library_templates", library::library_templates()),
    built_view!("library_topics", library::library_topics()),
    built_view!("library_runs", library::library_runs()),
    built_view!("library_customers", library::library_customers()),
    built_view!("library_slots", library::library_slots()),
    built_view!("library_offers_v2", library::library_offers_v2()),
    built_view!("library_offer_slots", library::library_offer_slots()),
    built_view!("library_assignments", library::library_assignments()),
    built_view!("library_export_runs", export::library_export_runs()),
    built_view!("library_export_sessions", export::library_export_sessions()),
    built_view!("library_export_topics", export::library_export_topics()),
    built_view!("library_blocks", export::library_blocks()),
    built_view!("library_sources", export::library_sources()),
    built_view!("library_linked_runs", export::library_linked_runs()),
    built_view!("library_linked_sessions", export::library_linked_sessions()),
    built_view!("catalogue_template", selected::catalogue_template()),
    built_view!("catalogue_subjects", selected::catalogue_subjects()),
    built_view!("catalogue_runs", selected::catalogue_runs()),
    built_view!("catalogue_offers", selected::catalogue_offers()),
    built_view!("catalogue_times", selected::catalogue_times()),
    built_view!(
        "catalogue_dependencies",
        dependencies::catalogue_dependencies()
    ),
    built_view!("exam_editors", selected::exam_editors()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
