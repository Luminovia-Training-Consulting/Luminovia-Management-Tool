//! Bound attendance register projections.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn members(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let c = |table: &'static str, column: &'static str| Expr::col((table, column));
    let (sql, args) = statement(
        Query::select()
            .expr_as(c("m", "user_id").cast_as("text"), "user_id")
            .column(("m", "name"))
            .column(("a", "state"))
            .column(("a", "register_status"))
            .expr_as(c("a", "arrival_at").cast_as("text"), "arrival_at")
            .expr_as(c("a", "departure_at").cast_as("text"), "departure_at")
            .expr_as(c("a", "staff_note"), "note")
            .column(("a", "version"))
            .from_as(("private", "att_members"), "m")
            .join_as(
                JoinType::LeftJoin,
                ("private", "att_marks"),
                "a",
                c("a", "user_id")
                    .equals(("m", "user_id"))
                    .and(c("a", "run_id").equals(("m", "run_id"))),
            )
            .order_by(("m", "name"), Order::Asc)
            .order_by(("m", "user_id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn history(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    for column in ["id", "user_id", "actor_id", "old_state", "new_state"] {
        q.expr_as(Expr::col(("x", column)).cast_as("text"), column);
    }
    q.column(("x", "reason"))
        .expr_as(Expr::col(("x", "created_at")).cast_as("text"), "created_at")
        .from_as(("private", "att_audit"), "x")
        .order_by(("x", "created_at"), Order::Desc)
        .order_by(("x", "id"), Order::Desc);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn evidence(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    for column in ["id", "resource_id", "version_id"] {
        q.expr_as(Expr::col(("x", column)).cast_as("text"), column);
    }
    q.column(("x", "name"))
        .expr_as(
            Expr::col(("x", "attached_at")).cast_as("text"),
            "attached_at",
        )
        .from_as(("private", "att_evidence"), "x")
        .order_by(("x", "attached_at"), Order::Asc)
        .order_by(("x", "id"), Order::Asc);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn scope(
    db: &mut PgConnection,
) -> Result<Option<(bool, bool, bool, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col(("s", "edition")).eq(Expr::Constant("internal".into())),
                "internal",
            )
            .column(("s", "premium"))
            .column(("s", "standard_only"))
            .column(("c", "class_name"))
            .from_as(("private", "att_scope"), "s")
            .join_as(
                JoinType::LeftJoin,
                ("private", "att_class"),
                "c",
                Expr::col(("c", "id")).equals(("s", "id")),
            ),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn admin(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "att_lock_roles"))
            .and_where(Expr::col("role").eq(Expr::Constant("admin".into())))
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

fn zone_query(org: &str) -> sea_query::SelectStatement {
    Query::select()
        .column(("r", "time_zone"))
        .from_as(("private", "att_inspect_run"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "att_inspect_company"),
            "c",
            Expr::col(("c", "id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("c", "id")).eq(crate::invoice_repository::builder::uuid(org)))
        .lock_with_tables(LockType::Share, ["r", "c"])
        .take()
}

pub(super) async fn zone(db: &mut PgConnection, org: &str) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(&zone_query(org));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{PostgresQueryBuilder, Value};

    #[test]
    fn inspection_binds_organisation_and_shares_both_relation_locks() {
        let org = "00000000-0000-0000-0000-000000000001";
        let (sql, args) = zone_query(org).build(PostgresQueryBuilder);
        assert!(sql.as_str().ends_with(r#"FOR SHARE OF "r", "c""#), "{sql}");
        assert_eq!(args.0, vec![Value::from(org)]);
    }
}
