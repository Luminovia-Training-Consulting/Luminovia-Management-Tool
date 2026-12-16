//! Permission-scoped database operations for publication plans and receipts.
use super::{PgConnection, Result, Timestamp, Value};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, extension::postgres::PgExpr};

pub(super) struct Plan {
    pub(super) status: String,
    pub(super) zone: String,
    pub(super) version: i32,
    pub(super) state: Option<String>,
    pub(super) audience: Option<String>,
    pub(super) opens_at: Option<String>,
    pub(super) ends_at: Option<String>,
}

pub(super) async fn plan(db: &mut PgConnection, key: &str) -> Result<Option<Plan>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "status",
                "time_zone",
                "lifecycle_version",
                "state",
                "audience",
            ])
            .expr_as(text("opens_at"), "opens_at")
            .expr_as(text("selection_ends_at"), "selection_ends_at")
            .from(("private", "market_plans"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(
        |(status, zone, version, state, audience, opens_at, ends_at)| Plan {
            status,
            zone,
            version,
            state,
            audience,
            opens_at,
            ends_at,
        },
    ))
}

pub(super) async fn invitees(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("lecturer_id"), "lecturer_id")
            .column("display_name")
            .expr_as(Expr::col("cancelled_at").is_not_null(), "cancelled")
            .column("accepted")
            .from(("private", "market_invitations"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .order_by("display_name", Order::Asc)
            .order_by(("market_invitations", "lecturer_id"), Order::Asc)
            .limit(41),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn bump(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    prior: i32,
    capacity: i32,
) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_OFFERS,
    )
    .bind(key)
    .bind(next)
    .bind(prior)
    .bind(capacity)
    .fetch_optional(db)
    .await?)
}

