//! Persistence for the idempotent readiness request protocol.
use serde_json::Value;
use sqlx::PgConnection;
use sqlx::postgres::PgRow;

use super::super::{DENIED, Result, decode};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};

pub(super) struct Receipt {
    pub(super) payload: Value,
    pub(super) result: String,
}

pub(super) async fn settings_insert(db: &mut PgConnection, run: &str) -> Result<()> {
    sqlx::query(crate::activity_facts_sql::SETTINGS_INSERT)
        .bind(run)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn lock_settings(db: &mut PgConnection, run: &str) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("course_run_id"), "course_run_id")
            .column("version")
            .column("materials_required")
            .column("customer_required")
            .column("contact_required")
            .column("agreement_required")
            .column("instructions_required")
            .column("instructions")
            .column("instruction_version")
            .column("meeting_url")
            .expr_as(text("preparation_deadline"), "preparation_deadline")
            .column("confirmed_schedule")
            .column("confirmed_staffing")
            .expr_as(text("confirmed_by"), "confirmed_by")
            .expr_as(text("confirmed_at"), "confirmed_at")
            .expr_as(text("updated_at"), "updated_at")
            .from(("private", "start_settings_row"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn settings_update(
    db: &mut PgConnection,
    run: &str,
    materials: bool,
    customer: bool,
    contact: bool,
    agreement: bool,
    required: bool,
    instruction_version: i32,
    instructions: String,
    meeting_url: &str,
    deadline: Option<String>,
    next: i32,
    expected: i32,
    now: &str,
) -> Result<Option<PgRow>> {
    Ok(sqlx::query(crate::activity_facts_sql::SETTINGS_UPDATE)
        .bind(run)
        .bind(materials)
        .bind(customer)
        .bind(contact)
        .bind(agreement)
        .bind(required)
        .bind(instruction_version)
        .bind(instructions)
        .bind(meeting_url)
        .bind(deadline)
        .bind(next)
        .bind(expected)
        .bind(now)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn lock_run(db: &mut PgConnection, run: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "start_task_run"))
            .and_where(Expr::col("id").eq(uuid(run)))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    advisory_lock(db, format!("course-readiness:{run}")).await
}

pub(super) async fn prior(db: &mut PgConnection, request_id: &str) -> Result<Option<Receipt>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("payload"), "payload")
            .expr_as(text("result"), "result")
            .from(("private", "start_task_requests"))
            .and_where(Expr::col("request_id").eq(uuid(request_id))),
    );
    let prior = sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_optional(db)
        .await?;
    prior
        .map(|(payload, result)| {
            Ok(Receipt {
                payload: decode(&payload)?,
                result,
            })
        })
        .transpose()
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    request_id: &str,
    payload: &Value,
    key: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_task_requests"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(request_id),
                Expr::val(payload.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                uuid(key),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn record_event(
    db: &mut PgConnection,
    run: &str,
    action: &str,
    details: &Value,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_task_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(action.to_owned()),
                Expr::val(details.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn lock_responsible(db: &mut PgConnection, id: &str) -> Result<Option<()>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "start_edit_people"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|_| ()))
}

