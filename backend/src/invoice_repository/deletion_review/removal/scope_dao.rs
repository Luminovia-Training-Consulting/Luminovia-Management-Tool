//! Transitional boundary for selectors rebuilt by Scope. They contain validated
//! identifiers, catalogue joins and fixed Rust rules, never persisted plan text.
//! Only reads are permitted here. Writes consume the resulting bound key arrays.
use super::*;
pub(super) async fn check_references(
    db: &mut PgConnection,
    c: &Catalog,
    s: &Scope,
    before_handover: bool,
) -> Result<()> {
    s.preserve_payments(c)?;
    for (parent, predicate) in &s.0 {
        catalog::table(parent)?;
        for fk in c.references(parent) {
            // Only the reviewed account's ownership edge can be released.
            // Every other room reference blocks, even during preflight.
            if before_handover && parent == "public.profiles" && fk.chat_owner() {
                continue;
            }
            catalog::table(&fk.child)?;
            let covered = s.selector(&fk.child).unwrap_or_else(|| "false".into());
            let sql = format!(
                "select 1 from {} x where ({covered}) is not true and exists(select from {parent} y where ({}) and {}) limit 1",
                fk.child,
                predicate.replace("x.", "y."),
                fk.join("y")
            );
            if sqlx::query(AssertSqlSafe(sql))
                .persistent(false)
                .fetch_optional(&mut *db)
                .await?
                .is_some()
            {
                return Err(CHANGED);
            }
        }
    }
    Ok(())
}

pub(super) async fn capture(
    db: &mut PgConnection,
    catalog: &Catalog,
    table: &str,
    predicate: &str,
) -> Result<Vec<String>> {
    let keys = catalog.primary_key(table)?;
    let select = format!("select row({keys})::text from {table} x where {predicate} limit 50001");
    let ids = checked(
        sqlx::query_scalar::<_, String>(AssertSqlSafe(select))
            .persistent(false)
            .fetch_all(&mut *db)
            .await?,
    )?;
    Ok(ids)
}
