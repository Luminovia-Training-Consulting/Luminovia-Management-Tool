//! Course-scoped reads and welcome inserts. Keep sorting on native timestamp
//! and UUID columns, even when the response projects their text forms.
use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query, extension::postgres::PgFunc};

pub(super) async fn context(db: &mut PgConnection) -> Result<PgRow> {
    let (s, a) = statement(
        Query::select()
            .expr_as(
                crate::invoice_repository::builder::auth_uid().cast_as("text"),
                "actor",
            )
            .columns([
                "edition",
                "writable",
                "staff",
                "manager",
                "client",
                "learner",
                "confirmed",
                "premium",
            ])
            .expr_as(text("own_status"), "own_status")
            .from(("private", "enrol_course")),
    );
    sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) const PAGE: usize = 128;
pub(super) async fn events(db: &mut PgConnection, offset: u64) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("created_at"), "created_at")
            .column("action")
            .expr_as(text("created"), "created")
            .expr_as(text("milestone"), "milestone")
            .from_as(("private", "enrol_events"), "e")
            .order_by(("e", "created_at"), Order::Desc)
            .order_by(("e", "id"), Order::Desc)
            .limit(PAGE as u64)
            .offset(offset),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) enum Destination {
    Teachers,
    Jobs,
}
pub(super) async fn destinations(
    db: &mut PgConnection,
    kind: Destination,
) -> Result<Vec<(String, String)>> {
    let (table, name) = match kind {
        Destination::Teachers => ("enrol_instructors", "display_name"),
        Destination::Jobs => ("enrol_jobs", "title"),
    };
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .column(name)
            .from_as(("private", table), "t")
            .order_by(name, Order::Asc)
            .order_by(("t", "id"), Order::Asc),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn rooms(db: &mut PgConnection) -> Result<Vec<(String, Option<String>)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from_as(("private", "enrol_rooms"), "r")
            .order_by("title", Order::Asc)
            .order_by(("r", "id"), Order::Asc),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn lock_rooms(db: &mut PgConnection) -> Result<Vec<(String, Option<String>)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("owner_id"))
            .from_as(("private", "enrol_write_rooms"), "r")
            .order_by(("r", "id"), Order::Asc)
            .lock(LockType::Update),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn claimed(db: &mut PgConnection) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "enrol_claims"))
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
// A single scope and non-null integer revisions allow a single ordered read.
pub(super) async fn latest(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(Expr::col("version").cast_as("int"), "version")
            .columns([
                "description",
                "objectives",
                "joining_instructions",
                "heading",
                "welcome_message",
                "schedule_information",
                "contact_instructions",
                "protect_instructions",
            ])
            .expr_as(
                Expr::col("attachment_ids").cast_as("text[]"),
                "attachment_ids",
            )
            .expr_as(text("published_at"), "published_at")
            .from(("private", "enrol_welcome"))
            .order_by("version", Order::Desc)
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn publish(
    db: &mut PgConnection,
    run: &str,
    next: i32,
    fields: [&str; 7],
    protected: bool,
    files: Vec<String>,
) -> Result<()> {
    let [
        description,
        objectives,
        joining,
        heading,
        message,
        schedule,
        contact,
    ] = fields.map(Expr::val);
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "enrol_publish_welcome"))
            .columns([
                "course_run_id",
                "version",
                "description",
                "objectives",
                "joining_instructions",
                "heading",
                "welcome_message",
                "schedule_information",
                "contact_instructions",
                "protect_instructions",
                "attachment_ids",
                "published_by",
            ])
            .values_panic([
                uuid(run),
                next.into(),
                description,
                objectives,
                joining,
                heading,
                message,
                schedule,
                contact,
                protected.into(),
                Expr::val(files).cast_as("text[]").cast_as("uuid[]"),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn files(db: &mut PgConnection, keys: &[String]) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(Expr::col(("f", "id")).cast_as("text"), "id")
            .expr_as(text("audience"), "audience")
            .columns(["staff", "learner"])
            .expr_as(Expr::col(("x", "id")).is_not_null(), "fenced")
            .from_as(("private", "enrol_welcome_files"), "f")
            .join_as(
                JoinType::LeftJoin,
                ("private", "enrol_resource_fences"),
                "x",
                Expr::col(("x", "id")).equals(("f", "id")),
            )
            .and_where(Expr::col(("f", "id")).eq(PgFunc::any(
                Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]"),
            ))),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
