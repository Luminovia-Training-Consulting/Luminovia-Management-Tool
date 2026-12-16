//! Read projections for enquiry options, inbox and detail.
use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement, extension::postgres::PgExpr};

pub(super) enum Choice {
    Company,
    Template,
    Staff,
}

pub(super) async fn choices(db: &mut PgConnection, kind: Choice) -> Result<Vec<(String, String)>> {
    let table = match kind {
        Choice::Company => "intake_clients",
        Choice::Template => "intake_templates",
        Choice::Staff => "intake_staff",
    };
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("label")
            .from(("private", table))
            .order_by("label", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn inbox_query(status: &str, at: Option<&str>, key: Option<&str>, limit: i64) -> SelectStatement {
    let mut q = Query::select();
    q.expr_as(Expr::col(("e", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("company_name"),
            "company_name",
        )
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("topic"),
            "topic",
        )
        .expr_as(
            Expr::col(("e", "payload")).cast_json_field("email"),
            "email",
        )
        .columns(["status", "version"])
        .expr_as(
            Expr::col(("e", "received_at")).cast_as("text"),
            "received_at",
        )
        .expr_as(Expr::col(("e", "updated_at")).cast_as("text"), "updated_at")
        .column("responsible_name")
        .from_as(("private", "intake_records"), "e");
    if !status.is_empty() {
        q.and_where(Expr::col(("e", "status")).eq(status.to_owned()));
    }
    if let Some((cursor_at, cursor_key)) = at.zip(key) {
        q.and_where(
            Expr::tuple([Expr::col(("e", "updated_at")), Expr::col(("e", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(cursor_at.to_owned())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                    uuid(cursor_key),
                ],
            )),
        );
    }
    q.order_by(("e", "updated_at"), Order::Desc)
        .order_by(("e", "id"), Order::Desc)
        .limit(limit as u64)
        .to_owned()
}

pub(super) async fn inbox(
    db: &mut PgConnection,
    status: &str,
    at: Option<&str>,
    key: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&inbox_query(status, at, key, limit));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn history(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("h", "id")).cast_as("text"), "id")
            .columns(["action", "reason", "actor_name"])
            .expr_as(Expr::col(("h", "created_at")).cast_as("text"), "created_at")
            .from_as(("private", "intake_history"), "h")
            .and_where(Expr::col(("h", "enquiry_id")).eq(uuid(key)))
            .order_by(("h", "created_at"), Order::Asc)
            .order_by(("h", "id"), Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_binds_cursor_and_orders_by_source_columns() {
        let (sql, _) = statement(&inbox_query(
            "reviewing",
            Some("2026-01-01T00:00:00Z"),
            Some("00000000-0000-0000-0000-000000000001"),
            41,
        ));
        assert!(!sql.0.as_str().contains("reviewing"));
        assert!(!sql.0.as_str().contains("2026-01-01"));
        assert!(
            sql.0
                .as_str()
                .contains(r#"ORDER BY "e"."updated_at" DESC, "e"."id" DESC"#)
        );
        assert!(sql.0.as_str().contains("timestamptz"));
        assert!(sql.0.as_str().contains("uuid"));
    }
}
