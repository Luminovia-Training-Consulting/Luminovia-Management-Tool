//! Permission-scoped reads for archive, scheduling and candidate views.
use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::{
    amendments,
    builder::{statement, text},
    period,
};
use jiff::Timestamp;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::postgres::PgRow;
use std::collections::HashMap;

pub(super) struct ArchiveRow {
    pub(super) id: String,
    pub(super) published: bool,
    pub(super) archived_at: Option<String>,
    pub(super) organisation_id: String,
    pub(super) title: String,
    pub(super) organisation_name: String,
    pub(super) time_zone: String,
}

pub(super) async fn archive(
    db: &mut PgConnection,
    archived: bool,
    offset: i32,
) -> Result<Vec<ArchiveRow>> {
    local_context!(&mut *db,"TimeZone"=>@fixed: "UTC").await?;
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("published")
            .expr_as(text("archived_at"), "archived_at")
            .expr_as(text("organisation_id"), "organisation_id")
            .columns(["title", "organisation_name", "time_zone"])
            .from(("private", "academy_archive_courses"))
            .and_where(Expr::col("archived_at").is_not_null().eq(archived))
            .order_by(("academy_archive_courses", "id"), Order::Asc)
            .limit(51)
            .offset(offset as u64),
    );
    let rows = sqlx::query_as_with::<
        _,
        (String, bool, Option<String>, String, String, String, String),
        _,
    >(sql, args)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, published, archived_at, organisation_id, title, organisation_name, time_zone)| {
                ArchiveRow {
                    id,
                    published,
                    archived_at,
                    organisation_id,
                    title,
                    organisation_name,
                    time_zone,
                }
            },
        )
        .collect())
}

pub(super) async fn archive_starts(
    db: &mut PgConnection,
    ids: Vec<&str>,
) -> Result<HashMap<String, Timestamp>> {
    period::earliest(db, amendments::ARCHIVE_STARTS, ids).await
}

pub(super) async fn sessions(db: &mut PgConnection) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "academy_draft_slots"))
            .order_by(("academy_draft_slots", "starts_at"), Order::Asc)
            .order_by(("academy_draft_slots", "id"), Order::Asc),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn draft(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "published",
                "time_zone",
                "delivery_type",
                "venue",
                "schedule_revision",
                "has_jobs",
                "has_enrolments",
                "has_attendance",
            ])
            .from(("private", "academy_target_draft")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn published_capacity(
    db: &mut PgConnection,
) -> Result<Option<(bool, Option<i32>)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["published", "learner_capacity"])
            .from(("private", "academy_target_draft")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

fn contains(column: &'static str, keyword: String) -> Expr {
    Expr::from(
        Func::cust("strpos")
            .arg(Func::lower(Expr::col(column)))
            .arg(keyword),
    )
    .gt(0_i32)
}

pub(super) async fn organisations(
    db: &mut PgConnection,
    search: Option<(String, String)>,
) -> Result<Vec<(String, String)>> {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .column("name")
        .from(("private", "academy_organisations"))
        .order_by("name", Order::Asc)
        .order_by(("academy_organisations", "id"), Order::Asc);
    if let Some((id, keyword)) = search {
        query
            .and_where(text("id").eq(id).or(contains("name", keyword)))
            .limit(50);
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn templates(
    db: &mut PgConnection,
    id: String,
    keyword: String,
) -> Result<Vec<(String, String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .expr_as(text("owner_organisation_id"), "owner_organisation_id")
            .from(("private", "academy_draft_templates"))
            .and_where(text("id").eq(id).or(contains("title", keyword)))
            .order_by("title", Order::Asc)
            .order_by(("academy_draft_templates", "id"), Order::Asc)
            .limit(50),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn require_course(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_target_course")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn candidates(
    db: &mut PgConnection,
    keyword: String,
) -> Result<Vec<(String, String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("name")
            .expr_as(text("assignment_id"), "assignment_id")
            .from(("private", "academy_candidates"))
            .and_where(contains("name", keyword))
            .order_by("name", Order::Asc)
            .order_by(("academy_candidates", "id"), Order::Asc)
            .limit(50),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
