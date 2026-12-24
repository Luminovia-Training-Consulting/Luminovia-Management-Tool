//! Bound reads for personal and shared availability.
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn capability(column: &'static str) -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "personal_capabilities"))
        .and_where(Expr::col(column))
        .to_owned()
}

async fn has_capability(db: &mut PgConnection, column: &'static str) -> Result<bool, sqlx::Error> {
    let (sql, args) = builder::statement(&capability(column));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn shared_capability(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    has_capability(db, "shared").await
}

pub(super) async fn staff_capability(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    has_capability(db, "staff").await
}

fn window_query(shared: bool, start: String, end: String) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(builder::text("id"), "id")
        .expr_as(builder::text("user_id"), "user_id");
    if shared {
        query.column("display_name");
    }
    query
        .column("kind")
        .expr_as(builder::text("starts_at"), "starts_at")
        .expr_as(builder::text("ends_at"), "ends_at")
        .column("time_zone");
    if shared {
        query.from_as(("private", "personal_shared"), "a");
    } else {
        query
            .columns(["notes", "share_with_management", "version"])
            .expr_as(builder::text("created_at"), "created_at")
            .expr_as(builder::text("updated_at"), "updated_at")
            .from_as(("private", "personal_availability"), "a");
    }
    query
        .and_where(
            Expr::col(("a", "starts_at")).lt(Expr::val(end).cast_as("text").cast_as("timestamptz")),
        )
        .and_where(
            Expr::col(("a", "ends_at")).gt(Expr::val(start).cast_as("text").cast_as("timestamptz")),
        )
        .order_by(("a", "starts_at"), sea_query::Order::Asc);
    if shared {
        query.order_by(("a", "user_id"), sea_query::Order::Asc);
    }
    query
        .order_by(("a", "id"), sea_query::Order::Asc)
        .limit(if shared { 1000 } else { 500 })
        .to_owned()
}

pub(super) async fn windows(
    db: &mut PgConnection,
    shared: bool,
    start: String,
    end: String,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(&window_query(shared, start, end));
    sqlx::query_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_bounds_are_bound_and_ordered() {
        let start = "2026-01-01T00:00:00Z";
        let end = "2026-02-01T00:00:00Z";
        let (sql, _) = builder::statement(&window_query(true, start.into(), end.into()));
        assert!(!sql.0.contains(start) && !sql.0.contains(end));
        assert!(sql.0.contains("$1") && sql.0.contains("$2"));
        assert!(sql.0.contains(r#""a"."user_id" ASC"#));
        assert!(sql.0.ends_with("LIMIT $3"));
    }
}