pub(super) async fn task_run(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("course_run_id"), "course_run_id")
            .from(("private", "start_done_tasks"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn lock_completion(
    db: &mut PgConnection,
    id: &str,
    run: &str,
) -> Result<Option<(i32, bool, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr_as(text("completed_at"), "completed_at")
            .from(("private", "start_done_tasks"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn has_allocation(db: &mut PgConnection, run: &str) -> Result<bool> {
    let query = Query::select()
        .column("id")
        .from(("private", "start_allocations"))
        .and_where(Expr::col("run_id").eq(uuid(run)))
        .and_where(Expr::col("lecturer_id").eq(Func::cust("auth.uid")))
        .limit(1)
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(query)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn instructions(db: &mut PgConnection, version: i32) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("instructions")
            .from(("private", "start_ack_instructions"))
            .and_where(Expr::col("instruction_version").eq(version))
            .lock_shared(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn ack_receipt(db: &mut PgConnection, version: i32) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "start_ack_receipts"))
            .and_where(Expr::col("instruction_version").eq(version)),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn insert_ack_receipt(
    db: &mut PgConnection,
    run: &str,
    version: i32,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_ack_receipts"))
            .columns(["course_run_id", "instruction_version", "user_id"])
            .values_panic([uuid(run), Expr::val(version), Func::cust("auth.uid").into()])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn lock_check_run(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "training_check_run"))
            .lock(LockType::NoKeyUpdate),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn check_receipt(db: &mut PgConnection, issue: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("fingerprint")
            .from(("private", "training_check_receipts"))
            .and_where(Expr::col("issue").eq(issue.to_owned()))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn update_check_receipt(
    db: &mut PgConnection,
    issue: &str,
    fingerprint: &str,
    now: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "training_check_receipts"))
            .value("fingerprint", fingerprint.to_owned())
            .value(
                "acknowledged_at",
                Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("issue").eq(issue.to_owned())),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn insert_check_receipt(
    db: &mut PgConnection,
    run: &str,
    issue: &str,
    fingerprint: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "training_check_receipts"))
            .columns(["actor_id", "run_id", "issue", "fingerprint"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(run),
                Expr::val(issue.to_owned()),
                Expr::val(fingerprint.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn delete_check_receipt(
    db: &mut PgConnection,
    issue: &str,
    fingerprint: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "training_check_receipts"))
            .and_where(Expr::col("issue").eq(issue.to_owned()))
            .and_where(Expr::col("fingerprint").eq(fingerprint.to_owned())),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn save_escalation(
    db: &mut PgConnection,
    run: &str,
    issue: &str,
    fingerprint: &str,
    key: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "training_check_tasks"))
            .value("task_id", uuid(key))
            .and_where(Expr::col("issue").eq(issue.to_owned()))
            .and_where(Expr::col("fingerprint").eq(fingerprint.to_owned())),
    );
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "training_check_tasks"))
                .columns(["run_id", "issue", "fingerprint", "task_id"])
                .values_panic([
                    uuid(run),
                    Expr::val(issue.to_owned()),
                    Expr::val(fingerprint.to_owned()),
                    uuid(key),
                ]),
        );
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn advisory_lock(db: &mut PgConnection, key: String) -> Result<()> {
    let hash = Func::cust("hashtextextended").arg(key).arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn task_record(
    db: &mut PgConnection,
    key: &str,
    lock: bool,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .expr_as(text("course_run_id"), "course_run_id")
        .column("title")
        .expr_as(text("responsible_user_id"), "responsible_user_id")
        .column("required")
        .expr_as(text("due_at"), "due_at")
        .expr_as(text("completed_at"), "completed_at")
        .expr_as(text("completed_by"), "completed_by")
        .expr_as(text("archived_at"), "archived_at")
        .column("version")
        .expr_as(text("created_at"), "created_at")
        .from(("private", "start_edit_tasks"))
        .and_where(Expr::col("id").eq(uuid(key)));
    if lock {
        query.lock_exclusive();
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) struct TaskEdit<'a> {
    pub(super) title: &'a str,
    pub(super) responsible: &'a str,
    pub(super) required: bool,
    pub(super) due: Option<String>,
    pub(super) completed: Option<&'a str>,
    pub(super) owner: Option<&'a str>,
    pub(super) archived: Option<String>,
}

pub(super) async fn update_task(
    db: &mut PgConnection,
    key: &str,
    edit: TaskEdit<'_>,
    next: i32,
    prior: i32,
) -> Result<bool> {
    Ok(
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_START_EDIT_TASKS)
            .bind(edit.title)
            .bind(edit.responsible)
            .bind(edit.required)
            .bind(edit.due)
            .bind(edit.completed)
            .bind(edit.owner)
            .bind(edit.archived)
            .bind(key)
            .bind(next)
            .bind(prior)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}

pub(super) async fn create_task(
    db: &mut PgConnection,
    run: &str,
    title: &str,
    responsible: &str,
    required: bool,
    due: Option<String>,
) -> Result<String> {
    Ok(
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_START_EDIT_TASKS)
            .bind(run)
            .bind(title)
            .bind(responsible)
            .bind(required)
            .bind(due)
            .fetch_one(db)
            .await?,
    )
}

pub(super) async fn complete_task(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    prior: i32,
    completed: Option<String>,
) -> Result<bool> {
    let sql = if completed.is_some() {
        crate::invoice_repository::business_activity::UPDATED_START_DONE_TASKS
    } else {
        crate::invoice_repository::business_activity::UPDATED_START_DONE_TASKS_2
    };
    let query = sqlx::query(sql).bind(key).bind(next).bind(prior);
    let query = if let Some(completed) = completed {
        query.bind(completed)
    } else {
        query
    };
    Ok(query.execute(db).await?.rows_affected() == 1)
}

pub(super) async fn escalations(
    db: &mut PgConnection,
    issue: &str,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("t", "id")).cast_as("text"), "id")
            .column(("t", "state"))
            .expr_as(Expr::col(("t", "due_at")).cast_as("text"), "due_at")
            .column(("t", "display_name"))
            .column(("x", "fingerprint"))
            .from_as(("private", "training_check_tasks"), "x")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "work_visible"),
                "t",
                Expr::col(("t", "id"))
                    .equals(("x", "task_id"))
                    .and(Expr::col(("t", "scope")).eq("operations")),
            )
            .and_where(Expr::col(("x", "issue")).eq(issue.to_owned()))
            .order_by(("t", "created_at"), Order::Desc)
            .order_by(("t", "id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
