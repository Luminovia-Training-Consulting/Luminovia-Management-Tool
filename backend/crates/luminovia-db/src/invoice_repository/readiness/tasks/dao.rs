//! Persistence for the idempotent readiness request protocol.
use serde_json::Value;
use sqlx::PgConnection;
use sqlx::postgres::PgRow;

use super::super::{DENIED, Result, decode};
use crate::invoice_repository::builder::{statement, text, uuid};
use crate::invoice_repository::readiness::activity_dao::{
    business, business_write, state_write, wire,
};
use sea_query::{
    Expr, ExprTrait, Func, LockType, OnConflict, Order, Query, SelectStatement, WithQuery,
};
use std::sync::LazyLock;

pub(super) struct Receipt {
    pub(super) payload: Value,
    pub(super) result: String,
}

fn insert_settings(run: &str) -> WithQuery {
    state_write(
        Query::insert()
            .into_table(("private", "start_settings_row"))
            .columns(["course_run_id"])
            .values_panic([uuid(run)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col("course_run_id")
            .take(),
        "course.readiness_changed",
        None,
    )
}
pub(super) async fn settings_insert(db: &mut PgConnection, run: &str) -> Result<()> {
    let (sql, args) = statement(&insert_settings(run));
    sqlx::query_with(sql, args).execute(db).await?;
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

/// Updated readiness settings fields and optimistic lock version.
#[derive(Default)]
pub(super) struct SettingsUpdateArgs<'a> {
    pub(super) run: &'a str,
    pub(super) materials: bool,
    pub(super) customer: bool,
    pub(super) contact: bool,
    pub(super) agreement: bool,
    pub(super) required: bool,
    pub(super) instruction_version: i32,
    pub(super) instructions: String,
    pub(super) meeting_url: &'a str,
    pub(super) deadline: Option<String>,
    pub(super) next: i32,
    pub(super) expected: i32,
    pub(super) now: &'a str,
}

pub(super) async fn settings_update(
    db: &mut PgConnection,
    input: SettingsUpdateArgs<'_>,
) -> Result<Option<PgRow>> {
    let query = update_settings(input);
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

fn update_settings(input: SettingsUpdateArgs<'_>) -> WithQuery {
    let flags = [
        "materials_required",
        "customer_required",
        "contact_required",
        "agreement_required",
        "instructions_required",
    ];
    let cols = [
        "course_run_id",
        "version",
        "materials_required",
        "customer_required",
        "contact_required",
        "agreement_required",
        "instructions_required",
        "instructions",
        "instruction_version",
        "meeting_url",
        "preparation_deadline",
        "confirmed_schedule",
        "confirmed_staffing",
        "confirmed_by",
        "confirmed_at",
        "updated_at",
    ];
    let changed = Query::update()
        .table(("private", "start_settings_row"))
        .value("version", input.next)
        .values(
            flags.into_iter().zip(
                [
                    input.materials,
                    input.customer,
                    input.contact,
                    input.agreement,
                    input.required,
                ]
                .map(Expr::val),
            ),
        )
        .value("instruction_version", input.instruction_version)
        .value("instructions", input.instructions)
        .value("meeting_url", input.meeting_url.to_owned())
        .value("preparation_deadline", timestamp(input.deadline))
        .value("updated_at", timestamp(Some(input.now.to_owned())))
        .and_where(Expr::col("course_run_id").eq(uuid(input.run)))
        .and_where(Expr::col("version").eq(input.expected))
        .returning(Query::returning().columns(cols))
        .take();
    let mut result = Query::select();
    result.expr_as(Expr::col("course_run_id"), "target");
    for column in cols {
        if matches!(
            column,
            "course_run_id"
                | "preparation_deadline"
                | "confirmed_by"
                | "confirmed_at"
                | "updated_at"
        ) {
            result.expr_as(text(column), column);
        } else {
            result.column(column);
        }
    }
    state_write(changed, "course.readiness_changed", Some(result))
}

pub(in crate::invoice_repository) fn settings_signatures() -> &'static [&'static str] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(insert_settings("")),
            wire(update_settings(SettingsUpdateArgs::default())),
        ]
    });
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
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
                crate::invoice_repository::builder::auth_uid(),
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
                crate::invoice_repository::builder::auth_uid(),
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

