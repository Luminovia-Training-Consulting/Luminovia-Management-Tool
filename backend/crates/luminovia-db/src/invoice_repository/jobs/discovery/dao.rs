//! Reads on the caller's scoped connection. Large projections shared with
//! pricing retain their native row layout. Simple lists decode at this boundary.
use super::{
    LIMIT, PgConnection, PgRow, Result, Row, Subject, Timestamp, amendments, bounded, utc,
};
use crate::invoice_repository::period::visit_limited;

use crate::invoice_repository::builder::{literal_pattern, statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};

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

pub(super) struct BoardPageQuery<'a> {
    pub limit: usize,
    pub before_at: Option<&'a str>,
    pub before_id: Option<&'a str>,
    pub status: Option<&'a str>,
    pub search: Option<&'a str>,
    pub lecturer_id: Option<&'a str>,
    pub confirmed_only: bool,
}

pub(super) struct BoardPageItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub version: i32,
    pub capacity: i32,
    pub created_at: String,
    pub course_run_id: Option<String>,
}

fn board_page_query(params: &BoardPageQuery<'_>) -> sea_query::SelectStatement {
    use sea_query::extension::postgres::PgExpr as _;
    let mut q = Query::select();
    q.expr_as(Expr::col(("j", "id")).cast_as("text"), "id")
        .column(("j", "title"))
        .column(("j", "status"))
        .column(("j", "lifecycle_version"))
        .expr_as(Expr::col(("j", "capacity")).cast_as("int"), "capacity")
        .expr_as(Expr::col(("j", "created_at")).cast_as("text"), "created_at")
        .expr_as(
            Expr::col(("c", "course_run_id")).cast_as("text"),
            "course_run_id",
        )
        .from_as(("private", "discovery_jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_customers"),
            "c",
            Expr::col(("j", "id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("j", "manager")));
    if let Some(status) = params.status {
        q.and_where(Expr::col(("j", "status")).eq(status));
    }
    if params.confirmed_only {
        let has_confirmed = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dispatch_bookings"), "cb")
            .and_where(Expr::col(("cb", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("cb", "status")).eq("confirmed"))
            .take();
        q.and_where(Expr::exists(has_confirmed));
    }
    if let (Some(at), Some(bid)) = (params.before_at, params.before_id) {
        let timestamp = Expr::val(at.to_owned())
            .cast_as("text")
            .cast_as("timestamptz");
        q.and_where(
            Expr::col(("j", "created_at"))
                .lt(timestamp.clone())
                .or(Expr::col(("j", "created_at"))
                    .eq(timestamp)
                    .and(Expr::col(("j", "id")).gt(uuid(bid)))),
        );
    }
    if let Some(lecturer_id) = params.lecturer_id {
        let assigned = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dispatch_bookings"), "b")
            .and_where(Expr::col(("b", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("b", "status")).eq("confirmed"))
            .and_where(Expr::col(("b", "lecturer_id")).eq(uuid(lecturer_id)))
            .take();
        q.and_where(Expr::exists(assigned));
    }
    if let Some(term) = params.search {
        let pattern = literal_pattern(term);
        let title_match = Expr::col(("j", "title")).ilike(pattern.clone());
        let lecturer_match = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dispatch_bookings"), "sb")
                .and_where(Expr::col(("sb", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("sb", "status")).eq("confirmed"))
                .and_where(Expr::col(("sb", "display_name")).ilike(pattern))
                .take(),
        );
        q.and_where(title_match.or(lecturer_match));
    }
    q.order_by(("j", "created_at"), Order::Desc)
        .order_by(("j", "id"), Order::Asc)
        .limit((params.limit + 1) as u64)
        .take()
}

pub(super) async fn board_page(
    db: &mut PgConnection,
    params: &BoardPageQuery<'_>,
) -> Result<Vec<BoardPageItem>> {
    let (sql, args) = statement(&board_page_query(params));
    type RowTuple = (String, String, String, i32, i32, String, Option<String>);
    let rows = sqlx::query_as_with::<_, RowTuple, _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, title, status, version, capacity, created_at, course_run_id)| BoardPageItem {
                id,
                title,
                status,
                version,
                capacity,
                created_at,
                course_run_id,
            },
        )
        .collect())
}

pub(super) struct BoardBooking {
    pub job_id: String,
    pub status: String,
    pub lecturer_id: String,
    pub display_name: String,
}

pub(super) async fn board_bookings(
    db: &mut PgConnection,
    ids: &[&str],
    mut visit: impl FnMut(BoardBooking),
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .column("status")
            .expr_as(Expr::col("lecturer_id").cast_as("text"), "lecturer_id")
            .column("display_name")
            .from(("private", "dispatch_bookings"))
            .and_where(uuid_set("job_id", ids))
            .limit(LIMIT as u64),
    );
    visit_limited(db, sqlx::query_with(sql, args), |row| {
        visit(BoardBooking {
            job_id: row.try_get(0)?,
            status: row.try_get(1)?,
            lecturer_id: row.try_get(2)?,
            display_name: row.try_get::<Option<String>, _>(3)?.unwrap_or_default(),
        });
        Ok(())
    })
    .await
}

fn board_lecturers_query() -> sea_query::SelectStatement {
    Query::select()
        .distinct()
        .expr_as(Expr::col(("b", "lecturer_id")).cast_as("text"), "id")
        .expr_as(Expr::col(("b", "display_name")), "display_name")
        .expr_as(
            Expr::from(Func::lower(Expr::col(("b", "display_name")))),
            "sort_key",
        )
        .from_as(("private", "dispatch_bookings"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discovery_jobs"),
            "j",
            Expr::col(("j", "id"))
                .equals(("b", "job_id"))
                .and(Expr::col(("j", "manager"))),
        )
        .and_where(Expr::col(("b", "status")).eq("confirmed"))
        .and_where(Expr::col(("b", "display_name")).is_not_null())
        .and_where(
            Expr::from(Func::cust("pg_catalog.btrim").arg(Expr::col(("b", "display_name")))).ne(""),
        )
        .order_by("sort_key", Order::Asc)
        .order_by("display_name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(500)
        .take()
}

pub(super) async fn board_lecturers(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&board_lecturers_query());
    let rows = sqlx::query_as_with::<_, (String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(id, name, _)| (id, name)).collect())
}

pub(super) async fn bookings(
    db: &mut PgConnection,
    ids: &[&str],
    mut visit: impl FnMut(&str, &str),
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .column("status")
            .from(("private", "dispatch_bookings"))
            .and_where(uuid_set("job_id", ids))
            .limit(LIMIT as u64),
    );
    visit_limited(db, sqlx::query_with(sql, args), |row| {
        visit(row.try_get(0)?, row.try_get(1)?);
        Ok(())
    })
    .await
}

