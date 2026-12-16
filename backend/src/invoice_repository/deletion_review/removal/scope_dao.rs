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
            let check = selection_dao::Review::Other.reference(
                parent,
                predicate,
                fk,
                s.selector(&fk.child),
            )?;
            if check.exists(db).await? {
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
    selection_dao::record_keys(db, catalog, table, predicate, false).await
}
