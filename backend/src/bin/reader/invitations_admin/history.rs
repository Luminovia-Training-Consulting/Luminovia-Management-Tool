use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement, UnionType,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

pub(super) fn invite_retry_scope() -> SelectStatement {
    Query::select()
        .columns([("d", "status"), ("d", "delivery_class_bound")])
        .expr_as(c("d", "class_id").is_not_null(), "has_class")
        .from_as(
            ("private", "company_participant_invitation_dispatches"),
            "d",
        )
        .join_as(
            InnerJoin,
            ("private", "account_invite_actor"),
            "a",
            c("d", "invitation_id")
                .equals(("a", "source_id"))
                .and(c("d", "organisation_id").equals(("a", "org"))),
        )
        .and_where(c("a", "path").eq("/rpc/reserve_invitation_delivery_retry"))
        .and_where(c("a", "manage"))
        .and_where(c("a", "mail"))
        .take()
}

pub(super) fn invite_address_taken() -> SelectStatement {
    let addresses = Query::select()
        .column("address")
        .from(("private", "invite_company"))
        .union(
            UnionType::All,
            Query::select()
                .column("address")
                .from(("private", "invite_academy"))
                .take(),
        )
        .take();
    let pending = Query::select()
        .expr(true)
        .from_as(("public", "invitation_requests"), "r")
        .join_as(
            InnerJoin,
            ("private", "invite_company"),
            "a",
            c("r", "email").equals(("a", "address")),
        )
        .and_where(c("r", "superseded_at").is_null())
        .take();
    Query::select()
        .expr_as(Expr::val(true), "taken")
        .from_as(("auth", "users"), "u")
        .and_where(Func::lower(c("u", "email")).in_subquery(addresses))
        .union(UnionType::All, pending)
        .take()
}

pub(super) fn invite_academy_activity() -> SelectStatement {
    let cutoff = Expr::from(Func::cust("pg_catalog.statement_timestamp"))
        .sub(Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 1].map(Expr::val)));
    let own = c("r", "actor_id").equals(("a", "id"));
    let destination = c("r", "email").equals(("a", "address"));
    let local = c("r", "installation_id").equals(("a", "installation_id"));
    Query::select()
        .expr_as(own.clone(), "own")
        .expr_as(destination.clone(), "destination")
        .expr_as(local.clone(), "local_installation")
        .columns([("r", "mode"), ("r", "status"), ("r", "created_at")])
        .from_as(("private", "academy_account_requests"), "r")
        .join_as(
            CrossJoin,
            ("private", "invite_academy"),
            "a",
            Expr::val(true),
        )
        .and_where(
            c("r", "created_at")
                .gt(cutoff)
                .and(own.or(local).or(destination.clone()))
                .or(destination.and(c("r", "status").is_in(["reserved", "cleanup"]))),
        )
        .take()
}

pub(super) fn retry_access() -> Expr {
    c("a", "path")
        .eq("/rpc/reserve_invitation_delivery_retry")
        .and(c("a", "mail"))
}

pub(super) fn reservation_access() -> Expr {
    c("a", "manage").and(
        c("a", "path")
            .eq("/rpc/reserve_account_invitation")
            .or(retry_access()),
    )
}

pub(super) fn invite_previous() -> SelectStatement {
    let own = c("r", "actor_id").equals(("a", "id"));
    let same = c("r", "idempotency_key").equals(("a", "request_key"));
    let retry = c("r", "retry_of").equals(("a", "source_id"));
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "status"),
            ("r", "email"),
            ("r", "requested_role"),
            ("r", "organisation_id"),
            ("r", "display_name"),
        ])
        .expr_as(own.clone(), "own")
        .expr_as(same.clone(), "same_key")
        .expr_as(retry.clone(), "replacement")
        .column(("r", "superseded_at"))
        .from_as(("public", "invitation_requests"), "r")
        .join_as(
            CrossJoin,
            ("private", "account_invite_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(reservation_access())
        .and_where(
            own.and(same)
                .or(c("r", "email")
                    .equals(("a", "address"))
                    .and(c("r", "superseded_at").is_null()))
                .or(retry),
        )
        .take()
}

pub(super) fn invite_recent() -> SelectStatement {
    let cutoff = Expr::from(Func::cust("pg_catalog.now"))
        .sub(Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 0, 15].map(Expr::val)));
    Query::select()
        .column(("r", "created_at"))
        .from_as(("public", "invitation_requests"), "r")
        .join_as(
            InnerJoin,
            ("private", "account_invite_actor"),
            "a",
            c("a", "id").equals(("r", "actor_id")),
        )
        .and_where(c("a", "manage"))
        .and_where(c("r", "created_at").gt(cutoff))
        .take()
}

#[test]
fn retry_history_preserves_time_bounds_and_nullable_ownership_facts() {
    let activity = invite_academy_activity().to_string(sea_query::PostgresQueryBuilder);
    assert!(
        activity.contains("make_interval(0, 0, 0, 0, 1)")
            && activity.contains("'reserved', 'cleanup'")
    );
    let recent = invite_recent().to_string(sea_query::PostgresQueryBuilder);
    assert!(recent.contains("make_interval(0, 0, 0, 0, 0, 15)"));
    let prior = invite_previous().to_string(sea_query::PostgresQueryBuilder);
    assert!(prior.contains(r#""r"."retry_of" = "a"."source_id" AS "replacement""#));
}
