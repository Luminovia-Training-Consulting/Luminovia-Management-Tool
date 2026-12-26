use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

pub(super) async fn push_config(
    db: &mut PgConnection,
) -> Result<Option<(bool, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["enabled", "public_key"])
            .from(("private", "notice_push")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn devices_query(now: String) -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .column("label")
        .expr_as(text("device_token"), "device_token")
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("expires_at"), "expires_at")
        .from(("private", "notice_devices"))
        .and_where(
            Expr::col("expires_at").gt(Expr::val(now).cast_as("text").cast_as("timestamptz")),
        )
        .order_by(("notice_devices", "created_at"), Order::Asc)
        .order_by(("notice_devices", "id"), Order::Asc)
        .limit(50)
        .to_owned()
}

pub(super) struct Device {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) device_token: String,
    pub(super) created_at: String,
    pub(super) expires_at: String,
}

pub(super) async fn devices(
    db: &mut PgConnection,
    now: String,
) -> Result<Vec<Device>, sqlx::Error> {
    let (sql, args) = statement(&devices_query(now));
    let rows = sqlx::query_as_with::<_, (String, String, String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, label, device_token, created_at, expires_at)| Device {
            id,
            label,
            device_token,
            created_at,
            expires_at,
        })
        .collect())
}

pub(super) async fn active_ids(
    db: &mut PgConnection,
    now: String,
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "notice_devices"))
            .and_where(
                Expr::col("expires_at").gt(Expr::val(now).cast_as("text").cast_as("timestamptz")),
            )
            .limit(5),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_query_binds_cutoff_and_orders_native_columns() {
        let cutoff = "2026-12-16T00:00:00Z";
        let (sql, _) = statement(&devices_query(cutoff.to_owned()));
        assert!(!sql.0.contains(cutoff));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains(r#""notice_devices"."created_at" ASC"#));
        assert!(sql.0.contains(r#""notice_devices"."id" ASC"#));
    }
}