pub(super) async fn claim_statuses(db: &mut PgConnection, key: &str) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .from(("private", "publication_claims"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .limit(50001),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn update_offer(
    db: &mut PgConnection,
    key: &str,
    status: &str,
    next: i32,
    prior: i32,
    capacity: i32,
) -> Result<bool> {
    Ok(sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
    )
    .bind(key)
    .bind(status)
    .bind(next)
    .bind(prior)
    .bind(capacity)
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

pub(super) async fn record_action(
    db: &mut PgConnection,
    worker: &str,
    payload: &Value,
    key: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "market_write_actions"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(worker),
                Expr::val(payload.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                uuid(key),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn first_start(db: &mut PgConnection, key: &str) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("starts_at"), "starts_at")
            .from(("private", "publication_slots"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    crate::invoice_repository::period::first_session_start(db, sqlx::query_with(sql, args)).await
}

pub(super) struct ScheduledPlan {
    pub(super) version: i32,
    pub(super) audience: String,
    pub(super) opens: String,
    pub(super) cutoff: Option<String>,
    pub(super) worker: String,
}

pub(super) async fn save_plan(
    db: &mut PgConnection,
    key: &str,
    exists: bool,
    plan: ScheduledPlan,
) -> Result<String> {
    let opens = Expr::val(plan.opens).cast_as("text").cast_as("timestamptz");
    let cutoff = Expr::val(plan.cutoff)
        .cast_as("text")
        .cast_as("timestamptz");
    let reviewed = Expr::from(Func::cust("auth.uid"));
    let (sql, args) = if exists {
        statement(
            Query::update()
                .table(("private", "market_write_plans"))
                .value("reviewed_by", reviewed)
                .value("job_version", plan.version)
                .value("state", Expr::Constant("scheduled".into()))
                .value("audience", plan.audience)
                .value("opens_at", opens)
                .value("selection_ends_at", cutoff)
                .value("worker_request_id", uuid(&plan.worker))
                .and_where(Expr::col("job_id").eq(uuid(key)))
                .returning(Query::returning().expr(text("worker_request_id"))),
        )
    } else {
        statement(
            Query::insert()
                .into_table(("private", "market_write_plans"))
                .columns([
                    "job_id",
                    "reviewed_by",
                    "job_version",
                    "state",
                    "audience",
                    "opens_at",
                    "selection_ends_at",
                    "worker_request_id",
                ])
                .values_panic([
                    uuid(key),
                    reviewed,
                    Expr::val(plan.version),
                    Expr::Constant("scheduled".into()),
                    Expr::val(plan.audience),
                    opens,
                    cutoff,
                    uuid(&plan.worker),
                ])
                .returning(Query::returning().expr(text("worker_request_id"))),
        )
    };
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn replace_guests(
    db: &mut PgConnection,
    key: &str,
    exists: bool,
    guests: Vec<String>,
) -> Result<()> {
    if exists {
        let (sql, args) = statement(
            Query::delete()
                .from_table(("private", "market_write_guests"))
                .and_where(Expr::col("job_id").eq(uuid(key))),
        );
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    if !guests.is_empty() {
        let mut insert = Query::insert();
        insert
            .into_table(("private", "market_write_guests"))
            .columns(["job_id", "lecturer_id"]);
        for guest in guests {
            insert.values_panic([uuid(key), uuid(&guest)]);
        }
        let (sql, args) = statement(&insert);
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn set_plan_state(
    db: &mut PgConnection,
    key: &str,
    state: &'static str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "market_write_plans"))
            .value("state", Expr::Constant(state.into()))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn lock_request(db: &mut PgConnection, request: &str) -> Result<()> {
    let actor = Expr::from(Func::cust("auth.uid")).cast_as("text");
    let lock_key = Expr::val("job-publication:")
        .concatenate(actor)
        .concatenate(request.to_owned());
    let hash = Func::cust("hashtextextended").arg(lock_key).arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("input"), "input")
            .expr_as(text("receipt"), "receipt")
            .from(("private", "market_write_requests"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) struct JobLock {
    pub(super) version: i32,
    pub(super) status: String,
    pub(super) capacity: i32,
    pub(super) course_run_id: Option<String>,
    pub(super) deadline: Option<String>,
}

pub(super) async fn lock_job(db: &mut PgConnection, key: &str) -> Result<Option<JobLock>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["lifecycle_version", "status", "capacity"])
            .expr_as(text("course_run_id"), "course_run_id")
            .expr_as(text("claim_deadline"), "claim_deadline")
            .from(("private", "market_write_offers"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(
        |(version, status, capacity, course_run_id, deadline)| JobLock {
            version,
            status,
            capacity,
            course_run_id,
            deadline,
        },
    ))
}

pub(super) struct PriorPlan {
    pub(super) version: i32,
    pub(super) state: String,
    pub(super) ends_at: Option<String>,
}

pub(super) async fn lock_plan(db: &mut PgConnection, key: &str) -> Result<Option<PriorPlan>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["job_version", "state"])
            .expr_as(text("selection_ends_at"), "selection_ends_at")
            .from(("private", "market_write_plans"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .lock_exclusive(),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(|(version, state, ends_at)| PriorPlan {
        version,
        state,
        ends_at,
    }))
}

pub(super) async fn cancel_guest(
    db: &mut PgConnection,
    job: &str,
    user: &str,
    now: String,
) -> Result<bool> {
    let confirmed = Query::select()
        .column("job_id")
        .from(("private", "publication_claims"))
        .and_where(Expr::col("job_id").eq(uuid(job)))
        .and_where(Expr::col("lecturer_id").eq(uuid(user)))
        .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
        .to_owned();
    let (sql, args) = statement(
        Query::update()
            .table(("private", "market_write_guests"))
            .value(
                "cancelled_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("lecturer_id").eq(uuid(user)))
            .and_where(Expr::col("cancelled_at").is_null())
            .and_where(Expr::not_exists(confirmed)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn update_plan_version(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "market_write_plans"))
            .value("job_version", version)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    request: &str,
    key: &str,
    input: &Value,
    receipt: &Value,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "market_write_requests"))
            .columns(["actor_id", "request_id", "job_id", "input", "receipt"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(request),
                uuid(key),
                Expr::val(input.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(receipt.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
