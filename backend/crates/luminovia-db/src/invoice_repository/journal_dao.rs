//! Every journal route is a compile-time capability. Only the recorded
//! mutation may supply its event. Runtime and reader share the same builder.
use super::builder::statement;
use crate::invoice_repository::builder::SelectFromChecked as _;
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, OnConflict, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(crate) struct Journal {
    source: &'static str,
    table: &'static str,
}

macro_rules! routes {
    ($($key:ident => $source:literal,)+) => {
        $(pub(crate) const $key:Journal=Journal{source:$source,table:concat!("journal_",$source)};)+
        const ROUTES:&[Journal]=&[$($key,)+];
    }
}
routes! {
    ACCESS_FILE_AUDIT => "access_file_audit",
    ASSESS_LOCK_AUDIT => "assess_lock_audit",
    ATT_LOCK_EVENTS => "att_lock_events",
    BILLING_AUDIT => "billing_audit",
    BLOCK_LOG_EVENTS => "block_log_events",
    CALENDAR_LOG => "calendar_log",
    CASE_AUDIT => "case_audit",
    CATALOGUE_LOCK_AUDIT => "catalogue_lock_audit",
    COMMENT_MODERATE_AUDIT => "comment_moderate_audit",
    COMMERCIAL_ACTIVITY => "commercial_activity",
    CORRECT_AUDIT => "correct_audit",
    CREATE_JOB_AUDIT => "create_job_audit",
    CW_LOCK_AUDIT => "cw_lock_audit",
    DECISION_WRITE_AUDIT => "decision_write_audit",
    DISCUSSION_AUDIT => "discussion_audit",
    DISPATCH_WRITE_AUDIT => "dispatch_write_audit",
    EDIT_AUDIT => "edit_audit",
    EVALUATION_AUDIT => "evaluation_audit",
    EVIDENCE_WRITE_AUDIT => "evidence_write_audit",
    EXPENSE_WRITE_AUDIT => "expense_write_audit",
    FILING_AUDIT => "filing_audit",
    FORUM_LOG_EVENTS => "forum_log_events",
    GRADING_WRITE_AUDIT => "grading_write_audit",
    HANDOFF_WRITE_AUDIT => "handoff_write_audit",
    IMPORT_AUDIT => "import_audit",
    INTEGRATION_LOCK_AUDIT => "integration_lock_audit",
    LIFECYCLE_EVENTS => "lifecycle_events",
    MARKET_WRITE_AUDIT => "market_write_audit",
    MATERIAL_EDIT_AUDIT => "material_edit_audit",
    MATERIAL_INSPECT_AUDIT => "material_inspect_audit",
    MATERIAL_PUBLISH_AUDIT => "material_publish_audit",
    MATERIAL_RESTORE_AUDIT => "material_restore_audit",
    MATERIALS_LOCK_AUDIT => "materials_lock_audit",
    PARTICIPANT_CHANGE_AUDIT => "participant_change_audit",
    PATH_ENROL_AUDIT => "path_enrol_audit",
    PATH_WRITE_AUDIT => "path_write_audit",
    PERSONAL_WRITE_EVENTS => "personal_write_events",
    PLACEMENT_AUDIT => "placement_audit",
    PRICE_AUDIT => "price_audit",
    PROGRESS_SET_AUDIT => "progress_set_audit",
    PROPOSAL_AUDIT => "proposal_audit",
    RELEASE_WRITE_AUDIT => "release_write_audit",
    ROSTER_AUDIT => "roster_audit",
    SERIES_WRITE_AUDIT => "series_write_audit",
    START_LOCK_AUDIT => "start_lock_audit",
    SWAP_WRITE_EVENTS => "swap_write_events",
    TIMED_LOCK_AUDIT => "timed_lock_audit",
    TOPICS_WRITE_LOG => "topics_write_log",
    WS_LOCK_AUDIT => "ws_lock_audit",
}

