//! Reads on the caller's scoped connection. Large projections shared with
//! pricing retain their native row layout. Simple lists decode at this boundary.
use super::{
    LIMIT, PgConnection, PgRow, Result, Row, Subject, Timestamp, amendments, bounded, utc,
};
use crate::invoice_repository::period::bounded_rows;

use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
pub(super) struct BoardItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub version: i32,
    pub capacity: i32,
}

pub(super) async fn board(db: &mut PgConnection) -> Result<Vec<BoardItem>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["title", "status", "lifecycle_version"])
            .expr(Expr::col("capacity").cast_as("int"))
            .from(("private", "discovery_jobs"))
            .and_where(Expr::col("manager"))
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Asc)
            .limit(500),
    );
    let rows = sqlx::query_as_with::<_, (String, String, String, i32, i32), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, title, status, version, capacity)| BoardItem {
            id,
            title,
            status,
            version,
            capacity,
        })
        .collect())
}

pub(super) async fn bookings(
    db: &mut PgConnection,
    ids: &[&str],
    mut visit: impl FnMut(&str, &str),
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    bounded_rows(db,sqlx::query("select job_id::text,status from private.dispatch_bookings where job_id=any($1::text[]::uuid[]) limit $2").bind(ids),|row|{
        visit(row.try_get(0)?,row.try_get(1)?);
        Ok(())
    }).await
}

pub(super) async fn identity(db: &mut PgConnection) -> Result<Option<PgRow>> {
    Ok(sqlx::query("select id::text,teacher,manager,admin,senior,mode,percent::text,daily_rate::text,currency,compensation_version,policy_version::text from private.discovery_identity").fetch_optional(db).await?)
}

