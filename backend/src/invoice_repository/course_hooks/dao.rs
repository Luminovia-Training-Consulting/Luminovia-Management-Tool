use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn enqueue(
    db: &mut PgConnection,
    course: &str,
    event: &'static str,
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
        .expr(Expr::val(event))
        .expr(Expr::val(epoch))
        .expr(Expr::val(release.map(str::to_owned)))
        .from(("private", "course_hook_recipients"));
    if premium {
        recipients.and_where(Expr::col("premium_events"));
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "course_hook_queue"))
            .columns([
                "event_id",
                "subscription_id",
                "course_id",
                "event_type",
                "premium_version",
                "academy_release_commit",
            ])
            .select_from(recipients)
            .expect("fixed course milestone fields")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
