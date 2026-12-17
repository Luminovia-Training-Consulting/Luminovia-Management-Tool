//! Run, registration and publication scope. A participant may withdraw only
//! their own enrolment. Changing its state must not invalidate chat cleanup.
use super::{Projection, commands::Commands};
#[path = "enrolments/read.rs"]
mod read;
#[path = "enrolments/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("enrol_context", read::enrol_context()),
    built_view!("enrol_course", read::enrol_course()),
    built_view!("enrol_people", read::enrol_people()),
    built_view!("enrol_roster", read::enrol_roster()),
    built_view!("enrol_slots", read::enrol_slots()),
    built_view!("enrol_target", read::enrol_target()),
    built_view!("enrol_claims", read::enrol_claims()),
    built_view!("enrol_premium", read::enrol_premium()),
    built_view!("enrol_welcome", read::enrol_welcome()),
    built_view!("enrol_welcome_files", enrol_welcome_files()),
    built_view!("enrol_resource_fences", read::enrol_resource_fences()),
    built_view!("enrol_jobs", read::enrol_jobs()),
    built_view!("enrol_instructors", read::enrol_instructors()),
    built_view!("enrol_rooms", read::enrol_rooms()),
    built_view!("enrol_events", read::enrol_events()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

fn enrol_welcome_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    Query::select()
        .columns([
            ("x", "id"),
            ("x", "audience"),
            ("c", "staff"),
            ("c", "learner"),
        ])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "enrol_premium"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(crate::materials::material_file_filters())
        .take()
}
