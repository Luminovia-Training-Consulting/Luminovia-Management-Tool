use crate::commands::{path, setting_uuid, uid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn account_fence() -> SelectStatement {
    let target = Query::select()
        .column("id")
        .from(("private", "deletion_account_target"))
        .take();
    let active_plan = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_plans"), "d")
        .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.deletion_review_plan")))
        .and_where(Expr::col(("d", "kind")).eq("account"))
        .and_where(Expr::col(("d", "target_id")).equals(("p", "id")))
        .and_where(Expr::col(("d", "actor_id")).eq(uid()))
        .and_where(Expr::col(("d", "expires_at")).gt(Func::cust("clock_timestamp")))
        .and_where(
            Expr::col(("d", "snapshot"))
                .binary(PgBinOper::GetJsonField, "blockers")
                .eq(Expr::val("[]").cast_as("jsonb")),
        )
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "deletion_operations"), "o")
                    .and_where(Expr::col(("o", "plan_id")).equals(("d", "id")))
                    .take(),
            )
            .not(),
        )
        .take();
    let original_active = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "profiles"), "original")
        .and_where(Expr::col(("original", "id")).equals(("p", "id")))
        .and_where(Expr::col(("original", "active")))
        .take();

    Query::select()
        .columns([("p", "id"), ("p", "active")])
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).in_subquery(target))
        .and_where(path().eq("/rpc/deletion_confirm"))
        .and_where(Expr::exists(active_plan))
        .and_where(
            Expr::col(("p", "active"))
                .not()
                .or(Expr::exists(original_active)),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn account_fence_requires_current_account_plan_without_operations() {
        let sql = account_fence().to_string(PostgresQueryBuilder);
        for expected in [
            r#""p"."id" IN (SELECT "id" FROM "private"."deletion_account_target")"#,
            "deletion_confirm",
            "deletion_review_plan",
            r#""d"."kind" = 'account'"#,
            r#""d"."target_id" = "p"."id""#,
            r#""d"."actor_id" = auth.uid()"#,
            "'blockers'",
            r#"FROM "private"."deletion_operations" AS "o""#,
            r#"NOT "p"."active""#,
            r#""original"."active""#,
        ] {
            assert!(sql.contains(expected), "{expected} missing from {sql}");
        }
    }
}
