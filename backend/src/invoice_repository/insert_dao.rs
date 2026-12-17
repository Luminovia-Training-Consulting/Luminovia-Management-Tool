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
    api_access_write_scopes(user_id: &str, scopes: &[String]) {
        user_id: uuid(user_id),
        scopes: Expr::val(scopes.to_vec())
    };
    assess_own_draft(run_id: String, quiz_version: i32, attempt_number: i32, request_id: String, answers: String) {
        run_id: Expr::val(run_id).cast_as("text").cast_as("uuid"),
        quiz_version: Expr::val(quiz_version),
        user_id: actor(),
        attempt_number: Expr::val(attempt_number),
        revision: Expr::val(1_i32),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        answers: Expr::val(answers).cast_as("text").cast_as("jsonb")
    };
    assess_text_attempt(run_id: &str, exam_revision: i32, revision: i32, answers: String, submitted_at: Option<String>) {
        run_id: uuid(run_id),
        exam_revision: Expr::val(exam_revision),
        learner_id: actor(),
        revision: Expr::val(revision),
        answers: Expr::val(answers).cast_as("text").cast_as("jsonb"),
        submitted_at: Expr::val(submitted_at).cast_as("text").cast_as("timestamptz")
    };
    assess_text_review(run_id: &str, exam_revision: i32, learner_id: String, revision: i32, points: String, feedback: &str) {
        run_id: uuid(run_id),
        exam_revision: Expr::val(exam_revision),
        learner_id: Expr::val(learner_id).cast_as("text").cast_as("uuid"),
        revision: Expr::val(revision),
        points: Expr::val(points).cast_as("text").cast_as("jsonb"),
        feedback: Expr::val(feedback.to_owned()),
        assessed_by: actor()
    };
    assess_text_time(run_id: &str, exam_revision: i32, learner_id: String, revision: i32, extra_minutes: i32) {
        run_id: uuid(run_id),
        exam_revision: Expr::val(exam_revision),
        learner_id: Expr::val(learner_id).cast_as("text").cast_as("uuid"),
        revision: Expr::val(revision),
        extra_minutes: Expr::val(extra_minutes)
    };
    block_assign_approvals(job_id: &str, lecturer_id: &str, request_id: &str, reason: &str) {
        job_id: uuid(job_id),
        lecturer_id: uuid(lecturer_id),
        request_id: uuid(request_id),
        approved_by: actor(),
        reason: Expr::val(reason.to_owned())
    };
    calendar_delivery(course_run_id: &str, defaults: String, overrides_enabled: bool) {
        course_run_id: uuid(course_run_id),
        defaults: Expr::val(defaults).cast_as("text").cast_as("jsonb"),
        overrides_enabled: Expr::val(overrides_enabled)
    };
    catalogue_lock_receipts(request_id: String, request_digest: &[u8]) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        request_digest: Expr::val(request_digest.to_vec())
    };
    catalogue_org_history(request_id: &str, organisation_id: &str, requested_enabled: bool, expected_version: i32, result: String) {
        actor_id: actor(),
        request_id: uuid(request_id),
        organisation_id: uuid(organisation_id),
        requested_enabled: Expr::val(requested_enabled),
        expected_version: Expr::val(expected_version),
        result: Expr::val(result).cast_as("text").cast_as("jsonb")
    };
    catalogue_org_policy(organisation_id: &str, mode: &str, lead_hours: i32) {
        organisation_id: uuid(organisation_id),
        mode: Expr::val(mode.to_owned()),
        lead_hours: Expr::val(lead_hours),
        revision: Expr::val(1_i32)
    };
    chat_write_revisions(id: &str, message_id: &str, action: &str, previous_body: String) {
        id: uuid(id),
        message_id: uuid(message_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        previous_body: Expr::val(previous_body)
    };
    chat_write_send_row(id: &str, room_id: &str, client_id: &str, request_hash: String, body: String, document_id: Option<&str>) {
        id: uuid(id),
        room_id: uuid(room_id),
        sender_id: actor(),
        client_id: uuid(client_id),
        request_hash: Expr::val(request_hash),
        body: Expr::val(body),
        document_id: optional_uuid(document_id)
    };
    comment_moderate_revision(comment_id: &str, version: i32, previous_body: &str, action: &str, reason: &str) {
        comment_id: uuid(comment_id),
        version: Expr::val(version),
        actor_id: actor(),
        previous_body: Expr::val(previous_body.to_owned()),
        action: Expr::val(action.to_owned()),
        reason: Expr::val(reason.to_owned())
    };
    comment_teaching_write_preparation(run_id: &str, exam_version: i32) {
        run_id: uuid(run_id),
        lecturer_id: actor(),
        exam_version: Expr::val(exam_version)
    };
    consent_events(change_id: &str, action: &str, note: &str, previous_version: i32) {
        change_id: uuid(change_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        note: Expr::val(note.to_owned()),
        previous_version: Expr::val(previous_version)
    };
    correct_receipts(request_id: String, request_digest: Vec<u8>, result: String, money_scope: Option<&str>) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        request_digest: Expr::val(request_digest),
        result: Expr::val(result).cast_as("text").cast_as("jsonb"),
        money_scope: Expr::val(money_scope.map(str::to_owned))
    };
    cw_assign_reviews(attempt_id: &str, version: i32, state: &str, scores: String, feedback: &str, private_note: &str) {
        attempt_id: uuid(attempt_id),
        version: Expr::val(version),
        state: Expr::val(state.to_owned()),
        scores: Expr::val(scores).cast_as("text").cast_as("jsonb"),
        feedback: Expr::val(feedback.to_owned()),
        private_note: Expr::val(private_note.to_owned())
    };
    cw_assign_teams(id: &str, assignment_id: &str, title: &str, due_at: Option<String>, max_attempts: Option<i32>, rubric: Option<String>) {
        id: uuid(id),
        assignment_id: uuid(assignment_id),
        title: Expr::val(title.to_owned()),
        due_at: Expr::val(due_at).cast_as("text").cast_as("timestamptz"),
        version: Expr::val(1_i32),
        max_attempts: Expr::val(max_attempts),
        rubric: Expr::val(rubric).cast_as("text").cast_as("jsonb")
    };
    decision_write_items(claim_id: &str, decision: &str) {
        claim_id: uuid(claim_id),
        decision: Expr::val(decision.to_owned()),
        decided_by: actor()
    };
    decision_write_reviews(claim_id: &str, note: &str) {
        claim_id: uuid(claim_id),
        reviewer_id: actor(),
        note: Expr::val(note.to_owned())
    };
    deletion_plan_record(request_id: &str, request_digest: &[u8], operation_receipts: String) {
        actor_id: actor(),
        request_id: uuid(request_id),
        request_digest: Expr::val(request_digest.to_vec()),
        operation_receipts: Expr::val(operation_receipts).cast_as("text").cast_as("jsonb")
    };
    discussion_origin(room_id: &str, user_id: &str, manual: bool, assignment: bool) {
        room_id: uuid(room_id),
        user_id: uuid(user_id),
        manual: Expr::val(manual),
        assignment: Expr::val(assignment),
        unknown: Expr::val(false)
    };
    enrol_write_origins(room_id: &str, user_id: &str, unknown: bool) {
        room_id: uuid(room_id),
        user_id: uuid(user_id),
        assignment: Expr::val(true),
        unknown: Expr::val(unknown)
    };
    evaluation_revision(evaluation_id: String, version: i32) {
        evaluation_id: Expr::val(evaluation_id).cast_as("text").cast_as("uuid"),
        version: Expr::val(version)
    };
    file_worker_evidence_audit(actor_id: String, action: &str, resource_id: String, details: String) {
        actor_id: Expr::val(actor_id).cast_as("text").cast_as("uuid"),
        action: Expr::val(action.to_owned()),
        resource_id: Expr::val(resource_id).cast_as("text").cast_as("uuid"),
        details: Expr::val(details).cast_as("text").cast_as("jsonb")
    };
    grading_write_release(run_id: &str, user_id: &str, revision: i32, review_revision: i32) {
        run_id: uuid(run_id),
        user_id: uuid(user_id),
        revision: Expr::val(revision),
        review_revision: Expr::val(review_revision),
        released_by: actor()
    };
    handover_write_approvals(job_id: &str, lecturer_id: &str, request_id: &str, reason: &str) {
        job_id: uuid(job_id),
        lecturer_id: uuid(lecturer_id),
        request_id: uuid(request_id),
        approved_by: actor(),
        reason: Expr::val(reason.to_owned())
    };
    import_receipts(request_id: &str, request_digest: &[u8], template_id: &str, course_run_id: &str, job_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        request_digest: Expr::val(request_digest.to_vec()),
        template_id: uuid(template_id),
        course_run_id: uuid(course_run_id),
        job_id: uuid(job_id),
        published: Expr::val(true)
    };
    intake_write_events(enquiry_id: &str, action: &str, reason: &str) {
        enquiry_id: uuid(enquiry_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        reason: Expr::val(reason.to_owned())
    };
    launch_consume_replay(registration_id: &str, nonce_hash: Vec<u8>, state_hash: Vec<u8>, expires_at: String) {
        registration_id: uuid(registration_id),
        nonce_hash: Expr::val(nonce_hash),
        state_hash: Expr::val(state_hash),
        expires_at: Expr::val(expires_at).cast_as("text").cast_as("timestamptz")
    };
    lw_tokens(token_hash: Vec<u8>, registration_id: &str, registration_version: i32, scopes: &[String], expires_at: String) {
        token_hash: Expr::val(token_hash),
        registration_id: uuid(registration_id),
        registration_version: Expr::val(registration_version),
        scopes: Expr::val(scopes.to_vec()),
        expires_at: Expr::val(expires_at).cast_as("text").cast_as("timestamptz")
    };
    mail_retry_record(outbox_id: &str, failed_at: String, request_id: String, attempt_count: i32, error_code: Option<&str>) {
        outbox_id: uuid(outbox_id),
        failed_at: Expr::val(failed_at).cast_as("text").cast_as("timestamptz"),
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        attempt_count: Expr::val(attempt_count),
        error_code: Expr::val(error_code.map(str::to_owned))
    };
    material_edit_revisions(resource_id: &str, revision: i32, content: String) {
        resource_id: uuid(resource_id),
        revision: Expr::val(revision),
        content: Expr::val(content).cast_as("text").cast_as("jsonb"),
        changed_by: actor()
    };
    messaging_write_reaction(message_id: &str, emoji: &str, removed_at: Option<&str>) {
        message_id: uuid(message_id),
        user_id: actor(),
        emoji: Expr::val(emoji.to_owned()),
        removed_at: Expr::val(removed_at.map(str::to_owned)).cast_as("text").cast_as("timestamptz")
    };
    native_removal_storage_permits(permit_id: &str, bucket: &str, path: &str) {
        permit_id: uuid(permit_id),
        bucket: Expr::val(bucket.to_owned()),
        path: Expr::val(path.to_owned())
    };
    order_import_receipt(request_id: &str, request_digest: &[u8], company_organisation_id: &str, template_id: Option<&str>, course_run_id: Option<&str>, client_request_id: Option<&str>) {
        actor_id: actor(),
        request_id: uuid(request_id),
        request_digest: Expr::val(request_digest.to_vec()),
        company_organisation_id: uuid(company_organisation_id),
        template_id: optional_uuid(template_id),
        course_run_id: optional_uuid(course_run_id),
        client_request_id: optional_uuid(client_request_id),
        published: Expr::val(false)
    };
    order_revisions(request_id: &str, event: &str, snapshot: String) {
        request_id: uuid(request_id),
        actor_id: actor(),
        event: Expr::val(event.to_owned()),
        snapshot: Expr::val(snapshot).cast_as("text").cast_as("jsonb")
    };
    organisation_create_receipt(request_id: &str, name_fingerprint: Vec<u8>, organisation_id: &str) {
        actor_id: actor(),
        request_id: uuid(request_id),
        name_fingerprint: Expr::val(name_fingerprint),
        organisation_id: uuid(organisation_id)
    };
    package_academy_drafts(request_id: String, request_digest: Vec<u8>, run_id: &str) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        request_digest: Expr::val(request_digest),
        run_id: uuid(run_id)
    };
    package_academy_preparation(request_id: String, course_id: String, item_id: &str, digest: Vec<u8>) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        course_id: Expr::val(course_id).cast_as("text").cast_as("uuid"),
        item_id: uuid(item_id),
        digest: Expr::val(digest)
    };
    package_wiki_links(page_id: String, revision: i32, template_id: String) {
        page_id: Expr::val(page_id).cast_as("text").cast_as("uuid"),
        revision: Expr::val(revision),
        template_id: Expr::val(template_id).cast_as("text").cast_as("uuid")
    };
    package_write_status(run_id: String, through: String, submitted: i32, retries: i32, failure: Option<String>, reported_at: String) {
        run_id: Expr::val(run_id).cast_as("text").cast_as("uuid"),
        through: Expr::val(through).cast_as("text").cast_as("timestamptz"),
        reported_at: Expr::val(reported_at).cast_as("text").cast_as("timestamptz"),
        submitted: Expr::val(submitted),
        retries: Expr::val(retries),
        failure: Expr::val(failure)
    };
    participant_change_receipt(request_id: String, organisation_id: &str, user_id: &str, command: &str, result: String) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        organisation_id: uuid(organisation_id),
        user_id: uuid(user_id),
        command: Expr::val(command.to_owned()),
        result: Expr::val(result).cast_as("text").cast_as("jsonb")
    };
    path_enrol_origins(room_id: &str, user_id: &str, unknown: bool) {
        room_id: uuid(room_id),
        user_id: uuid(user_id),
        assignment: Expr::val(true),
        unknown: Expr::val(unknown)
    };
    path_skill_definition(framework_id: &str, revision: i32, content: String) {
        framework_id: uuid(framework_id),
        revision: Expr::val(revision),
        content: Expr::val(content).cast_as("text").cast_as("jsonb"),
        created_by: actor()
    };
    path_skill_pins(run_id: &str, revision: i32, framework_id: String, framework_revision: i32) {
        run_id: uuid(run_id),
        revision: Expr::val(revision),
        framework_id: Expr::val(framework_id).cast_as("text").cast_as("uuid"),
        framework_revision: Expr::val(framework_revision),
        created_by: actor()
    };
    path_write_curricula(program_id: &str, revision: i32, curriculum: Option<String>) {
        program_id: uuid(program_id),
        revision: Expr::val(revision),
        curriculum: Expr::val(curriculum).cast_as("text").cast_as("jsonb")
    };
    path_write_exceptions(program_id: &str, user_id: &str, position: i32, revision: i32, active: bool, reason: &str) {
        program_id: uuid(program_id),
        user_id: uuid(user_id),
        position: Expr::val(position),
        revision: Expr::val(revision),
        active: Expr::val(active),
        reason: Expr::val(reason.to_owned()),
        decided_by: actor()
    };
    personal_write_attention(enabled: bool, starts_minute: i32, ends_minute: i32, time_zone: String) {
        user_id: actor(),
        enabled: Expr::val(enabled),
        starts_minute: Expr::val(starts_minute),
        ends_minute: Expr::val(ends_minute),
        time_zone: Expr::val(time_zone)
    };
    placement_line(registration_id: &str, id: &str, label: &str, score_maximum: String, resource_id: Option<&str>, tag: Option<&str>) {
        registration_id: uuid(registration_id),
        id: uuid(id),
        resource_link_id: uuid(id),
        label: Expr::val(label.to_owned()),
        score_maximum: Expr::val(score_maximum).cast_as("text").cast_as("numeric"),
        resource_id: Expr::val(resource_id.map(str::to_owned)),
        tag: Expr::val(tag.map(str::to_owned))
    };
    plan_batch_receipts(request_id: String, request_digest: Vec<u8>, operation_receipts: String) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        request_digest: Expr::val(request_digest),
        operation_receipts: Expr::val(operation_receipts).cast_as("text").cast_as("jsonb")
    };
    planner_write_commands(request_id: String, request_digest: Vec<u8>, result: String) {
        actor_id: actor(),
        request_id: Expr::val(request_id).cast_as("text").cast_as("uuid"),
        request_digest: Expr::val(request_digest),
        result: Expr::val(result).cast_as("text").cast_as("jsonb")
    };
    proposal_events(change_id: &str, action: &str, previous_version: i32, note: &str, snapshot: Option<String>) {
        change_id: uuid(change_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        previous_version: Expr::val(previous_version),
        note: Expr::val(note.to_owned()),
        snapshot: Expr::val(snapshot).cast_as("text").cast_as("jsonb")
    };
    relay_activity(action: String, id: String, created_at: String) {
        id: Expr::val(id).cast_as("text").cast_as("uuid"),
        action: Expr::val(action),
        created_at: Expr::val(created_at).cast_as("text").cast_as("timestamptz")
    };
    release_write_events(claim_id: &str, event_type: &str) {
        claim_id: uuid(claim_id),
        actor_id: actor(),
        event_type: Expr::val(event_type.to_owned())
    };
    request_write_history(request_id: &str, event: &str, snapshot: String) {
        request_id: uuid(request_id),
        actor_id: actor(),
        event: Expr::val(event.to_owned()),
        snapshot: Expr::val(snapshot).cast_as("text").cast_as("jsonb")
    };
    sick_days(job_id: &str, source_claim_id: &str, teaching_date: String, released_count: i32, released_gross: String) {
        job_id: uuid(job_id),
        source_claim_id: uuid(source_claim_id),
        teaching_date: Expr::val(teaching_date).cast_as("text").cast_as("date"),
        released_count: Expr::val(released_count),
        released_gross: Expr::val(released_gross).cast_as("text").cast_as("numeric")
    };
    skill_write_events(topic_id: &str, action: &str, version: i32, evidence_id: Option<String>) {
        user_id: actor(),
        topic_id: uuid(topic_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        version: Expr::val(version),
        evidence_id: Expr::val(evidence_id).cast_as("text").cast_as("uuid")
    };
    staff_clock_events(timesheet_id: &str, action: &str, before_state: Option<String>, after_state: String) {
        timesheet_id: uuid(timesheet_id),
        actor_id: actor(),
        action: Expr::val(action.to_owned()),
        before_state: Expr::val(before_state).cast_as("text").cast_as("jsonb"),
        after_state: Expr::val(after_state).cast_as("text").cast_as("jsonb")
    };
    timed_extra_allowances(run_id: &str, participant_id: String, revision: i32, extra_minutes: i32) {
        run_id: uuid(run_id),
        participant_id: Expr::val(participant_id).cast_as("text").cast_as("uuid"),
        revision: Expr::val(revision),
        extra_minutes: Expr::val(extra_minutes)
    };
    ws_edit_attendance(session_id: &str, user_id: &str, state: &str, minutes: i32) {
        session_id: uuid(session_id),
        user_id: uuid(user_id),
        state: Expr::val(state.to_owned()),
        minutes: Expr::val(minutes)
    };
    ws_edit_policies(run_id: &str, version: i32, scheme: &str, bands: String) {
        run_id: uuid(run_id),
        version: Expr::val(version),
        scheme: Expr::val(scheme.to_owned()),
        bands: Expr::val(bands).cast_as("text").cast_as("jsonb"),
        created_by: actor()
    };
    ws_edit_versions(run_id: &str, version: i32, questions: String, pass_percent: i32, max_attempts: i32, published: bool) {
        run_id: uuid(run_id),
        version: Expr::val(version),
        questions: Expr::val(questions).cast_as("text").cast_as("jsonb"),
        pass_percent: Expr::val(pass_percent),
        max_attempts: Expr::val(max_attempts),
        published: Expr::val(published)
    };
}
