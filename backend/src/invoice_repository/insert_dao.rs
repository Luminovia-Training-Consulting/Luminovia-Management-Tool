//! Single-row writes to reviewed transaction-scoped views. The caller
//! supplies values in declared parameter order, never identifiers or casts.
use super::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, InsertStatement, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

fn optional_uuid(key: Option<&str>) -> Expr {
    Expr::val(key.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
fn actor() -> Expr {
    Expr::from(Func::cust("auth.uid"))
}
fn jsonb(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as("jsonb")
}
fn timestamptz(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

async fn insert(
    db: &mut PgConnection,
    query: InsertStatement,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).execute(db).await
}

// Derive both lists from the same field pairs. Column count and value
// count therefore agree for every registered write.
macro_rules! inserts {
    ($($name:ident($($param:ident:$ty:ty),+) { $($column:ident : $expr:expr),+ };)+) => {
        $(
            pub(super) async fn $name(db:&mut PgConnection,$($param:$ty),+)->Result<PgQueryResult,sqlx::Error>{
                let mut query=Query::insert();
                query.into_table(("private",stringify!($name)))
                    .columns([$(stringify!($column)),+])
                    .values_panic([$($expr),+]);
                insert(db,query).await
            }
        )+
    }
}
inserts! {
    account_write_avatar(document_version_id: &str) {
        user_id: actor(),
        document_version_id: uuid(document_version_id)
    };
    allocate_members(room_id: &str, user_id: &str) {
        room_id: uuid(room_id),
        user_id: uuid(user_id)
    };
    allocate_overrides(claim_id: &str) {
        claim_id: uuid(claim_id)
    };
    amend_operations(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    assess_exam_results(run_id: &str, submitted_version_id: &str, submitted_at: &str) {
        run_id: uuid(run_id),
        participant_id: actor(),
        submitted_version_id: uuid(submitted_version_id),
        submitted_at: timestamptz(submitted_at)
    };
    assist_edit_requests(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: jsonb(result)
    };
    att_ready_requests(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    chat_write_mention_receipt(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: jsonb(result)
    };
    chat_write_reply_links(message_id: &str, reply_to_id: &str) {
        message_id: uuid(message_id),
        reply_to_id: uuid(reply_to_id)
    };
    chat_write_reply_receipt(request_id: &str, payload: &str, reply_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        reply_id: uuid(reply_id)
    };
    ciw_members(room_id: &str, user_id: &str) {
        room_id: uuid(room_id),
        user_id: uuid(user_id)
    };
    copy_write_requests(request_id: Option<&str>, target_run_id: &str, command: &str) {
        actor_id: actor(),
        request_id: optional_uuid(request_id),
        target_run_id: uuid(target_run_id),
        command: jsonb(command)
    };
    correct_operations(payload: &str, result: &str, request_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    correct_outdated(session_id: &str, amendment_id: &str) {
        session_id: uuid(session_id),
        amendment_id: uuid(amendment_id)
    };
    correct_retired(course_session_id: &str, group_id: &str, course_session: &str, offer_sessions: &str) {
        course_session_id: uuid(course_session_id),
        group_id: uuid(group_id),
        course_session: jsonb(course_session),
        offer_sessions: jsonb(offer_sessions)
    };
    create_job_links(client_id: &str, course_run_id: &str, parameters: &str, job_id: &str) {
        actor_id: actor(),
        client_id: uuid(client_id),
        course_run_id: uuid(course_run_id),
        parameters: jsonb(parameters),
        job_id: uuid(job_id)
    };
    creator_drafts(id: &str, course_run_id: Option<&str>, payload: &str) {
        id: uuid(id),
        owner_id: actor(),
        course_run_id: optional_uuid(course_run_id),
        payload: jsonb(payload)
    };
    decision_write_actions(payload: &str, result: &str, request_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    enrol_write_members(room_id: &str, user_id: &str) {
        room_id: uuid(room_id),
        user_id: uuid(user_id)
    };
    forum_self_subscription(thread_id: &str) {
        thread_id: uuid(thread_id),
        user_id: actor()
    };
    history_write_pin(message_id: &str) {
        message_id: uuid(message_id)
    };
    identity_client(user_id: &str, organisation_id: &str) {
        user_id: uuid(user_id),
        organisation_id: uuid(organisation_id)
    };
    intake_write_receipts(request_id: &str, signature: &str, enquiry_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        signature: jsonb(signature),
        enquiry_id: uuid(enquiry_id)
    };
    market_write_actions(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    messaging_write_lounge(room_id: &str) {
        room_id: uuid(room_id),
        user_id: actor()
    };
    order_mail(notification_id: &str, occurrence_at: &str) {
        notification_id: uuid(notification_id),
        occurrence_at: timestamptz(occurrence_at)
    };
    participant_assign_members(room_id: &str, user_id: &str) {
        room_id: uuid(room_id),
        user_id: uuid(user_id)
    };
    path_enrol_chat(room_id: &str, user_id: &str) {
        room_id: uuid(room_id),
        user_id: uuid(user_id)
    };
    path_skill_framework(id: &str, organisation_id: &str) {
        id: uuid(id),
        organisation_id: uuid(organisation_id),
        revision: Expr::val(1_i32)
    };
    planner_write_requests(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: jsonb(result)
    };
    receivable_operations(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: jsonb(result)
    };
    release_write_actions(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: uuid(result)
    };
    release_write_commands(request_id: &str, payload: &str, withdrawal_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        withdrawal_id: uuid(withdrawal_id)
    };
    removal_assignment_capture(operation_id: &str, job_id: &str, lecturer_id: &str) {
        operation_id: uuid(operation_id),
        job_id: uuid(job_id),
        lecturer_id: uuid(lecturer_id)
    };
    request_write_briefs(request_id: &str, content: &str) {
        request_id: uuid(request_id),
        content: jsonb(content),
        version: Expr::val(1_i32)
    };
    staff_clock_requests(request_id: &str, payload: &str, result: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        payload: jsonb(payload),
        result: jsonb(result)
    };
}