pub(super) async fn jobs(
    db: &mut PgConnection,
    key: Option<&str>,
    active: bool,
    exclude_own: bool,
) -> Result<Vec<PgRow>> {
    const JOBS:&str="select j.id::text,j.title,j.description,j.delivery_type,j.time_zone,j.status,j.currency,j.capacity::int,j.capacity_basis,
 j.rate_unit,j.created_at::text,j.terms_version,j.company_internal,j.visible,j.released,j.assigned,
 j.lifecycle_version,c.customer_name,c.location,c.course_run_id::text,c.created_by::text,t.terms,t.requires_contract,t.claim_deadline::text,t.urgent_reopened_at::text,
 t.amount::text,t.total_amount::text,t.pricing_mode,t.gross_amount::text,t.gross_total_amount::text,t.regular_percent::text,
 t.senior_percent::text,t.platform_percent_override::text,t.platform_share_fixed_total::text,t.platform_share_per_teaching_day::text,t.training_components::text
 from private.discovery_jobs j left join private.discovery_customers c using(id) left join private.discovery_terms t using(id)
 where (($1::text is null and j.visible) or j.id=$1::text::uuid) and (not $2 or j.status='published') and (not $3 or not (j.assigned and j.teacher)) limit $4";
    bounded(
        sqlx::query(JOBS)
            .bind(key)
            .bind(active)
            .bind(exclude_own)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}

pub(super) async fn slots(
    db: &mut PgConnection,
    keys: &[String],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let q=sqlx::query("select id::text,job_id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode,course_session_id::text from private.discovery_times s where job_id=any($1::text[]::uuid[]) limit $2").bind(keys);
    bounded_rows(db, q, &mut visit).await
}

pub(super) async fn subjects(
    db: &mut PgConnection,
    keys: &[String],
    mut visit: impl FnMut(&str, Subject) -> Result<()>,
) -> Result<()> {
    let q=sqlx::query("select job_id::text,topic_id::text,label_de,label_en,aliases::text[] from private.discovery_subjects where job_id=any($1::text[]::uuid[]) order by topic_id limit $2").bind(keys);
    bounded_rows(db, q, |row| {
        visit(
            row.try_get(0)?,
            Subject {
                id: row.try_get(1)?,
                de: row.try_get(2)?,
                en: row.try_get(3)?,
                aliases: row
                    .try_get::<Option<Vec<String>>, _>(4)?
                    .unwrap_or_default(),
            },
        )
    })
    .await
}

pub(super) async fn capacity(
    db: &mut PgConnection,
    keys: &[String],
    mut visit: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let q=sqlx::query("select job_id::text from private.dispatch_capacity where job_id=any($1::text[]::uuid[]) limit $2").bind(keys);
    bounded_rows(db, q, |row| visit(row.try_get(0)?)).await
}

pub(super) async fn release(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    Ok(sqlx::query("select id::text,default_mode,default_hours,mode,lead_hours from private.reader_release_inputs_v2 where job_id=$1::text::uuid").bind(key).fetch_optional(db).await?)
}

pub(super) async fn busy(
    db: &mut PgConnection,
    mut visit: impl FnMut(&str, &str) -> Result<()>,
) -> Result<()> {
    let q = sqlx::query(
        "select starts_at::text,ends_at::text from private.discovery_busy b order by b.starts_at limit $1",
    );
    bounded_rows(db, q, |r| visit(r.try_get(0)?, r.try_get(1)?)).await
}

pub(super) async fn matches(db: &mut PgConnection, ids: &[&String]) -> Result<Vec<PgRow>> {
    bounded(sqlx::query("select id::text,teaching_language,languages,required,qualifications,evidence,exempt from private.discovery_match where id=any($1::text[]::uuid[]) limit $2").bind(ids).bind(LIMIT).fetch_all(db).await?)
}

/// Index rows include confirmed assignments without a future session.
pub(super) async fn upcoming(
    db: &mut PgConnection,
    now: Timestamp,
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let mut rows = sqlx::query(
        "select s.id::text,s.starts_at::text,s.ends_at::text,a.id::text,a.job_id::text
        from private.discovery_owned_index a left join private.discovery_owned_slots s
          on s.claim_id=a.id and s.ends_at>$1::text::timestamptz
        order by s.starts_at,s.id limit $2",
    )
    .bind(utc(now))
    .bind(2 * LIMIT - 1)
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}

pub(super) async fn drafts(db: &mut PgConnection) -> Result<usize> {
    let mut n = 0;
    bounded_rows(
        db,
        sqlx::query(
            "select 1 from private.discovery_jobs where manager and status='draft' limit $1",
        ),
        |_| {
            n += 1;
            Ok(())
        },
    )
    .await?;
    Ok(n)
}

pub(super) async fn titles(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<(String, String)>> {
    if keys.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_as("select id::text,title from private.discovery_titles where id=any($1::text[]::uuid[]) order by id").bind(keys).fetch_all(db).await?)
}

pub(super) struct Attachment {
    pub name: String,
    pub digest: String,
    pub assigned: bool,
    pub manager: bool,
    pub teacher: bool,
    pub courses: bool,
    pub client: bool,
}
pub(super) async fn attachment(
    db: &mut PgConnection,
    job: &str,
    source: &str,
) -> Result<Option<Attachment>> {
    let record = sqlx::query_as::<_, (String, String, bool, bool, bool, bool, bool)>(
        "select file_name,sha256,assigned,manager,teacher,courses,client
        from private.discovery_job_files where job_id=$1::text::uuid and source_id=$2::text::uuid",
    )
    .bind(job)
    .bind(source)
    .fetch_optional(db)
    .await?;
    Ok(record.map(
        |(name, digest, assigned, manager, teacher, courses, client)| Attachment {
            name,
            digest,
            assigned,
            manager,
            teacher,
            courses,
            client,
        },
    ))
}

pub(super) type Source = (Option<String>, Option<String>, Option<String>);
pub(super) async fn source(db: &mut PgConnection, job: &str) -> Result<Option<Source>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("template_id"))
            .expr(text("building_block_id"))
            .expr(text("building_block_source_id"))
            .from(("private", "discovery_sources"))
            .and_where(Expr::col("id").eq(uuid(job))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn favourites(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr(text("resource_id"))
            .from(("private", "discovery_favourites"))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn credentials(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("topic_id"))
            .from(("private", "notice_credentials"))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn organisations(
    db: &mut PgConnection,
    keys: &[&String],
) -> Result<Vec<(String, String)>> {
    bounded(sqlx::query_as("select id::text,organisation_id::text from private.dispatch_scope where released and visible and organisation_id is not null and id=any($1::text[]::uuid[]) limit $2").bind(keys).bind(LIMIT).fetch_all(db).await?)
}

pub(super) async fn confirmation(
    db: &mut PgConnection,
    key: &str,
    version: Option<i32>,
) -> Result<Option<PgRow>> {
    Ok(sqlx::query(amendments::CONFIRMATION)
        .bind(key)
        .bind(version)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn confirmation_times(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, Option<String>)>> {
    bounded(sqlx::query_as("select starts_at::text,ends_at::text,released_at::text from private.discovery_confirmation_times s where claim_id=$1::text::uuid order by s.starts_at,s.id limit $2").bind(key).bind(LIMIT).fetch_all(db).await?)
}
