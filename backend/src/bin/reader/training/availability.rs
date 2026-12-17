//! Fixed availability and finance projections for training management.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn grant(permission: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(permission))
            .take(),
    )
}

fn actor_flag(flag: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "training_actor"))
            .and_where(Expr::col(flag))
            .take(),
    )
}

pub(super) fn training_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "time_zone"), ("a", "gross")])
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("availability.read_shared"), "capacity")
        .from_as(("private", "analytics_actor"), "a")
        .and_where(Expr::col(("a", "jobs")))
        .take()
}

pub(super) fn training_shares() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "user_id"),
            ("p", "display_name"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "kind"),
        ])
        .from_as(("public", "lecturer_availability"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("s", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("s", "share_with_management")))
        .and_where(actor_flag("capacity"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .take()
}

pub(super) fn training_booked() -> SelectStatement {
    Query::select()
        .columns([("s", "lecturer_id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "claim_id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "training_shares"), "a")
                .and_where(Expr::col(("a", "user_id")).equals(("s", "lecturer_id")))
                .and_where(Expr::col(("a", "kind")).eq("available"))
                .and_where(Expr::col(("a", "starts_at")).lt(Expr::col(("s", "ends_at"))))
                .and_where(Expr::col(("a", "ends_at")).gt(Expr::col(("s", "starts_at"))))
                .take(),
        ))
        .take()
}

pub(super) fn training_receivables() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "total_amount"),
            ("i", "currency"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "organisation_id"),
            ("o", "name"),
        ])
        .from_as(("private", "settlement_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("i", "organisation_id")),
        )
        .and_where(Expr::col(("i", "gross")))
        .and_where(actor_flag("gross"))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn projections_keep_authorization_and_overlap_predicates() {
        let render = |q: SelectStatement| q.to_string(PostgresQueryBuilder);
        let actor = render(training_actor());
        assert!(actor.contains(r#""permission" = 'courses.manage'"#));
        assert!(actor.contains(r#""permission" = 'availability.read_shared'"#));
        assert!(actor.contains(r#"WHERE "a"."jobs""#));
        let shares = render(training_shares());
        assert!(shares.contains(r#""s"."share_with_management""#));
        assert!(shares.contains(r#""private"."training_actor" WHERE "capacity""#));
        assert!(shares.contains(r#""u"."role" IN ('lecturer', 'senior_lecturer')"#));
        let booked = render(training_booked());
        assert!(booked.contains(r#""s"."released_at" IS NULL"#));
        assert!(
            booked
                .contains(r#""a"."starts_at" < "s"."ends_at" AND "a"."ends_at" > "s"."starts_at""#)
        );
        let receivables = render(training_receivables());
        assert!(receivables.contains(r#"WHERE "i"."gross""#));
        assert!(receivables.contains(r#""private"."training_actor" WHERE "gross""#));
    }
}
