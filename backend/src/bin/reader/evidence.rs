//! Attendance evidence. Only a confirmed submission is visible to an
//! organisation. Draft notes and invoice identifiers are protected separately.
use super::{Projection, commands::Commands};
use crate::commands::{path, setting, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

#[path = "evidence/history.rs"]
mod history;
#[path = "evidence/invoices.rs"]
mod invoices;
#[path = "evidence/scope.rs"]
mod scope;
#[path = "evidence/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("evidence_actor", scope::evidence_actor()),
    built_view!("evidence_sessions", scope::evidence_sessions()),
    built_view!("evidence_invoice_items", invoices::evidence_invoice_items()),
    built_view!("evidence_submissions", history::evidence_submissions()),
    built_view!("evidence_events", history::evidence_events()),
    built_view!("evidence_reviewers", reviewers()),
];

fn session() -> Expr {
    setting("luminovia.evidence_id")
}

fn session_pin(column: Expr) -> Expr {
    column.cast_as("text").eq(session())
}

fn reviewers() -> SelectStatement {
    let own_session = Query::select()
        .expr(1)
        .from_as(("private", "evidence_sessions"), "r")
        .and_where(Expr::col(("r", "own")))
        .and_where(Expr::col(("r", "teacher")))
        .and_where(session_pin(Expr::col(("r", "id"))))
        .take();
    Query::select()
        .distinct()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "rp",
            Expr::col(("rp", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).ne(uid()))
        .and_where(Expr::col(("rp", "permission")).is_in(["courses.manage", "finance.manage"]))
        .and_where(path().eq("/rpc/submit_delivery"))
        .and_where(Expr::exists(own_session))
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn reviewer_scope_requires_own_teacher_session_and_the_submit_route() {
    let sql = reviewers().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "DISTINCT",
        r#""p"."id" <> auth.uid()"#,
        "/rpc/submit_delivery",
        "luminovia.evidence_id",
        r#""r"."own""#,
        r#""r"."teacher""#,
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
