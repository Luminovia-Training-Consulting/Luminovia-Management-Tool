use super::controls::Kind;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::PgConnection;
pub(super) async fn current(
    db: &mut PgConnection,
    kind: Kind,
    write: bool,
) -> Result<Option<bool>, sqlx::Error> {
    let (lock, read) = match kind {
        Kind::Lecturer => ("takeover_write_profiles", "takeover_people"),
        Kind::Organisation => ("takeover_write_companies", "takeover_companies"),
    };
    if write {
        let (sql, args) = statement(
            Query::select()
                .column("id")
                .from(("private", lock))
                .lock(LockType::NoKeyUpdate),
        );
        if sqlx::query_with(sql, args)
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(None);
        }
    }
    let (sql, args) = statement(Query::select().column("exempt").from(("private", read)));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn change(
    db: &mut PgConnection,
    kind: Kind,
    key: &str,
    enabled: bool,
) -> Result<u64, sqlx::Error> {
    let (table, column) = match kind {
        Kind::Lecturer => ("takeover_write_people", "lecturer_id"),
        Kind::Organisation => ("takeover_write_orgs", "organisation_id"),
    };
    let (sql, args) = if enabled {
        statement(
            Query::insert()
                .into_table(("private", table))
                .columns([column])
                .values_panic([uuid(key)]),
        )
    } else {
        statement(
            Query::delete()
                .from_table(("private", table))
                .and_where(Expr::col(column).eq(uuid(key))),
        )
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
