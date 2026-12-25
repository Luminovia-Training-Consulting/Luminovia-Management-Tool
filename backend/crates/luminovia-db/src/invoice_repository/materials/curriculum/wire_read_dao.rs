use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, Row};

fn json(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as("jsonb")
}

fn timestamp(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("timestamptz")
}

fn optional_uuid(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}

fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}

pub(super) async fn published(db: &mut PgConnection) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("version").cast_as("int"))
            .from(("private", "materials_revisions")),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut result = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        result = std::cmp::max(result, Some(row?.try_get(0)?));
    }
    Ok(result)
}

pub(super) async fn revision_exists(
    db: &mut PgConnection,
    version: i32,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "materials_revisions"))
            .and_where(Expr::col("version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn revision_content(
    db: &mut PgConnection,
    version: i32,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("content"))
            .from(("private", "materials_revisions"))
            .and_where(Expr::col("version").eq(version)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn insert_version(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    content: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "materials_edit_versions"))
            .columns(["course_run_id", "version", "content", "published_by"])
            .values_panic([uuid(run), version.into(), json(content), actor()]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn publish_review(
    db: &mut PgConnection,
    published: i32,
    draft: i32,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "materials_edit_reviews"))
            .value("state", Expr::Constant("published".into()))
            .and_where(Expr::col("published_version").eq(published))
            .and_where(Expr::col("draft_version").eq(draft))
            .and_where(Expr::col("state").eq(Expr::Constant("approved".into()))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn insert_review(
    db: &mut PgConnection,
    run: &str,
    published: i32,
    draft: i32,
    state: &str,
    planned: Option<&str>,
    scheduler: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "materials_edit_reviews"))
            .columns([
                "run_id",
                "published_version",
                "draft_version",
                "state",
                "publish_at",
                "scheduler_id",
            ])
            .values_panic([
                uuid(run),
                published.into(),
                draft.into(),
                state.into(),
                timestamp(planned),
                optional_uuid(scheduler),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_review(
    db: &mut PgConnection,
    published: i32,
    draft: i32,
    state: &str,
    planned: Option<&str>,
    scheduler: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "materials_edit_reviews"))
            .value("state", state)
            .value("publish_at", timestamp(planned))
            .value("scheduler_id", optional_uuid(scheduler))
            .and_where(Expr::col("published_version").eq(published))
            .and_where(Expr::col("draft_version").eq(draft))
            .returning_col("state"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