impl Journal {
    fn build(self, action: &str, key: Option<&str>, details: String) -> WithQuery {
        let mut record = Query::insert();
        record
            .into_table(("private", self.table))
            .columns(["actor_id", "action", "resource_id", "details"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(action.to_owned()),
                Expr::val(key.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ]);
        receipt(record, no_fields())
    }
    pub(crate) async fn record(
        self,
        db: &mut PgConnection,
        action: impl AsRef<str>,
        key: impl AsRef<str>,
        details: &serde_json::Value,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        self.record_optional(db, action.as_ref(), Some(key.as_ref()), details)
            .await
    }
    pub(crate) async fn record_optional(
        self,
        db: &mut PgConnection,
        action: &str,
        key: Option<&str>,
        details: &serde_json::Value,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        let (sql, args) = statement(&self.build(action, key, details.to_string()));
        sqlx::query_with(sql, args).execute(db).await
    }
}

pub(crate) fn signatures() -> impl Iterator<Item = (&'static str, &'static str)> {
    static STATEMENTS: LazyLock<Vec<(&str, String)>> = LazyLock::new(|| {
        ROUTES
            .iter()
            .map(|route| {
                let (sql, _) = statement(&route.build("", None, "{}".into()));
                (route.source, sql.0)
            })
            .collect()
    });
    STATEMENTS.iter().map(|(name, sql)| (*name, sql.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bound_values_change_for_each_installed_route() {
        assert_eq!(ROUTES.len(), signatures().count());
        for (route, (source, expected)) in ROUTES.iter().zip(signatures()) {
            let (sql, _) = statement(&route.build(
                "secret-action",
                Some("secret-id"),
                "secret-payload".into(),
            ));
            assert_eq!(source, route.source);
            assert_eq!(sql.0, expected);
            assert!(!expected.contains("secret-"));
            assert!(expected.contains(route.table));
            assert!(expected.contains("journal_actions"));
            assert!(expected.contains("journal_event"));
        }
    }
}

fn no_fields() -> Expr {
    Expr::val(None::<String>).cast_as("text[]")
}
fn receipt(mut record: sea_query::InsertStatement, fields: Expr) -> WithQuery {
    const RETURNED: [&str; 5] = ["id", "actor_id", "action", "resource_id", "created_at"];
    record.returning(Query::returning().columns(RETURNED));
    let actions = Query::select()
        .column("action")
        .from(("private", "journal_actions"))
        .take();
    let receipt = Query::select()
        .columns(RETURNED)
        .expr(fields)
        .from("recorded")
        .and_where(Expr::col("action").in_subquery(actions))
        .take();
    let mut event = Query::insert();
    event
        .into_table(("private", "journal_event"))
        .columns(RETURNED.into_iter().chain(["changed_fields"]))
        .select_from_checked(receipt)
        .on_conflict(OnConflict::new().do_nothing().to_owned());
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(record);
    let mut logged = CommonTableExpression::new();
    logged.table_name("receipt").query(event);
    let mut command = WithQuery::new();
    command.cte(recorded).cte(logged).query(
        Query::select()
            .expr(Expr::val(1_i32))
            .from("recorded")
            .take(),
    );
    command
}

fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}
fn bound(value: &str) -> Expr {
    Expr::val(value.to_owned())
}
fn id(value: &str) -> Expr {
    bound(value).cast_as("text").cast_as("uuid")
}
fn payload(value: &str) -> Expr {
    bound(value).cast_as("text").cast_as("jsonb")
}
fn fixed(value: &'static str) -> Expr {
    Expr::Constant(value.into())
}
fn array(values: &[String]) -> Expr {
    Func::cust("unnest")
        .arg(Expr::val(values.to_vec()).cast_as("text[]"))
        .into()
}

fn insert(
    table: &'static str,
    values: impl IntoIterator<Item = (&'static str, Expr)>,
) -> sea_query::InsertStatement {
    let (columns, values): (Vec<_>, Vec<_>) = values.into_iter().unzip();
    let mut write = Query::insert();
    write
        .into_table(("private", table))
        .columns(columns)
        .values_panic(values);
    write
}
fn project(table: &'static str, select: sea_query::SelectStatement) -> sea_query::InsertStatement {
    let mut write = Query::insert();
    write
        .into_table(("private", table))
        .columns(["actor_id", "action", "resource_id", "details"])
        .select_from_checked(select);
    write
}
// Each producer has an exact argument list, fixed source and action policy.
// The offline reader signs the same builder with placeholder arguments.
macro_rules! producers {
    ($($name:ident($($arg:ident:$ty:ty),*) => $source:literal, |$table:ident| $body:expr, $fields:expr;)+) => {
        $(pub(crate) async fn $name(db:&mut PgConnection,$($arg:$ty),*)->Result<sqlx::postgres::PgQueryResult,sqlx::Error>{
            let $table=concat!("journal_",$source);
            let (sql,args)=statement(&receipt($body,$fields));
            sqlx::query_with(sql,args).execute(db).await
        })+
        pub(crate) fn producer_signatures()->impl Iterator<Item=(&'static str,&'static str)>{
            static SIGNED:LazyLock<Vec<(&str,String)>>=LazyLock::new(||vec![$({
                $(let $arg:$ty=Default::default();)*
                let $table=concat!("journal_",$source);
                ($source,statement(&receipt($body,$fields)).0.0)
            },)+]);
            SIGNED.iter().map(|(name,sql)|(*name,sql.as_str()))
        }
    }
}
producers! {
    staff_clock_audit(action:&str,key:&str) => "staff_clock_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    academy_activation_audit(user:&str,action:&str,key:&str,details:&str) => "academy_activation_audit", |table| insert(table,[("actor_id",id(user)),("action",bound(action)),("resource_id",id(key)),("details",payload(details))]), no_fields();
    academy_brand_mutate_audit(user:&str,action:&str,key:Option<&str>,details:&str,fields:Option<Vec<&str>>) => "academy_brand_mutate_audit", |table| insert(table,[("actor_id",id(user)),("action",bound(action)),("resource_id",Expr::val(key.map(str::to_owned)).cast_as("text").cast_as("uuid")),("details",payload(details))]), Expr::val(fields.map(|values|values.into_iter().map(str::to_owned).collect::<Vec<_>>())).cast_as("text[]");
    academy_chat_open_audit(key:&str,details:&str) => "academy_chat_open_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.chat.opened")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    academy_course_lock_audit(user:&str,action:&str,key:&str,details:&str) => "academy_course_lock_audit", |table| insert(table,[("actor_id",id(user)),("action",bound(action)),("resource_id",id(key)),("details",payload(details))]), no_fields();
    academy_create_audit(user:&str,key:&str) => "academy_create_audit", |table| insert(table,[("actor_id",id(user)),("action",fixed("academy.organisation.created")),("resource_id",id(key)),("details",payload("{}"))]), no_fields();
    academy_customer_mutate_audit(key:&str) => "academy_customer_mutate_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("academy.white_label.changed")),("resource_id",id(key)),("details",payload("{}"))]), no_fields();
    academy_manage_audit(user:&str,action:&str,key:&str,details:&str) => "academy_manage_audit", |table| insert(table,[("actor_id",id(user)),("action",bound(action)),("resource_id",id(key)),("details",payload(details))]), no_fields();
    academy_role_audit(user:&str,key:&str,details:&str) => "academy_role_audit", |table| insert(table,[("actor_id",id(user)),("action",fixed("academy.account.role_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    academy_staff_audit(action:&str,details:&str) => "academy_staff_audit", |table| project(table,Query::select().column("actor_id").expr(bound(action)).column("claim_id").expr(payload(details)).from(("private","academy_staff_target")).take()), no_fields();
    account_write_audit(action:&str,details:&str) => "account_write_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",actor()),("details",payload(details))]), no_fields();
    allocate_audit(key:&str,details:&str) => "allocate_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("assignment.manually_confirmed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    appeal_write_audit(key:&str,details:&str) => "appeal_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("assignment.removal_appeal_reviewed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    archive_write_audit(keys:&[String],events:&[String]) => "archive_write_audit", |table| project(table,Query::select().expr(actor()).expr(fixed("course.visibility.changed")).expr(array(keys).cast_as("uuid")).expr(array(events).cast_as("jsonb")).take()), no_fields();
    archives_write_audit(action:&str,key:&str) => "archives_write_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key)),("details",payload("{}"))]), no_fields();
    assess_lock_audit_course_question_bank_save(keys:&[String],details:&str) => "assess_lock_audit", |table| project(table,Query::select().expr(actor()).expr(fixed("course.question_bank.save")).expr(array(keys).cast_as("uuid")).expr(payload(details)).take()), no_fields();
    assist_lock_audit(action:&str,key:&str) => "assist_lock_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    att_lock_events_course_preparation_sessions_confirmed(key:&str) => "att_lock_events", |table| insert(table,[("actor_id",actor()),("action",fixed("course.preparation.sessions_confirmed")),("resource_id",id(key))]), no_fields();
    billing_label_audit(key:&str) => "billing_label_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("invoice.labels_changed")),("resource_id",id(key))]), no_fields();
    branding_edit_audit(action:&str,details:&str) => "branding_edit_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("details",payload(details))]), no_fields();
    comment_add_audit(key:&str) => "comment_add_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("comment.created")),("resource_id",id(key))]), no_fields();
    comment_edit_audit(key:&str) => "comment_edit_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("comment.edited")),("resource_id",id(key))]), no_fields();
    commission_audit(key:&str) => "commission_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("job.commission_configured")),("resource_id",id(key)),("details",payload("{}"))]), no_fields();
    consent_audit(action:&str,key:&str) => "consent_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    contract_audit(key:&str,details:&str) => "contract_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("contract.executed_version_registered")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    creator_copy_audit(key:&str,details:&str) => "creator_copy_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.template.duplicated")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    cw_lock_audit_brief(action:&str,key:&str) => "cw_lock_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    duplicate_events(key:&str,details:&str) => "duplicate_events", |table| insert(table,[("actor_id",actor()),("action",fixed("course.run.duplicated")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    enrol_write_audit(key:&str,details:&str) => "enrol_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.enrolment.changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    exam_lock_audit(key:&str,details:&str) => "exam_lock_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.exam_requirement_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    forum_log_events_forum_report_reviewed(key:&str) => "forum_log_events", |table| insert(table,[("actor_id",actor()),("action",fixed("forum.report_reviewed")),("resource_id",id(key))]), no_fields();
    framework_audit(key:&str,details:&str) => "framework_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("organisation.contract_reviewed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    handoff_close_events(key:&str,details:&str) => "handoff_close_events", |table| insert(table,[("actor_id",actor()),("action",fixed("replacement.superseded_by_directed_handover")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    history_write_audit(action:&str,key:&str) => "history_write_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key)),("details",payload("{}"))]), no_fields();
    intake_write_audit(action:&str,key:&str) => "intake_write_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    invite_audit_company_participant_invitation_reserved(key:&str,details:&str) => "invite_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("company.participant_invitation_reserved")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    invite_audit_invitation_reserved(key:&str,details:&str) => "invite_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("invitation.reserved")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    mail_retry_audit(key:&str) => "mail_retry_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("mail.course_delivery_requeued")),("resource_id",id(key))]), no_fields();
    market_write_audit_job_matching_requirements_changed(key:&str,details:&str) => "market_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("job.matching_requirements_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    messaging_write_retention_log(key:Option<&str>,details:&str) => "messaging_write_retention_log", |table| insert(table,[("actor_id",actor()),("action",fixed("chat.retention.updated")),("resource_id",Expr::val(key.map(str::to_owned)).cast_as("text").cast_as("uuid")),("details",payload(details))]), no_fields();
    messaging_write_settings_log(key:&str,details:&str) => "messaging_write_settings_log", |table| insert(table,[("actor_id",actor()),("action",fixed("chat.settings_updated")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    order_import_audit(key:&str,details:&str) => "order_import_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.json.company_imported")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    organisation_create_audit(key:&str) => "organisation_create_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("organisation.saved")),("resource_id",id(key)),("details",fixed("{\"created\":true}").cast_as("jsonb"))]), no_fields();
    organisation_platform_write_audit(details:&str) => "organisation_platform_write_audit", |table| project(table,Query::select().column("id").expr(fixed("platform.lms_changed")).column("installation_id").expr(payload(details)).from(("private","organisation_action_actor")).take()), no_fields();
    organisation_retained_audit(key:&str,details:&str) => "organisation_retained_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("company.premium_retained_data_viewed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    participant_assign_audit(key:&str,details:&str) => "participant_assign_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.enrolment.changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    participant_class_audit(key:&str,details:&str) => "participant_class_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("company.participant_class_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    participant_edit_audit(user:&str,key:&str,details:&str) => "participant_edit_audit", |table| insert(table,[("actor_id",id(user)),("action",fixed("company.participant_reference_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    participant_profile_audit(key:&str,details:&str) => "participant_profile_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("account.profile_updated")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    path_skill_audit(key:&str,details:&str) => "path_skill_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("competency.framework_archive_changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    placement_write_audit(key:&str,details:&str) => "placement_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.class.changed")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    plan_cat_audit(key:&str,details:&str) => "plan_cat_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.json.imported")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    plan_cat_files_audit(key:&str,details:&str) => "plan_cat_files_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.resource_share")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    plan_cat_record_audit(key:&str,details:&str) => "plan_cat_record_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course.json.staffing_recorded")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    planner_write_audit(action:&str,key:&str) => "planner_write_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    price_audit_compensation_policy_changed(details:&str) => "price_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("compensation.policy_changed")),("details",payload(details))]), no_fields();
    price_audit_finance_internal_course_price_saved(keys:&[String]) => "price_audit", |table| project(table,Query::select().expr(actor()).expr(fixed("finance.internal_course_price_saved")).expr(array(keys).cast_as("uuid")).expr(payload("{}")).take()), no_fields();
    profiles_write_audit() => "profiles_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("profile.details.saved")),("resource_id",actor())]), no_fields();
    pwa_publish_audit(user:&str,action:&str,details:&str) => "pwa_publish_audit", |table| insert(table,[("actor_id",id(user)),("action",bound(action)),("details",payload(details))]), no_fields();
    receivable_audit(action:&str,key:&str) => "receivable_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    register_write_audit(key:&str,details:&str) => "register_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("accounting.export_created")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    request_write_audit_client_request_submitted(key:&str) => "request_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("client.request_submitted")),("resource_id",id(key))]), no_fields();
    request_write_audit_client_request_cancelled(key:&str) => "request_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("client.request_cancelled")),("resource_id",id(key))]), no_fields();
    request_write_audit_client_request_published(key:&str) => "request_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("client.request_published")),("resource_id",id(key))]), no_fields();
    reservation_contract_delegate_audit(details:&str) => "reservation_contract_delegate_audit", |table| project(table,Query::select().expr(actor()).expr(fixed("document.contract_uploaded_on_behalf")).column("document_id").expr(payload(details)).from(("private","reservation_scope")).and_where(Expr::col("new_version").is_not_null()).take()), no_fields();
    reservation_write_audit(key:&str,details:&str) => "reservation_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("document.quarantined")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    skill_write_audit(key:&str,details:&str) => "skill_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("qualification.attested")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    staff_accounts_audit(key:&str,action:&str,details:&str) => "staff_accounts_audit", |table| insert(table,[("actor_id",actor()),("resource_id",id(key)),("action",bound(action)),("details",payload(details))]), no_fields();
    submission_write_audit(key:&str,details:&str) => "submission_write_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("invoice.submitted")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    timed_lock_audit_brief(action:&str,key:&str) => "timed_lock_audit", |table| insert(table,[("actor_id",actor()),("action",bound(action)),("resource_id",id(key))]), no_fields();
    upload_review_audit(key:&str) => "upload_review_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("course_submissions.review_accessed")),("resource_id",id(key))]), no_fields();
    wiki_author_audit(key:&str,details:&str) => "wiki_author_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("wiki.revision_saved")),("resource_id",id(key)),("details",payload(details))]), no_fields();
    workflow_comment_audit(key:&str) => "workflow_comment_audit", |table| insert(table,[("actor_id",actor()),("action",fixed("comment.withdrawn")),("resource_id",id(key))]), no_fields();
}

#[cfg(test)]
#[test]
fn signed_routes_pin_the_source_and_restrict_changed_fields() {
    let mut distinct = std::collections::HashSet::new();
    for (name, sql) in signatures().chain(producer_signatures()) {
        assert!(distinct.insert(sql));
        assert!(sql.contains(&format!("\"journal_{name}\"")));
        assert!(sql.contains("journal_actions") && sql.contains("journal_event"));
    }
    assert_eq!(distinct.len(), 122);
}
