//! Rotation retains the exact command authenticated by the consent hook.
use super::{BATCH, PgConnection, Result};
use luminovia_backend::invoice_repository::builder::{statement, text};
use sea_query::{Expr, Func, LockType, Order, Query};

pub(super) async fn configuration(
    db: &mut PgConnection,
    installation: &str,
) -> Result<(Option<String>, bool)> {
    let (s, v) = statement(
        Query::select()
            .expr(
                Func::cust("set_config")
                    .arg("luminovia.push_installation")
                    .arg(installation.to_owned())
                    .arg(true),
            )
            .expr(
                Func::cust("pg_advisory_xact_lock").arg(
                    Func::cust("hashtextextended")
                        .arg("portal:push-key")
                        .arg(0i64),
                ),
            ),
    );
    sqlx::query_with(s, v).execute(&mut *db).await?;
    let (s, v) = statement(
        Query::select()
            .columns(["public_key", "enabled"])
            .from(("portal_push", "configuration"))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(s, v).fetch_one(db).await
}
pub(super) async fn devices(db: &mut PgConnection) -> Result<Vec<(String, i64)>> {
    let (s, v) = statement(
        Query::select()
            .expr(text("id"))
            .column("consent_generation")
            .from(("portal_push", "devices"))
            .and_where(Expr::col("active"))
            .order_by(("devices", "id"), Order::Asc)
            .limit(BATCH as u64)
            .lock(LockType::Update),
    );
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn rotate(
    db: &mut PgConnection,
    ids: Vec<String>,
    old: Vec<i64>,
    next: Vec<i64>,
) -> Result<u64> {
    Ok(sqlx::query(luminovia_backend::PUSH_KEY_ROTATION)
        .bind(ids)
        .bind(old)
        .bind(next)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn save(db: &mut PgConnection, key: String, enabled: bool) -> Result<u64> {
    let (s, v) = statement(
        Query::update()
            .table(("portal_push", "configuration"))
            .value("public_key", key)
            .value("enabled", enabled)
            .and_where(Expr::col("singleton")),
    );
    Ok(sqlx::query_with(s, v).execute(db).await?.rows_affected())
}
