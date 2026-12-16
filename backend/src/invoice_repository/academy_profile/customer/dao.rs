use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

pub(super) async fn settings(db: &mut PgConnection) -> Result<Option<(i32, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr_as(text("settings"), "settings")
            .from(("private", "academy_customer_mutate_settings")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn contact(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("available")
            .from(("private", "academy_customer_contact")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn save(
    db: &mut PgConnection,
    org: &str,
    revision: i32,
    wire: String,
    exists: bool,
) -> Result<()> {
    if exists {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS)
            .bind(revision).bind(wire).execute(&mut *db).await?;
    } else {
        sqlx::query(
            crate::invoice_repository::business_activity::CREATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS,
        )
        .bind(org)
        .bind(revision)
        .bind(wire)
        .execute(&mut *db)
        .await?;
    }
    sqlx::query(crate::admin_activity::ACADEMY_CUSTOMER_MUTATE_AUDIT)
        .bind(org)
        .execute(db)
        .await?;
    Ok(())
}
