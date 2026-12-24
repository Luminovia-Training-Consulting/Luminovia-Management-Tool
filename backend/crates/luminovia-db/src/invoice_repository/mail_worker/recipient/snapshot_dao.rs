//! PostgreSQL SET TRANSACTION SNAPSHOT requires a literal, before the first
//! query. Only accept the opaque identifier exported from the worker transaction.
use super::{INVALID, Result, Tx};
use crate::transaction_dao::Profile as TxProfile;
use sqlx::PgPool;

fn valid(id: &str) -> bool {
    if id.len() > 64 {
        return false;
    }
    let mut parts = id.split('-');
    for _ in 0..2 {
        if !parts
            .next()
            .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return false;
        }
    }
    parts
        .next()
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        && parts.next().is_none()
}
fn snapshot_command(snapshot: &str) -> Result<sqlx::AssertSqlSafe<String>> {
    if !valid(snapshot) {
        return Err(INVALID);
    }
    const PREFIX: &str = "set transaction snapshot '";
    let mut sql = String::with_capacity(PREFIX.len() + snapshot.len() + 1);
    sql.push_str(PREFIX);
    sql.push_str(snapshot);
    sql.push('\'');
    Ok(sqlx::AssertSqlSafe(sql))
}
pub(super) async fn import(pool: &PgPool, snapshot: &str) -> Result<Tx<'static>> {
    let command = snapshot_command(snapshot)?;
    let mut tx = TxProfile::Snapshot.pool(pool).await?;
    sqlx::query(command)
        .persistent(false)
        .execute(&mut *tx)
        .await?;
    local_context!(&mut *tx,"role"=>@fixed:"authenticated","statement_timeout"=>@fixed:"3000ms")
        .await?;
    Ok(tx)
}
#[test]
fn accepts_postgres_snapshot_identifiers_only() {
    assert!(valid("00000003-000000AB-1"));
    assert_eq!(
        snapshot_command("00000003-000000AB-1").unwrap().0,
        "set transaction snapshot '00000003-000000AB-1'"
    );
    for bad in [
        "",
        "-",
        "00000003-000000AB-",
        "00000003-000000AB-1-2",
        "00000003-000000AB-1'",
        "000000ZZ-00000000-1",
    ] {
        assert!(!valid(bad));
        assert!(snapshot_command(bad).is_err());
    }
}
