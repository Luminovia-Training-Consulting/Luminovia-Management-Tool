//! Bound persistence operations for academy course publication and schedules.
use super::{PgConnection, Result, Value};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};

async fn share(
    db: &mut PgConnection,
    view: &'static str,
    column: &'static str,
) -> Result<Option<()>> {
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", view))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|_| ()))
}

pub(super) async fn lock_installation(db: &mut PgConnection) -> Result<Option<()>> {
    share(db, "academy_course_lock_installation", "installation_id").await
}
pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<Option<()>> {
    share(db, "academy_course_lock_actor", "id").await
}
pub(super) async fn lock_roles(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_course_lock_roles"))
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}
pub(super) async fn lock_run(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("published")
            .from(("private", "academy_course_lock_run"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn lock_company(db: &mut PgConnection) -> Result<Option<()>> {
    share(db, "academy_course_lock_company", "id").await
}
pub(super) struct Draft {
    pub(super) capacity: Option<i32>,
    pub(super) revision: i32,
    pub(super) digest: Option<Vec<u8>>,
}
pub(super) async fn draft(db: &mut PgConnection) -> Result<Option<Draft>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "learner_capacity",
                "schedule_revision",
                "last_schedule_digest",
            ])
            .from(("private", "academy_course_lock_draft"))
            .lock_exclusive(),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(|(capacity, revision, digest)| Draft {
        capacity,
        revision,
        digest,
    }))
}
pub(super) async fn capacity_rows(db: &mut PgConnection, desired: i64) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("occupied")
            .from(("private", "academy_capacity_rows"))
            .limit(1)
            .offset(desired as u64),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn set_capacity(db: &mut PgConnection, value: i32) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_capacity_draft"))
            .value("learner_capacity", value),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn target_facts(db: &mut PgConnection) -> Result<Option<(bool, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["has_jobs", "has_enrolments", "has_attendance"])
            .from(("private", "academy_target_draft")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn existing_slots(
    db: &mut PgConnection,
    ids: &[&str],
) -> std::result::Result<Vec<String>, sqlx::Error> {
    let q = Query::select()
        .expr(text("id"))
        .from(("private", "academy_schedule_slots"))
        .and_where(uuid_set("id", ids))
        .to_owned();
    let (sql, args) = statement(&q);
    sqlx::query_scalar_with::<_, String, _>(sql, args)
        .fetch_all(db)
        .await
}
pub(super) async fn update_revision(
    db: &mut PgConnection,
    revision: i32,
    digest: Vec<u8>,
    current: i32,
) -> std::result::Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_schedule_draft"))
            .value("schedule_revision", revision)
            .value("last_schedule_digest", digest)
            .and_where(Expr::col("schedule_revision").eq(current)),
    );
    sqlx::query_with(sql, args)
        .execute(db)
        .await
        .map(|row| row.rows_affected())
}
pub(super) async fn delete_slots(
    db: &mut PgConnection,
    retained: &[String],
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::DELETED_ACADEMY_SCHEDULE_SLOTS)
        .bind(retained)
        .execute(db)
        .await
        .map(|_| ())
}
pub(super) async fn update_slots(
    db: &mut PgConnection,
    retained: Vec<String>,
    starts: Vec<String>,
    ends: Vec<String>,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_SCHEDULE_SLOTS,
    )
    .bind(retained)
    .bind(starts)
    .bind(ends)
    .execute(db)
    .await
    .map(|_| ())
}
pub(super) async fn insert_slots(
    db: &mut PgConnection,
    course: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_SCHEDULE_SLOTS)
        .bind(course)
        .bind(starts)
        .bind(ends)
        .execute(db)
        .await
        .map(|_| ())
}
pub(super) async fn update_schedule(
    db: &mut PgConnection,
    zone: String,
    kind: String,
    venue: String,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_SCHEDULE_RUN)
        .bind(zone)
        .bind(kind)
        .bind(venue)
        .execute(db)
        .await
        .map(|_| ())
}

pub(super) async fn publish(db: &mut PgConnection) -> Result<bool> {
    let statement = crate::invoice_repository::taxonomy::arm(
        db,
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_PUBLISH_RUN,
    )
    .await?;
    Ok(sqlx::query(statement).execute(db).await?.rows_affected() == 1)
}

pub(super) async fn audit(
    db: &mut PgConnection,
    actor: &str,
    course: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_COURSE_LOCK_AUDIT)
        .bind(actor)
        .bind(action)
        .bind(course)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
