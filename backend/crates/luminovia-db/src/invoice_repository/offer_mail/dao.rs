//! Scoped publication reads and atomic, idempotent writes on the publisher's transaction.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn scope(db: &mut PgConnection) -> sqlx::Result<Option<String>> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("current_setting")
                .arg("luminovia.published_job")
                .arg(true),
        ),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) fn schedule(
    db: &mut PgConnection,
) -> std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<PgRow>> + Send + '_>> {
    let slots = Query::select()
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .expr_as(Expr::col(("p", "starts_at")), "plan_start")
        .expr_as(Expr::col(("p", "ends_at")), "plan_end")
        .from_as(("private", "offer_mail_slots"), "s")
        .join_as(
            JoinType::FullOuterJoin,
            ("private", "offer_mail_plan"),
            "p",
            Expr::col(("p", "id")).equals(("s", "course_session_id")),
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("urgent_reopened_at").is_not_null(), "urgent")
            .expr_as(text("claim_deadline"), "deadline")
            .exprs(["starts_at", "ends_at", "plan_start", "plan_end"].map(text))
            .from(("private", "offer_mail_job"))
            .join_subquery(
                JoinType::LeftJoin,
                slots,
                "schedule",
                Expr::Constant(true.into()),
            ),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn reserve(db: &mut PgConnection, job: &str) -> sqlx::Result<bool> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "offer_mail_publication"))
            .columns(["job_id", "portal_notice"])
            .values_panic([uuid(job), Expr::val(true)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn insert_notices(db: &mut PgConnection, job: &str) -> sqlx::Result<Vec<String>> {
    let columns = ["user_id", "kind", "resource_id"];
    let selected = Query::select()
        .columns(columns)
        .from(("private", "np_selected"))
        .and_where(Expr::col("kind").eq(Expr::Constant("course_offer_published".into())))
        .and_where(Expr::col("resource_id").eq(uuid(job)))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "offer_mail_notices"))
            .columns(columns)
            .select_from_checked(selected)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

fn fresh(join: JoinType) -> sea_query::SelectStatement {
    Query::select()
        .from_as(("private", "offer_mail_fresh"), "n")
        .join_as(
            join,
            ("private", "offer_mail_delivery"),
            "d",
            Expr::col(("d", "user_id")).equals(("n", "user_id")),
        )
        .take()
}
pub(super) async fn preferences(
    db: &mut PgConnection,
) -> sqlx::Result<Vec<(String, Option<bool>, Option<i32>)>> {
    let (sql, args) = statement(
        fresh(JoinType::LeftJoin)
            .expr(Expr::col(("n", "id")).cast_as("text"))
            .columns([("d", "email_enabled"), ("d", "version")]),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn enqueue(db: &mut PgConnection, ids: &[String]) -> sqlx::Result<()> {
    let ready = fresh(JoinType::InnerJoin)
        .columns([("n", "id"), ("n", "created_at")])
        .and_where(uuid_set("id", ids))
        .and_where(Expr::col(("d", "email_enabled")).or(Expr::col(("d", "version")).eq(1)))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "offer_mail_outbox"))
            .columns(["notification_id", "occurrence_at"])
            .select_from_checked(ready),
    );
    let result = sqlx::query_with(sql, args).execute(&mut *db).await?;
    if result.rows_affected() > 0 {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_mail_queue", "offer_mail").await?;
    }
    Ok(())
}
