use crate::commands::{setting, uid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn empty_json() -> Expr {
    Expr::val("[]").cast_as("jsonb")
}

pub(super) fn completion_guard(complete: Expr) -> SelectStatement {
    let permit = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_permits"), "p")
        .and_where(Expr::col(("p", "operation_id")).equals(("o", "id")))
        .and_where(Expr::col(("p", "actor_id")).equals(("o", "actor_id")))
        .and_where(
            Expr::col(("p", "id"))
                .cast_as("text")
                .eq(setting("private.deletion_permit")),
        )
        .and_where(Expr::col(("p", "expires_at")).gt(Func::cust("clock_timestamp")))
        .take();
    let plan =
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_plans"), "plan")
            .and_where(Expr::col(("plan", "id")).equals(("o", "plan_id")))
            .and_where(Expr::col(("plan", "actor_id")).equals(("o", "actor_id")))
            .and_where(Expr::col(("plan", "kind")).equals(("o", "kind")))
            .and_where(Expr::col(("plan", "target_id")).equals(("o", "target_id")))
            .and_where(
                Expr::col(("plan", "snapshot"))
                    .binary(PgBinOper::GetJsonField, "blockers")
                    .eq(empty_json()),
            )
            .and_where(
                Expr::col(("o", "status"))
                    .is_in(["pending", "failed"])
                    .and(Expr::col(("o", "scope")).eq(
                        Expr::col(("plan", "snapshot")).binary(PgBinOper::GetJsonField, "scope"),
                    ))
                    .or(Expr::col(("o", "status"))
                        .eq("completed")
                        .and(Expr::col(("o", "completed_at")).is_not_null())
                        .and(Expr::col(("o", "scope")).eq(empty_json()))
                        .and(Expr::col(("o", "objects")).eq(empty_json()))),
            )
            .take();

    Query::select()
        .columns([
            ("o", "id"),
            ("o", "actor_id"),
            ("o", "plan_id"),
            ("o", "kind"),
            ("o", "target_id"),
            ("o", "applied"),
            ("o", "status"),
            ("o", "completed_at"),
            ("o", "objects"),
            ("o", "scope"),
        ])
        .from_as(("private", "removal_operations"), "o")
        .and_where(Expr::col(("o", "applied")))
        .and_where(Expr::col(("o", "actor_id")).eq(uid()))
        .and_where(
            Expr::col(("o", "id"))
                .cast_as("text")
                .eq(setting("private.deletion_operation")),
        )
        .and_where(complete)
        .and_where(Expr::exists(permit))
        .and_where(Expr::exists(plan))
        .take()
}

pub(super) fn completion() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "actor_id",
            "plan_id",
            "kind",
            "target_id",
            "applied",
            "status",
            "completed_at",
            "objects",
            "scope",
        ])
        .from(("private", "removal_completion_guard"))
        .and_where(Expr::col("status").is_in(["pending", "failed"]))
        .take()
}

pub(super) fn plans(complete: Expr) -> SelectStatement {
    let authorized = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "removal_operations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_permits"),
            "perm",
            Expr::col(("perm", "operation_id"))
                .equals(("o", "id"))
                .and(Expr::col(("perm", "actor_id")).equals(("o", "actor_id")))
                .and(Expr::col(("perm", "expires_at")).gt(Func::cust("clock_timestamp"))),
        )
        .and_where(
            Expr::col(("o", "id"))
                .cast_as("text")
                .eq(setting("private.deletion_operation")),
        )
        .and_where(
            Expr::col(("perm", "id"))
                .cast_as("text")
                .eq(setting("private.deletion_permit")),
        )
        .and_where(Expr::col(("o", "actor_id")).eq(uid()))
        .and_where(Expr::col(("o", "kind")).equals(("p", "kind")))
        .and_where(Expr::col(("o", "target_id")).equals(("p", "target_id")))
        .and_where(Expr::col(("o", "status")).eq("completed"))
        .and_where(Expr::col(("o", "applied")))
        .and_where(Expr::col(("o", "scope")).eq(empty_json()))
        .and_where(Expr::col(("o", "objects")).eq(empty_json()))
        .take();

    Query::select()
        .columns([
            ("p", "id"),
            ("p", "actor_id"),
            ("p", "kind"),
            ("p", "target_id"),
        ])
        .from_as(("private", "deletion_plans"), "p")
        .and_where(complete)
        .and_where(Expr::exists(authorized))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn completion_requires_applied_plan_and_live_actor_permit() {
        let complete = Expr::val(true);
        let sql = completion_guard(complete.clone()).to_string(PostgresQueryBuilder);
        for expected in [
            r#""o"."applied""#,
            r#""o"."actor_id" = auth.uid()"#,
            "private.deletion_operation",
            "private.deletion_permit",
            r#""p"."expires_at" > clock_timestamp()"#,
            r#""plan"."snapshot" -> 'blockers'"#,
            r#""plan"."snapshot" -> 'scope'"#,
            r#""o"."objects" = CAST('[]' AS jsonb)"#,
        ] {
            assert!(sql.contains(expected), "{expected} missing from {sql}");
        }
        let completion = completion().to_string(PostgresQueryBuilder);
        assert!(completion.contains(r#""status" IN ('pending', 'failed')"#));
        let plans = plans(Expr::val(true)).to_string(PostgresQueryBuilder);
        assert!(plans.contains(r#""o"."status" = 'completed'"#));
        assert!(plans.contains(r#""perm"."expires_at" > clock_timestamp()"#));
    }
}
