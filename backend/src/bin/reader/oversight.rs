//! Privileged administration activity and mail diagnostics. Neither secret
//! UUIDs nor connection credentials are projected, including during writes.
use super::{Projection, commands::Commands};
use crate::commands::{path, scalar_field, setting};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use std::io::{self, Write};

#[path = "oversight/actor.rs"]
mod actor;
#[path = "oversight/failures.rs"]
mod failures;
#[path = "oversight/invites.rs"]
mod invites;
#[path = "oversight/payments.rs"]
mod payments;
#[path = "oversight/transport.rs"]
mod transport;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("oversight_actor", actor::oversight_actor()),
    built_view!("oversight_activity", activity()),
    built_view!("oversight_payments", payments::oversight_payments()),
    built_view!("oversight_transport", transport::oversight_transport()),
    built_view!("oversight_tests", transport::oversight_tests()),
    built_view!("oversight_invites", invites::oversight_invites()),
    built_view!("oversight_dispatch", invites::oversight_dispatch()),
    built_view!("oversight_academy", invites::oversight_academy()),
    built_view!("oversight_failures", failures::oversight_failures()),
    built_view!("oversight_retries", failures::oversight_retries()),
];

fn activity() -> SelectStatement {
    // Without an actor-bound cutoff the timestamp comparison cannot pass.
    let cutoff = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.audit_floor"))
            .arg(""),
    )
    .cast_as("timestamptz");
    Query::select()
        .columns([
            ("e", "id"),
            ("p", "display_name"),
            ("e", "action"),
            ("e", "resource_id"),
            ("e", "created_at"),
            ("e", "resource_kind"),
            ("e", "changed_fields"),
        ])
        .from_as(("private", "administration_activity"), "e")
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "actor_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "oversight_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("e", "created_at")).gt(cutoff))
        .and_where(
            Expr::col(("a", "legacy")).or(Expr::col(("a", "activity")).and(
                Expr::col(("e", "action")).is_not_in([
                    "course.chat_inspected",
                    "course.retained_attendance_inspected",
                    "course.retained_files_inspected",
                    "course.retained_file_download_authorized",
                    "course_submissions.review_accessed",
                ]),
            )),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "oversight_write_",
        path()
            .eq("/rpc/clear_administration_activity")
            .and(scalar_field("oversight_actor", "can_clear")),
        &[(
            "activity",
            "id",
            "private.administration_activity",
            Expr::col("id").is_not_null(),
            "select,delete",
        )],
    )
}

#[test]
fn oversight_activity_keeps_cutoff_and_privileged_clear_scope() {
    let sql = activity().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("luminovia.audit_floor") && sql.contains("timestamptz"));
    assert!(sql.contains("course.retained_file_download_authorized"));
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert!(sql.contains("/rpc/clear_administration_activity"));
    assert!(sql.contains(r#"SELECT "can_clear" FROM "private"."oversight_actor""#));
    assert!(sql.contains("grant select,delete on private.oversight_write_activity"));
}
