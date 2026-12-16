//! Bound reminder delivery, only for the recipients admitted by consent checks.
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
fn instant(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn save(
    db: &mut PgConnection,
    settings: super::Settings,
    version: i32,
    next: i32,
    at: String,
) -> sqlx::Result<PgQueryResult> {
    let time = |v: Option<String>| Expr::val(v).cast_as("text").cast_as("time");
    let (sql, args) = statement(
        Query::update()
            .table(("private", "channel_write_delivery"))
            .value("email_enabled", settings.email_enabled)
            .value("quiet_start", time(settings.quiet_start))
            .value("quiet_end", time(settings.quiet_end))
            .value("time_zone", settings.time_zone)
            .value("version", next)
            .value("updated_at", instant(at))
            .and_where(Expr::col("version").eq(version)),
    );
    sqlx::query_with(sql, args).execute(db).await
}
pub(super) async fn reminders(
    db: &mut PgConnection,
    kinds: Vec<String>,
    resources: Vec<String>,
    at: String,
) -> sqlx::Result<Vec<String>> {
    let unpack = |values: Vec<String>| {
        Expr::from(Func::cust("unnest").arg(Expr::val(values).cast_as("text[]")))
    };
    let q = Query::select()
        .expr(Func::cust("auth.uid"))
        .expr(unpack(kinds))
        .expr(unpack(resources).cast_as("uuid"))
        .expr(instant(at))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "channel_write_reminders"))
            .columns(["user_id", "kind", "resource_id", "created_at"])
            .select_from(q)
            .expect("four reminder fields")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn delivery(db: &mut PgConnection) -> sqlx::Result<bool> {
    let q = Query::select()
        .expr(Expr::Constant(1.into()))
        .from(("private", "notice_delivery_options"))
        .take();
    let (sql, args) = statement(Query::select().expr(Expr::exists(q)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn email(db: &mut PgConnection, ids: &[String]) -> sqlx::Result<()> {
    let q = Query::select()
        .columns(["id", "created_at"])
        .from(("private", "channel_write_reminders"))
        .and_where(uuid_set("id", ids))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "channel_write_email"))
            .columns(["notification_id", "occurrence_at"])
            .select_from(q)
            .expect("email occurrence")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn push(db: &mut PgConnection, ids: &[String], at: String) -> sqlx::Result<()> {
    let notices = Query::select()
        .columns(["id", "created_at"])
        .from(("private", "channel_write_reminders"))
        .and_where(uuid_set("id", ids))
        .take();
    let q = Query::select()
        .columns([
            ("n", "id"),
            ("n", "created_at"),
            ("d", "id"),
            ("d", "consent_generation"),
        ])
        .from_subquery(notices, "n")
        .from_as(("private", "notice_devices"), "d")
        .and_where(Expr::col(("d", "expires_at")).gt(instant(at)))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "channel_write_push"))
            .columns([
                "notification_id",
                "occurrence_at",
                "subscription_id",
                "subscription_generation",
            ])
            .select_from(q)
            .expect("four push fields")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
