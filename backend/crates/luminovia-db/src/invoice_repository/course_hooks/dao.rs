use super::Milestone;
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn source(db: &mut PgConnection, kind: Milestone) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("course_id"))
            .columns([
                "internal",
                "standard_only",
                "installed_release",
                "enabled",
                "activation",
                "webhook_access_epoch",
                "version",
                "audience",
                "clean",
                "required",
            ])
            .from(("private", kind.source_view())),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn enqueue(
    db: &mut PgConnection,
    kind: Milestone,
    course: &str,
    epoch: Option<i32>,
    release: Option<&str>,
    premium: bool,
) -> Result<(), Error> {
    let event_id =
        Expr::from(Func::cust("pg_catalog.current_setting").arg("luminovia.milestone_event"))
            .cast_as("uuid");
    let mut recipients = Query::select();
    recipients
        .expr(event_id)
        .column("id")
        .expr(uuid(course))
        .expr(Expr::val(kind.event()))
        .expr(Expr::val(epoch))
        .expr(Expr::val(release.map(str::to_owned)))
        .from(("private", kind.recipients_view()));
    if premium {
        recipients.and_where(Expr::col("premium_events"));
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", kind.queue_view()))
            .columns([
                "event_id",
                "subscription_id",
                "course_id",
                "event_type",
                "premium_version",
                "academy_release_commit",
            ])
            .select_from_checked(recipients)
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    let result = sqlx::query_with(sql, args).execute(&mut *db).await?;
    if result.rows_affected() > 0 {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_webhook_queue", "course").await?;
    }
    Ok(())
}
