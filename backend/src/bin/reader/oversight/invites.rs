//! Stale invitation delivery cases visible to mail oversight.
use crate::commands::setting;
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

fn stale() -> Expr {
    let cutoff = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.invite_stale_before"))
            .arg(""),
    )
    .cast_as("timestamptz");
    Expr::col(("i", "created_at")).lt(cutoff)
}

fn actor_gate(internal: bool) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail"))
            .and_where(if internal {
                Expr::col("edition").eq("internal")
            } else {
                Expr::col("edition").ne("internal")
            })
            .take(),
    )
}

pub(super) fn oversight_invites() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "email"),
            ("i", "created_at"),
            ("i", "completed_at"),
            ("i", "delivery_rejected"),
        ])
        .expr_as(Expr::col(("i", "auth_user_id")).is_null(), "unclaimed")
        .columns([("i", "requested_role"), ("i", "organisation_id")])
        .from_as(("public", "invitation_requests"), "i")
        .and_where(Expr::col(("i", "superseded_at")).is_null())
        .and_where(
            Expr::col(("i", "status"))
                .eq("failed")
                .or(Expr::col(("i", "status")).eq("reserved").and(stale())),
        )
        .and_where(actor_gate(true))
        .take()
}

pub(super) fn oversight_dispatch() -> SelectStatement {
    Query::select()
        .column(("i", "id"))
        .columns([("d", "status"), ("d", "delivery_class_bound")])
        .expr_as(Expr::col(("d", "class_id")).is_not_null(), "placed")
        .from_as(("private", "oversight_invites"), "i")
        .join_as(
            InnerJoin,
            ("private", "company_participant_invitation_dispatches"),
            "d",
            Expr::col(("d", "invitation_id"))
                .equals(("i", "id"))
                .and(Expr::col(("d", "organisation_id")).equals(("i", "organisation_id"))),
        )
        .and_where(Expr::col(("i", "requested_role")).eq("participant"))
        .take()
}

pub(super) fn oversight_academy() -> SelectStatement {
    let current_course = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "c")
            .and_where(Expr::col(("c", "id")).equals(("i", "delivery_course_id")))
            .and_where(Expr::col(("c", "organisation_id")).equals(("i", "organisation_id")))
            .and_where(Expr::col(("c", "archived_at")).is_null())
            .take(),
    );
    let retried = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "academy_account_requests"), "later")
            .and_where(Expr::col(("later", "retry_of")).equals(("i", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "email"),
            ("i", "created_at"),
            ("i", "delivery_rejected"),
            ("i", "status"),
        ])
        .expr_as(Expr::col(("i", "user_id")).is_null(), "unclaimed")
        .columns([("i", "company_invitation"), ("i", "delivery_course_bound")])
        .expr_as(current_course, "current_course")
        .from_as(("private", "academy_account_requests"), "i")
        .and_where(Expr::col(("i", "mode")).eq("invite"))
        .and_where(
            Expr::col(("i", "status"))
                .is_in(["failed", "cleanup"])
                .or(Expr::col(("i", "status")).eq("reserved").and(stale())),
        )
        .and_where(retried.not())
        .and_where(actor_gate(false))
        .take()
}

#[test]
fn oversight_invites_keep_staleness_retry_and_edition_boundaries() {
    use sea_query::PostgresQueryBuilder;
    let invites = oversight_invites().to_string(PostgresQueryBuilder);
    let dispatch = oversight_dispatch().to_string(PostgresQueryBuilder);
    let academy = oversight_academy().to_string(PostgresQueryBuilder);
    assert!(invites.contains("luminovia.invite_stale_before"));
    assert!(invites.contains(r#""i"."created_at" <"#));
    assert!(invites.contains("superseded_at"));
    assert!(invites.contains("edition"));
    assert!(dispatch.contains("organisation_id"));
    assert!(dispatch.contains("participant"));
    assert!(academy.contains("retry_of"));
    assert!(academy.contains("archived_at"));
    assert!(academy.contains("edition"));
    assert!(academy.contains("cleanup"));
}
