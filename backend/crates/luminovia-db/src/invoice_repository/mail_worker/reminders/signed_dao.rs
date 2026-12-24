//! Reminder writes and deployment signatures share the same query builder.
use super::{INVALID, PendingReminders, PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, InsertStatement, OnConflict, Query};

fn insert_query(users: &[String], kinds: &[String], resources: &[String]) -> InsertStatement {
    // PostgreSQL 10+ advances these set-returning projections in lockstep.
    let expand = |values: &[String]| {
        Expr::from(Func::cust("unnest").arg(Expr::val(values.to_vec()).cast_as("text[]")))
    };
    Query::insert()
        .into_table(("private", "relay_reminder_insert"))
        .columns(["user_id", "kind", "resource_id"])
        .select_from_checked(
            Query::select()
                .expr(expand(users).cast_as("uuid"))
                .expr(expand(kinds))
                .expr(expand(resources).cast_as("uuid"))
                .take(),
        )
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().expr(text("id")))
        .take()
}

pub fn reminder_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| statement(&insert_query(&[], &[], &[])).0.0);
    SQL.as_str()
}

pub(super) async fn insert(
    db: &mut PgConnection,
    pending: &PendingReminders,
) -> Result<Vec<String>> {
    if pending.users.len() != pending.kinds.len() || pending.users.len() != pending.resources.len()
    {
        return Err(INVALID);
    }
    let (sql, args) = statement(&insert_query(
        &pending.users,
        &pending.kinds,
        &pending.resources,
    ));
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

#[test]
fn reminder_signature_binds_all_three_columns() {
    let ids = ["sensitive".to_owned()];
    let (sql, args) = statement(&insert_query(&ids, &ids, &ids));
    assert_eq!(reminder_signature(), sql.0);
    assert!(!sql.0.contains("sensitive"));
    assert_eq!(args.0.0.len(), 3);
}
