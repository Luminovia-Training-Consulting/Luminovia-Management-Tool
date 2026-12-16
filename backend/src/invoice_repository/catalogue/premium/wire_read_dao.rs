//! Bound catalogue premium settings locks and request history writes.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, Func, LockType, Query};
use sqlx::PgConnection;

/// Lock the same settings row for both the initial probe and the post-insert read.
pub(super) async fn settings(
    db: &mut PgConnection,
) -> Result<Option<(bool, bool, i32, Option<i32>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["enabled", "activation", "version", "webhook_access_epoch"])
            .from(("private", "catalogue_lms_settings"))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

/// Record the previous state and request outcome before the business audit.
pub(super) async fn event(
    db: &mut PgConnection,
    key: &str,
    req: &str,
    old: bool,
    enabled: bool,
    prior: i32,
    version: i32,
    status: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "catalogue_org_events"))
            .columns([
                "actor_id",
                "organisation_id",
                "request_id",
                "previous_enabled",
                "requested_enabled",
                "previous_version",
                "expected_version",
                "result",
            ])
            .values_panic([
                Expr::from(Func::cust("auth.uid")).into(),
                uuid(key).into(),
                uuid(req).into(),
                Expr::val(old).into(),
                Expr::val(enabled).into(),
                Expr::val(prior).into(),
                Expr::val(version).into(),
                Expr::val(status).into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
