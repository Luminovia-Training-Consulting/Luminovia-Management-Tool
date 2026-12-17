use super::super::{DENIED, Result};
use crate::invoice_repository::academy_activity_dao as commands;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::PgConnection;

pub(super) async fn current(
    db: &mut PgConnection,
) -> Result<(String, String, Option<String>, Option<i32>)> {
    let (s, a) = statement(
        Query::select()
            .columns(["display_name", "locale", "theme", "version"])
            .from(("private", "academy_personal_current")),
    );
    sqlx::query_as_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn roles(db: &mut PgConnection) -> Result<()> {
    let (s, a) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_personal_write_roles"))
            .order_by("role", sea_query::Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn ensure_ui(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_personal_write_ui"))
            .columns(["user_id"])
            .values_panic([Expr::from(Func::cust("auth.uid"))])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn ui(db: &mut PgConnection) -> Result<(String, i32)> {
    let (s, a) = statement(
        Query::select()
            .columns(["theme", "version"])
            .from(("private", "academy_personal_write_ui"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(s, a).fetch_one(db).await?)
}
pub(super) async fn update_ui(
    db: &mut PgConnection,
    theme: &str,
    version: i32,
    at: &str,
) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "academy_personal_write_ui"))
            .values([
                ("theme", Expr::val(theme)),
                ("version", Expr::val(version)),
                (
                    "updated_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                ),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}

pub(super) async fn save_name(db: &mut PgConnection, value: &str) -> Result<Option<String>> {
    let (sql, args) = statement(&commands::profile(value, true));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn save_language(db: &mut PgConnection, language: &str) -> Result<()> {
    commands::execute(db, commands::profile(language, false)).await?;
    Ok(())
}