pub(super) async fn identity(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("teacher")
            .column("manager")
            .column("admin")
            .column("senior")
            .column("mode")
            .expr_as(Expr::col("percent").cast_as("text"), "percent")
            .expr_as(Expr::col("daily_rate").cast_as("text"), "daily_rate")
            .column("currency")
            .column("compensation_version")
            .expr_as(
                Expr::col("policy_version").cast_as("text"),
                "policy_version",
            )
            .from(("private", "discovery_identity")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn jobs(
    db: &mut PgConnection,
    key: Option<&str>,
    active: bool,
    exclude_own: bool,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(Expr::col(("j", "id")).cast_as("text"), "id")
        .column(("j", "title"))
        .column(("j", "description"))
        .column(("j", "delivery_type"))
        .column(("j", "time_zone"))
        .column(("j", "status"))
        .column(("j", "currency"))
        .expr_as(Expr::col(("j", "capacity")).cast_as("int"), "capacity")
        .column(("j", "capacity_basis"))
        .column(("j", "rate_unit"))
        .expr_as(Expr::col(("j", "created_at")).cast_as("text"), "created_at")
        .column(("j", "terms_version"))
        .column(("j", "company_internal"))
        .column(("j", "visible"))
        .column(("j", "released"))
        .column(("j", "assigned"))
        .column(("j", "lifecycle_version"))
        .column(("c", "customer_name"))
        .column(("c", "location"))
        .expr_as(
            Expr::col(("c", "course_run_id")).cast_as("text"),
            "course_run_id",
        )
        .expr_as(Expr::col(("c", "created_by")).cast_as("text"), "created_by")
        .column(("t", "terms"))
        .column(("t", "requires_contract"))
        .expr_as(
            Expr::col(("t", "claim_deadline")).cast_as("text"),
            "claim_deadline",
        )
        .expr_as(
            Expr::col(("t", "urgent_reopened_at")).cast_as("text"),
            "urgent_reopened_at",
        )
        .expr_as(Expr::col(("t", "amount")).cast_as("text"), "amount")
        .expr_as(
            Expr::col(("t", "total_amount")).cast_as("text"),
            "total_amount",
        )
        .column(("t", "pricing_mode"))
        .expr_as(
            Expr::col(("t", "gross_amount")).cast_as("text"),
            "gross_amount",
        )
        .expr_as(
            Expr::col(("t", "gross_total_amount")).cast_as("text"),
            "gross_total_amount",
        )
        .expr_as(
            Expr::col(("t", "regular_percent")).cast_as("text"),
            "regular_percent",
        )
        .expr_as(
            Expr::col(("t", "senior_percent")).cast_as("text"),
            "senior_percent",
        )
        .expr_as(
            Expr::col(("t", "platform_percent_override")).cast_as("text"),
            "platform_percent_override",
        )
        .expr_as(
            Expr::col(("t", "platform_share_fixed_total")).cast_as("text"),
            "platform_share_fixed_total",
        )
        .expr_as(
            Expr::col(("t", "platform_share_per_teaching_day")).cast_as("text"),
            "platform_share_per_teaching_day",
        )
        .expr_as(
            Expr::col(("t", "training_components")).cast_as("text"),
            "training_components",
        )
        .from_as(("private", "discovery_jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_customers"),
            "c",
            Expr::col(("j", "id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_terms"),
            "t",
            Expr::col(("j", "id")).equals(("t", "id")),
        )
        .and_where(match key {
            Some(id) => Expr::col(("j", "id")).eq(uuid(id)),
            None => Expr::col(("j", "visible")),
        });
    if active {
        q.and_where(Expr::col(("j", "status")).eq("published"));
    }
    if exclude_own {
        q.and_where(
            Expr::col(("j", "assigned"))
                .and(Expr::col(("j", "teacher")))
                .not(),
        );
    }
    let (sql, args) = statement(q.limit(LIMIT as u64));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn slots(
    db: &mut PgConnection,
    keys: &[String],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .column("mode")
            .column("overrides_enabled")
            .column("override_mode")
            .expr_as(
                Expr::col("course_session_id").cast_as("text"),
                "course_session_id",
            )
            .from(("private", "discovery_times"))
            .and_where(uuid_set("job_id", keys))
            .limit(LIMIT as u64),
    );
    let q = sqlx::query_with(sql, args);
    visit_limited(db, q, &mut visit).await
}

pub(super) async fn subjects(
    db: &mut PgConnection,
    keys: &[String],
    mut visit: impl FnMut(&str, Subject) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .expr_as(Expr::col("topic_id").cast_as("text"), "topic_id")
            .column("label_de")
            .column("label_en")
            .expr_as(Expr::col("aliases").cast_as("text[]"), "aliases")
            .from(("private", "discovery_subjects"))
            .and_where(uuid_set("job_id", keys))
            .order_by("topic_id", Order::Asc)
            .limit(LIMIT as u64),
    );
    let q = sqlx::query_with(sql, args);
    visit_limited(db, q, |row| {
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
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .from(("private", "dispatch_capacity"))
            .and_where(uuid_set("job_id", keys))
            .limit(LIMIT as u64),
    );
    let q = sqlx::query_with(sql, args);
    visit_limited(db, q, |row| visit(row.try_get(0)?)).await
}

pub(super) async fn release(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("default_mode")
            .column("default_hours")
            .column("mode")
            .column("lead_hours")
            .from(("private", "reader_release_inputs_v2"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn busy(
    db: &mut PgConnection,
    mut visit: impl FnMut(&str, &str) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .from(("private", "discovery_busy"))
            .order_by("starts_at", Order::Asc)
            .limit(LIMIT as u64),
    );
    visit_limited(db, sqlx::query_with(sql, args), |r| {
        visit(r.try_get(0)?, r.try_get(1)?)
    })
    .await
}

pub(super) async fn matches(db: &mut PgConnection, ids: &[&String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("teaching_language")
            .column("languages")
            .column("required")
            .column("qualifications")
            .column("evidence")
            .column("exempt")
            .from(("private", "discovery_match"))
            .and_where(uuid_set("id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

/// Index rows include confirmed assignments without a future session.
pub(super) async fn upcoming(
    db: &mut PgConnection,
    now: Timestamp,
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "id")).cast_as("text"))
            .expr(Expr::col(("s", "starts_at")).cast_as("text"))
            .expr(Expr::col(("s", "ends_at")).cast_as("text"))
            .expr(Expr::col(("a", "id")).cast_as("text"))
            .expr(Expr::col(("a", "job_id")).cast_as("text"))
            .from_as(("private", "discovery_owned_index"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "discovery_owned_slots"),
                "s",
                Expr::col(("s", "claim_id")).equals(("a", "id")).and(
                    Expr::col(("s", "ends_at"))
                        .gt(Expr::val(utc(now)).cast_as("text").cast_as("timestamptz")),
                ),
            )
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit((2 * LIMIT - 1) as u64),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}

pub(super) async fn drafts(db: &mut PgConnection) -> Result<usize> {
    let mut n = 0;
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "discovery_jobs"))
            .and_where(Expr::col("manager"))
            .and_where(Expr::col("status").eq("draft"))
            .limit(LIMIT as u64),
    );
    visit_limited(db, sqlx::query_with(sql, args), |_| {
        n += 1;
        Ok(())
    })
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
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("title")
            .from(("private", "discovery_titles"))
            .and_where(uuid_set("id", keys))
            .order_by("id", Order::Asc),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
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
    let (sql, args) = statement(
        Query::select()
            .column("file_name")
            .column("sha256")
            .column("assigned")
            .column("manager")
            .column("teacher")
            .column("courses")
            .column("client")
            .from(("private", "discovery_job_files"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("source_id").eq(uuid(source))),
    );
    let record =
        sqlx::query_as_with::<_, (String, String, bool, bool, bool, bool, bool), _>(sql, args)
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
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(
                Expr::col("organisation_id").cast_as("text"),
                "organisation_id",
            )
            .from(("private", "dispatch_scope"))
            .and_where(Expr::col("released"))
            .and_where(Expr::col("visible"))
            .and_where(Expr::col("organisation_id").is_not_null())
            .and_where(uuid_set("id", keys))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn confirmation(
    db: &mut PgConnection,
    key: &str,
    version: Option<i32>,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&amendments::dao::confirmation(key, version));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn confirmation_times(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .expr_as(Expr::col("released_at").cast_as("text"), "released_at")
            .from(("private", "discovery_confirmation_times"))
            .and_where(Expr::col("claim_id").eq(uuid(key)))
            .order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn has_role(db: &mut PgConnection, role: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq(role))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn company_jobs_query() -> sea_query::SelectStatement {
    let mut q = Query::select();
    q.expr_as(Expr::col(("j", "id")).cast_as("text"), "id")
        .column(("j", "title"))
        .column(("j", "description"))
        .column(("j", "delivery_type"))
        .column(("j", "time_zone"))
        .column(("j", "status"))
        .column(("j", "currency"))
        .expr_as(Expr::col(("j", "capacity")).cast_as("int"), "capacity")
        .column(("j", "capacity_basis"))
        .column(("j", "rate_unit"))
        .expr_as(Expr::col(("j", "created_at")).cast_as("text"), "created_at")
        .column(("j", "terms_version"))
        .column(("j", "company_internal"))
        .column(("c", "customer_name"))
        .column(("c", "location"))
        .expr_as(
            Expr::col(("c", "course_run_id")).cast_as("text"),
            "course_run_id",
        )
        .from_as(("private", "discovery_jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_customers"),
            "c",
            Expr::col(("j", "id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("j", "company")))
        .order_by(("j", "created_at"), Order::Desc)
        .order_by(("j", "id"), Order::Asc)
        .limit(LIMIT as u64);
    q
}

pub(super) async fn company_jobs(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&company_jobs_query());
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
#[test]
fn company_jobs_selects_course_run_id_from_discovery_customers() {
    let sql = statement(&company_jobs_query()).0.0;
    assert!(
        sql.contains(r#"CAST("c"."course_run_id" AS text) AS "course_run_id""#),
        "{sql}"
    );
    assert!(!sql.contains(r#""j"."course_run_id""#), "{sql}");
}

#[cfg(test)]
#[test]
fn board_page_and_lecturers_queries_filter_and_bound_safely() {
    assert_eq!(literal_pattern(r"50%_!\x"), r"%50\%\_!\\x%");
    let (plain_sql, _) = statement(&board_page_query(&BoardPageQuery {
        limit: 50,
        before_at: None,
        before_id: None,
        status: None,
        search: None,
        lecturer_id: None,
        confirmed_only: false,
    }));
    assert!(
        plain_sql
            .0
            .contains(r#"CAST("c"."course_run_id" AS text) AS "course_run_id""#),
        "{}",
        plain_sql.0
    );
    assert!(!plain_sql.0.contains("ILIKE"), "{}", plain_sql.0);
    assert!(
        !plain_sql.0.contains("dispatch_bookings"),
        "{}",
        plain_sql.0
    );

    let (confirmed_sql, _) = statement(&board_page_query(&BoardPageQuery {
        limit: 50,
        before_at: None,
        before_id: None,
        status: None,
        search: None,
        lecturer_id: None,
        confirmed_only: true,
    }));
    assert!(
        confirmed_sql.0.contains("dispatch_bookings"),
        "{}",
        confirmed_sql.0
    );
    assert!(
        confirmed_sql.0.contains("confirmed") || confirmed_sql.0.contains("EXISTS"),
        "{}",
        confirmed_sql.0
    );

    let (filtered_sql, _) = statement(&board_page_query(&BoardPageQuery {
        limit: 25,
        before_at: Some("2026-01-01T00:00:00Z"),
        before_id: Some("00000000-0000-4000-8000-000000000001"),
        status: Some("published"),
        search: Some(r"50%_Berlin"),
        lecturer_id: Some("00000000-0000-4000-8000-000000000002"),
        confirmed_only: true,
    }));
    assert!(
        filtered_sql.0.contains("dispatch_bookings"),
        "{}",
        filtered_sql.0
    );
    assert_eq!(
        filtered_sql.0.matches("ILIKE").count(),
        2,
        "{}",
        filtered_sql.0
    );
    assert!(!filtered_sql.0.contains("50%_Berlin"), "{}", filtered_sql.0);
    assert!(filtered_sql.0.contains("LIMIT"), "{}", filtered_sql.0);

    let (lecturers_sql, _) = statement(&board_lecturers_query());
    assert!(lecturers_sql.0.contains("DISTINCT"), "{}", lecturers_sql.0);
    assert!(
        lecturers_sql.0.contains(r#""sort_key""#),
        "{}",
        lecturers_sql.0
    );
    assert!(
        lecturers_sql.0.contains(r#""j"."manager""#),
        "{}",
        lecturers_sql.0
    );
    assert!(lecturers_sql.0.contains("LIMIT"), "{}", lecturers_sql.0);
}

pub(super) async fn pending_company_requests(db: &mut PgConnection) -> Result<usize> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
            .from_as(("private", "spend_requests"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "spend_companies"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "status")).eq("submitted"))
            .and_where(Expr::col(("r", "job_id")).is_null())
            .limit(LIMIT as u64),
    );
    Ok(bounded(sqlx::query_with(sql, args).fetch_all(db).await?)?.len())
}