pub(super) async fn has_allocation(
    db: &mut PgConnection,
    run: &str,
    lecturer_id: &str,
) -> Result<bool> {
    let query = Query::select()
        .column("id")
        .from(("private", "start_allocations"))
        .and_where(Expr::col("run_id").eq(uuid(run)))
        .and_where(Expr::col("lecturer_id").eq(uuid(lecturer_id)))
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

pub(super) async fn ack_receipt(
    db: &mut PgConnection,
    version: i32,
    lecturer_id: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "start_ack_receipts"))
            .and_where(Expr::col("instruction_version").eq(version))
            .and_where(Expr::col("user_id").eq(uuid(lecturer_id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn insert_ack_receipt(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    lecturer_id: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_ack_receipts"))
            .columns(["course_run_id", "instruction_version", "user_id"])
            .values_panic([uuid(run), Expr::val(version), uuid(lecturer_id)])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn delete_ack_receipt(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "start_ack_receipts"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("instruction_version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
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
                crate::invoice_repository::builder::auth_uid(),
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
    let (sql, args) = statement(&update_task_query(key, edit, next, prior));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

fn timestamp(value: Option<String>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

fn task_events(action: &'static str) -> SelectStatement {
    business("course_readiness_tasks", action, Expr::col(("c", "id")))
}

fn update_task_query(key: &str, edit: TaskEdit<'_>, next: i32, prior: i32) -> WithQuery {
    let write = Query::update()
        .table(("private", "start_edit_tasks"))
        .value("title", edit.title.to_owned())
        .value("responsible_user_id", uuid(edit.responsible))
        .value("required", edit.required)
        .value("due_at", timestamp(edit.due))
        .value("completed_at", timestamp(edit.completed.map(str::to_owned)))
        .value(
            "completed_by",
            Expr::val(edit.owner.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .value("archived_at", timestamp(edit.archived))
        .value("version", next)
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").eq(prior))
        .returning_col("id")
        .take();
    business_write(write, task_events("updated"), None)
}

fn create_task_query(
    run: &str,
    title: &str,
    responsible: &str,
    required: bool,
    due: Option<String>,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "start_edit_tasks"))
        .columns([
            "course_run_id",
            "title",
            "responsible_user_id",
            "required",
            "due_at",
        ])
        .values_panic([
            uuid(run),
            Expr::val(title.to_owned()),
            uuid(responsible),
            Expr::val(required),
            timestamp(due),
        ])
        .returning_col("id")
        .take();
    business_write(
        write,
        task_events("created"),
        Some(Query::select().expr(text("id")).take()),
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
    let (sql, args) = statement(&create_task_query(run, title, responsible, required, due));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) enum CompletionState {
    Prepared(String),
    Open,
    Cancelled(String),
}

fn completion_query(key: &str, next: i32, prior: i32, state: CompletionState) -> WithQuery {
    let mut write = Query::update();
    write.table(("private", "start_done_tasks"));
    // Keep completed_at first in SET to match learning_remaining_dao's WHEN prefix.
    match state {
        CompletionState::Prepared(now) => {
            write
                .value("completed_at", timestamp(Some(now)))
                .value(
                    "completed_by",
                    crate::invoice_repository::builder::auth_uid(),
                )
                .value("archived_at", Expr::null());
        }
        CompletionState::Open => {
            write
                .value("completed_at", Expr::null())
                .value("completed_by", Expr::null())
                .value("archived_at", Expr::null());
        }
        CompletionState::Cancelled(now) => {
            write
                .value("completed_at", Expr::null())
                .value("completed_by", Expr::null())
                .value("archived_at", timestamp(Some(now)));
        }
    }
    write
        .value("version", next)
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").eq(prior))
        .returning_col("id");
    business_write(write, task_events("updated"), None)
}

pub(super) async fn complete_task(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    prior: i32,
    state: CompletionState,
) -> Result<bool> {
    let (sql, args) = statement(&completion_query(key, next, prior, state));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(in crate::invoice_repository) fn task_signatures() -> &'static [&'static str] {
    static SQL: LazyLock<[String; 5]> = LazyLock::new(|| {
        [
            wire(update_task_query(
                "",
                TaskEdit {
                    title: "",
                    responsible: "",
                    required: false,
                    due: None,
                    completed: None,
                    owner: None,
                    archived: None,
                },
                0,
                0,
            )),
            wire(create_task_query("", "", "", false, None)),
            wire(completion_query(
                "",
                0,
                0,
                CompletionState::Prepared(String::new()),
            )),
            wire(completion_query("", 0, 0, CompletionState::Open)),
            wire(completion_query(
                "",
                0,
                0,
                CompletionState::Cancelled(String::new()),
            )),
        ]
    });
    static LIST: LazyLock<[&str; 5]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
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

pub(super) async fn actor_is_client(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("client")
            .from(("private", "start_actor")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn company_manager_for_run(db: &mut PgConnection, run: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("company_manager")
            .from(("private", "start_run_index_v2"))
            .and_where(Expr::col("id").eq(uuid(run))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .unwrap_or(false))
}
