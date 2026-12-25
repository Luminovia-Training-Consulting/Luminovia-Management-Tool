//! Settings writes use the caller's transaction and authenticated user.
//! The initial insert is idempotent and updates retain their version predicates.
use crate::invoice_repository::builder::{auth_uid, statement};
use sea_query::{Expr, ExprTrait, OnConflict, Query, UpdateStatement};
use sqlx::PgConnection;

/// Closed set of settings relations that support first-save initialization.
pub(super) enum Settings {
    Ui,
    Widgets,
    Contacts,
}

/// Create the current user's default row without replacing an existing row.
pub(super) async fn ensure(db: &mut PgConnection, settings: Settings) -> Result<(), sqlx::Error> {
    let table = match settings {
        Settings::Ui => "settings_ui",
        Settings::Widgets => "settings_widgets",
        Settings::Contacts => "settings_contacts",
    };
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns(["user_id"])
            .values_panic([crate::invoice_repository::builder::auth_uid()])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Share the timestamp cast and user restriction across the three updates.
fn finish(query: &mut UpdateStatement, updated_at: String) {
    query
        .value(
            "updated_at",
            Expr::val(updated_at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("user_id").eq(auth_uid()))
        .returning_col("version");
}

/// Update the UI settings and require a returned row as before.
pub(super) async fn ui(
    db: &mut PgConnection,
    theme: &str,
    collapsed: bool,
    version: i32,
    updated_at: String,
) -> Result<(), sqlx::Error> {
    let mut query = Query::update();
    query
        .table(("private", "settings_ui"))
        .value("theme", theme.to_owned())
        .value("sidebar_collapsed", collapsed)
        .value("version", version);
    finish(&mut query, updated_at);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}

/// Return whether the expected widget version matched.
pub(super) async fn widgets(
    db: &mut PgConnection,
    order: &[&str],
    hidden: &[&str],
    version: i32,
    updated_at: String,
    expected: i32,
) -> Result<bool, sqlx::Error> {
    let mut query = Query::update();
    query
        .table(("private", "settings_widgets"))
        .value(
            "widget_order",
            order.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        )
        .value(
            "hidden_widgets",
            hidden.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        )
        .value("version", version);
    finish(&mut query, updated_at);
    query.and_where(Expr::col("version").eq(expected));
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

/// Return whether the expected contact version matched.
pub(super) async fn contacts(
    db: &mut PgConnection,
    email: bool,
    phone: bool,
    version: i32,
    updated_at: String,
    expected: i32,
) -> Result<bool, sqlx::Error> {
    let mut query = Query::update();
    query
        .table(("private", "settings_contacts"))
        .value("email_visible", email)
        .value("phone_visible", phone)
        .value("version", version);
    finish(&mut query, updated_at);
    query.and_where(Expr::col("version").eq(expected));
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
