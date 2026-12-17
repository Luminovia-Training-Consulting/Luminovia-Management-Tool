//! Closed, request-scoped read projections. Each method fixes its view,
//! field order, casts, lock and row bound. Callers supply the connection and optional lookup keys.
//! Keep the column order stable for positional decoders.
use super::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sea_query_sqlx::SqlxValues;
use sqlx::{Decode, Error, FromRow, PgConnection, Postgres, Type, postgres::PgRow};
use sqlx::{SqlSafeStr, SqlStr};
use std::sync::LazyLock;
#[derive(Clone)]
pub(super) struct Projection(SqlStr, SqlxValues);

impl Projection {
    pub(super) fn sql(&self) -> &str {
        self.0.as_str()
    }

    pub(super) fn row_stream(
        self,
        db: &mut PgConnection,
    ) -> futures_core::stream::BoxStream<'_, Result<PgRow, Error>> {
        let Projection(sql, args) = self;
        sqlx::query_with(sql, args).fetch(db)
    }

    pub(super) async fn record_all<T: Send + Unpin + for<'r> FromRow<'r, PgRow>>(
        self,
        db: &mut PgConnection,
    ) -> Result<Vec<T>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_as_with(sql, args).fetch_all(db).await
    }
    pub(super) async fn record_one<T: Send + Unpin + for<'r> FromRow<'r, PgRow>>(
        self,
        db: &mut PgConnection,
    ) -> Result<T, Error> {
        let Projection(sql, args) = self;
        sqlx::query_as_with(sql, args).fetch_one(db).await
    }
    pub(super) async fn record_optional<T: Send + Unpin + for<'r> FromRow<'r, PgRow>>(
        self,
        db: &mut PgConnection,
    ) -> Result<Option<T>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_as_with(sql, args).fetch_optional(db).await
    }
    pub(super) async fn row_all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_with(sql, args).fetch_all(db).await
    }
    pub(super) async fn row_one(self, db: &mut PgConnection) -> Result<PgRow, Error> {
        let Projection(sql, args) = self;
        sqlx::query_with(sql, args).fetch_one(db).await
    }
    pub(super) async fn row_optional(self, db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_with(sql, args).fetch_optional(db).await
    }
    pub(super) async fn scalar_all<
        T: Send + Unpin + for<'r> Decode<'r, Postgres> + Type<Postgres>,
    >(
        self,
        db: &mut PgConnection,
    ) -> Result<Vec<T>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_scalar_with(sql, args).fetch_all(db).await
    }
    pub(super) async fn scalar_one<
        T: Send + Unpin + for<'r> Decode<'r, Postgres> + Type<Postgres>,
    >(
        self,
        db: &mut PgConnection,
    ) -> Result<T, Error> {
        let Projection(sql, args) = self;
        sqlx::query_scalar_with(sql, args).fetch_one(db).await
    }
    pub(super) async fn scalar_optional<
        T: Send + Unpin + for<'r> Decode<'r, Postgres> + Type<Postgres>,
    >(
        self,
        db: &mut PgConnection,
    ) -> Result<Option<T>, Error> {
        let Projection(sql, args) = self;
        sqlx::query_scalar_with(sql, args).fetch_optional(db).await
    }
}

// Build each fixed projection once. Only immutable SQLx text and fixed row
// limits are cached. Database rows, sessions and tenant context never are.
#[derive(Clone, Copy)]
enum Field {
    Col(&'static str),
    Text(&'static str),
    Int(&'static str),
    Big(&'static str),
    Named(&'static str, &'static str),
    NamedText(&'static str, &'static str),
    Null(&'static str, bool, Option<&'static str>),
}
use Field::*;
fn build(
    view: &'static str,
    fields: &[Field],
    order: &[(&'static str, Order)],
    limit: Option<u64>,
    lock: Option<LockType>,
    filter: Option<Expr>,
) -> Projection {
    let mut q = Query::select();
    for &field in fields {
        let (expr, alias) = match field {
            Col(key) => (Expr::col(key), None),
            Text(key) => (Expr::col(key).cast_as("text"), Some(key)),
            Int(key) => (Expr::col(key).cast_as("int"), Some(key)),
            Big(key) => (Expr::col(key).cast_as("bigint"), Some(key)),
            Named(key, name) => (Expr::col(key), Some(name)),
            NamedText(key, name) => (Expr::col(key).cast_as("text"), Some(name)),
            Null(key, negate, name) => (
                if negate {
                    Expr::col(key).is_not_null()
                } else {
                    Expr::col(key).is_null()
                },
                name,
            ),
        };
        if let Some(name) = alias {
            q.expr_as(expr, name);
        } else {
            q.expr(expr);
        }
    }
    q.from(("private", view));
    if let Some(filter) = filter {
        q.and_where(filter);
    }
    for (key, dir) in order {
        q.order_by(*key, dir.clone());
    }
    if let Some(bound) = limit {
        q.limit(bound);
    }
    if let Some(mode) = lock {
        q.lock(mode);
    }
    let (sql, args) = statement(&q);
    Projection(sql.into_sql_str(), args)
}
/// The export reader checks the exact statement SQLx sends, including the
/// bound LIMIT. Keep it tied to the same typed projection as the caller.
pub fn placement_facts_signature() -> &'static str {
    static EXPORT: LazyLock<Projection> = LazyLock::new(placement_statement_facts);
    EXPORT.sql()
}

/// Only the exact projection used by the Rust quiz scorer can read answer keys.
pub fn workspace_scoring_signature() -> &'static str {
    static SCORING: LazyLock<Projection> = LazyLock::new(ws_scoring);
    SCORING.sql()
}

#[test]
fn quiz_pin_tracks_the_private_projection() {
    let scoring = ws_scoring();
    assert_eq!(workspace_scoring_signature(), scoring.sql());
    assert!(scoring.1.0.0.is_empty());
}

#[test]
fn export_pin_tracks_the_bound_projection() {
    let query = placement_statement_facts();
    assert_eq!(placement_facts_signature(), query.sql());
    assert!(query.sql().ends_with("LIMIT $1"));
    assert_eq!(query.1.0.0.len(), 1);
}

const ROW_BOUND: u64 = super::MAX_PAYMENTS as u64 + 1;
macro_rules! projections {
    ($(
        $name:ident => $table:literal [$($field:expr),+]
        $(order [$($key:literal : $dir:ident),+])?
        $(limit $bound:tt)? $(lock $mode:ident)?;
    )+) => {
        $(
            pub(super) fn $name() -> Projection {
                static QUERY: LazyLock<Projection> = LazyLock::new(|| build(
                    $table, &[$($field),+], &[$($(($key, Order::$dir)),+)?],
                    None$(.or(Some($bound)))?, None$(.or(Some(LockType::$mode)))?,None,
                ));
                QUERY.clone()
            }
        )+
        #[test]
        fn registered_projections_bind_only_fixed_bounds() {
            $(
                let result = $name();
                let bound: Option<u64> = None$(.or(Some($bound)))?;
                assert_eq!(result.1.0.0.len(), usize::from(bound.is_some()), "{}", stringify!($name));
            )+
        }
    };
}

projections! {
    calendar_slots_bounded => "calendar_slots" [Text("id"), Text("starts_at"), Text("ends_at")] limit ROW_BOUND;
    control_exceptions_bounded => "control_exceptions" [Text("request_id"), Col("title"), Col("display_name")] order ["approved_at": Asc, "id": Asc] limit ROW_BOUND;
    copy_offers_bounded => "copy_offers" [Text("id"), Col("title"), Col("currency")] order ["created_at": Desc, "id": Asc] limit ROW_BOUND;
    copy_tasks_bounded => "copy_tasks" [Col("label"), Col("client_visible")] order ["id": Asc] limit ROW_BOUND;
    coursework_rounds_bounded => "coursework_rounds" [Col("round_number"), Col("prompt"), Col("stage")] order ["round_number": Desc] limit ROW_BOUND;
    dashboard_memberships_bounded => "dashboard_memberships" [Text("organisation_id")] limit ROW_BOUND;
    messaging_companies_bounded => "messaging_companies" [Text("id"), Text("company_id"), Col("name")] limit ROW_BOUND;
    messaging_courses_bounded => "messaging_courses" [Text("id"), Text("job_id"), Col("job_title"),
        Col("customer_name"), Text("run_id"), Col("course_title"), Text("company_id"), Col("company_name")] limit ROW_BOUND;
    participant_roster_bounded => "participant_roster" [Text("id"), Text("luminovia_user_id"),
        Col("display_name"), Text("joined_at"), Col("version"), Col("company_reference"), Text("class_id"),
        Col("class_name")] order ["display_name": Asc, "luminovia_user_id": Asc] limit ROW_BOUND;
    people_instructor_scores_bounded => "people_instructor_scores" [Text("id"), Col("display_name"),
        Int("score")] order ["display_name": Asc, "id": Asc] limit ROW_BOUND;
    profiles_course_topics_bounded => "profiles_course_topics" [Text("template_id"), Text("id")] limit ROW_BOUND;
    profiles_courses_bounded => "profiles_courses" [Text("id"), Text("template_id"), Col("title"),
        Col("time_zone"), Text("starts_at"), Text("ends_at"), Col("can_open")] limit ROW_BOUND;
    profiles_delivery_bounded => "profiles_delivery" [Text("starts_at"), Text("ends_at"), Int("break_minutes")] limit ROW_BOUND;
    profiles_topics_bounded => "profiles_topics" [Text("id"), Col("label_de"), Col("label_en"), Text("kind"),
        Col("verified"), Text("valid_until")] order ["id": Asc] limit ROW_BOUND;
    receivable_notes_bounded => "receivable_notes" [Text("amount")] limit ROW_BOUND;
    review_dates_bounded => "review_dates" [Text("course_run_id"), Text("ends_at")] limit ROW_BOUND;
    spend_claims_bounded => "spend_claims" [Text("organisation_id"), Col("currency"), Text("job_id"),
        Text("gross_total_amount"), Text("teacher"), Col("display_name")] limit ROW_BOUND;
    spend_companies_bounded => "spend_companies" [Text("id"), Col("name")] order ["name": Asc, "id": Asc] limit ROW_BOUND;
    staff_finance_subjects_bounded => "staff_finance_subjects" [Text("id"), Col("display_name")] limit ROW_BOUND;
    account_contacts => "account_contacts" [Col("phone"), Col("email"), Col("version"), Col("phone_visible"),
        Col("email_visible"), Col("staff")];
    account_dashboard => "account_dashboard" [Col("widget_order"), Col("hidden_widgets"), Col("version")];
    account_personal => "account_personal" [Col("locale"), Col("theme"), Col("sidebar_collapsed"),
        Col("version")];
    account_write_actor => "account_write_actor" [Text("id")] lock Update;
    activation_profile => "activation_profile" [Col("active")] lock Update;
    allocate_runs => "allocate_runs" [Text("id")] lock NoKeyUpdate;
    allocation_contracts => "allocation_contracts" [Text("id"), Text("parent_contract_id"),
        Named("version","contract_version"), Col("status"), Text("effective_from"), Text("expires_at"),
        Null("revoked_at",true,Some("revoked"))] limit 50001;
    allocation_person => "allocation_person" [Col("senior"), Col("teacher"), Col("admin"), Col("mode"),
        Text("percent"), Text("daily_rate"), Col("currency"), Col("compensation_version"), Col("exempt"),
        Col("cv")];
    allocation_position => "allocation_position" [Col("own")] limit 50001;
    allocation_slots => "allocation_slots" [Text("id"), Text("starts_at"), Text("ends_at"), Col("mode"),
        Col("overrides_enabled"), Col("override_mode")] limit 50001;
    amend_agreements => "amend_agreements" [Text("id"), Text("parent_contract_id"),
        Named("version","contract_version"), Text("effective_from"), Text("expires_at"), Col("status"),
        Null("revoked_at",true,Some("revoked"))] limit 50001;
    amend_company => "amend_company" [Text("id")] lock Share;
    api_account => "api_account" [Col("active"), Col("verified"), Col("deleted_at"), Col("banned_until"),
        Col("pending"), Col("planner"), Col("admin"), Col("mode"), Col("scopes"), Col("enrolled")];
    archive_write_company => "archive_write_company" [Text("id")] order ["id": Asc] lock Share;
    archive_write_offers => "archive_write_offers" [Text("status")] order ["id": Asc] lock Update;
    archives_owned => "archives_owned" [Text("id"), Col("source"), Text("source_exported_at"),
        Text("request_id"), Col("fingerprint")] order ["id": Asc];
    archives_quota => "archives_quota" [Int("byte_count"), Col("same_room"), Text("request_id")];
    archives_room => "archives_room" [Text("actor"), Text("installation_id"), Text("kind"), Col("title"),
        Col("peer_title"), Col("job_title"), Int("hours")];
    assessment_clock => "assessment_clock" [Text("starts_at"), Text("ends_at"), Col("required"),
        Null("published_at",true,None)];
    assignment_snapshot_claim => "assignment_snapshot_claim" [Text("course_run_id")];
    assist_actor => "assist_actor" [Col("support"), Col("announcements")];
    att_lock_actor => "att_lock_actor" [Text("id"), Col("display_name")] lock Share;
    att_ready_settings => "att_ready_settings" [Col("version")] lock Update;
    att_session => "att_session" [Text("id"), Text("starts_at"), Text("ends_at"), Col("time_zone")];
    att_session_by_edition => "att_session" [Text("edition"), Col("manager")];
    att_session_by_starts_at => "att_session" [Text("starts_at"), Text("ends_at")];
    att_sign_scope => "att_sign_scope" [Text("course_run_id"), Text("organisation_id"), Text("starts_at"),
        Text("ends_at"), Col("time_zone"), Col("blocked")];
    att_write_mark => "att_write_mark" [Text("session_id"), Text("user_id"), Col("state"), Col("minutes"),
        Col("version"), Text("updated_at"), Col("register_status"), Text("arrival_at"), Text("departure_at"),
        Col("staff_note")] lock Update;
    authoring_offer => "authoring_offer" [Text("course_run_id"),Col("status"),Col("company_internal"),
        Col("title"),Col("description"),Col("terms"),Col("amount"),Col("total_amount"),Col("rate_unit"),
        Col("currency"),Col("urgent"),Col("creation_origin"),Col("assigned"),Col("template_description"),
        Col("syllabus"),Col("building"),Col("claimed"),Col("detached"),Col("bound"),Col("same_job"),
        Col("authorized_publication"),Col("provisional"),Col("reviewed_title"),Col("reviewed_description"),
        Col("reviewed_terms"),Col("reviewed_fee")];
    authoring_staff => "authoring_staff" [Col("direct"), Col("roster")];
    authoring_template => "authoring_template" [Col("linked")];
    billing_upload_status => "billing_upload_status" [Text("id"), Col("scope"), Col("kind"), Text("owner_id"),
        Text("uploaded_by"), Text("room_id"), Text("job_id"), Col("original_name"), Col("mime_type"),
        Big("size_bytes"), Text("status"), Text("version_id"), Text("created_at"), Col("expected_sha256")];
    billing_worker_scope => "billing_worker_scope" [Text("owner_id")];
    block_actor => "block_actor" [Text("id"), Col("manager"), Col("teacher")];
    block_edit_templates => "block_edit_templates" [Text("id"), Col("title")] lock Update;
    branding_admin => "branding_admin" [Text("installation_id")];
    branding_installation => "branding_installation" [Text("edition")];
    calendar_actor => "calendar_actor" [Col("offers")];
    calendar_actor_by_manager => "calendar_actor" [Col("manager"), Col("internal"), Col("active")];
    calendar_actor_by_manager_list => "calendar_actor" [Col("manager")];
    case_actor => "case_actor" [Col("lecturer"), Col("finance")];
    catalogue_actor => "catalogue_actor" [Text("id"), Col("admin"), Col("management"), Col("owner"), Col("jobs"),
        Col("lms"), Col("users"), Col("roles"), Col("verify"), Col("companies"), Col("courses")];
    catalogue_company => "catalogue_company" [Col("name"), Col("country"), Col("time_zone"), Col("industry"),
        Col("city"), Col("tags"), Null("archived_at",true,Some("archived")), Col("private_notes")];
    catalogue_course_offers => "catalogue_course_offers" [Text("id")] order ["id": Asc] limit 2;
    catalogue_licence => "catalogue_licence" [Col("enabled"), Col("activation"), Col("self_service"),
        Col("version"), Col("staff")];
    catalogue_lock_profile => "catalogue_lock_profile" [Text("id")] lock NoKeyUpdate;
    catalogue_org_company => "catalogue_org_company" [Text("archived_at")];
    catalogue_people => "catalogue_people" [Col("display_name"), Col("locale"), Col("time_zone"), Col("active")];
    catalogue_roles => "catalogue_roles" [Text("role")];
    catalogue_runs => "catalogue_runs" [Text("template_id"), Text("organisation_id"), Col("time_zone"),
        Col("delivery_type"), Col("teaching_language")];
    catalogue_topics => "catalogue_topics" [Text("topic_id"), Col("verified")] order ["topic_id": Asc] limit 50001;
    catalogue_visibility => "catalogue_visibility" [Col("default_hours"), Col("mode"), Col("lead_hours"),
        Col("revision")];
    chat_effect_message => "chat_effect_message" [Col("content_version"), Col("course")];
    chat_write_delete_row => "chat_write_delete_row" [Text("room_id"), Col("body"), Col("content_version"),
        Null("deleted_at",true,Some("deleted"))] lock Update;
    chat_write_edit_row => "chat_write_edit_row" [Text("sender_id")];
    chat_write_edit_row_by_room_id => "chat_write_edit_row" [Text("room_id"), Col("body"),
        Col("content_version"), Text("edited_at"), Null("document_id",true,Some("attached")),
        Null("deleted_at",true,Some("deleted")), Text("created_at")] lock Update;
    chat_write_edit_times => "chat_write_edit_times" [Text("created_at")] order ["created_at": Desc] limit 30;
    chat_write_lock_roles => "chat_write_lock_roles" [Col("user_id"), Col("role")] order ["user_id": Asc, "role": Asc] lock Share;
    chat_write_mention_facts => "chat_write_mention_facts" [Col("eligible")] limit 21;
    chat_write_mention_receipt => "chat_write_mention_receipt" [Text("payload"), Text("result")];
    chat_write_message_receipt => "chat_write_message_receipt" [Text("id"), Text("room_id"), Col("request_hash")];
    chat_write_reply_receipt => "chat_write_reply_receipt" [Text("payload"), Text("reply_id")];
    chat_write_room_scope => "chat_write_room_scope" [Text("actor_id")];
    ciw_identity => "ciw_identity" [Text("edition")] lock Share;
    ciw_prior => "ciw_prior" [Text("status")] lock Update;
    ciw_target => "ciw_target" [Text("course"), Text("user_id"), Text("issued_by")];
    claim_rule_locked_job => "claim_rule_locked_job" [Col("id")] lock Update;
    claim_rule_windows => "claim_rule_windows" [
        Col("occupied"), Col("rejected"), Col("blocked"), Col("accepted"),
        Col("internal_course"), Col("own_lecturers_only"), Col("direct_staffing"), Col("roster"),
        Col("status"), Col("state"), Col("audience"), Text("selection_ends_at"),
        Col("invited"), Col("training"), Col("authorized_publication"), Col("provisional"),
        Text("claim_deadline"), Col("qualification"), Col("self_teacher"), Col("manager"),
        Col("approved"), Col("commissioned"), Text("starts_at"), Text("prior_end")
    ];
    comment_actor_receipt => "comment_actor_receipt" [Text("id"), Text("job_id"), Text("template_id"),
        Col("body"), Col("version")];
    comment_teaching_outline => "comment_teaching_outline" [Text("version_id"), Col("name"), Col("mime_type"),
        Col("size_bytes"), Col("sha256")];
    comment_teaching_write_exam => "comment_teaching_write_exam" [Col("version")] lock Share;
    comment_teaching_write_preparation => "comment_teaching_write_preparation" [Col("exam_version")] lock Update;
    commercial_scope => "commercial_scope" [Col("manage"), Col("finance"), Col("lecturer")];
    commercial_scope_by_manage => "commercial_scope" [Col("manage"), Col("records")];
    consent_managers => "consent_managers" [Text("id")] limit 50001;
    consent_requests => "consent_requests" [Text("lecturer_id")] order ["lecturer_id": Asc] limit 21;
    contract_staff => "contract_staff" [Col("allowed")];
    control_actor => "control_actor" [Col("time_zone"), Col("jobs"), Col("courses"), Col("contracts"),
        Col("qualifications"), Col("exceptions")];
    copy_source => "copy_source" [Text("organisation_id"), Text("template_id"), Col("time_zone"),
        Col("teaching_language"), Col("delivery_type"), Text("defaults"), Col("overrides_enabled"),
        Text("contact")];
    copy_template => "copy_template" [Text("id"), Col("title"), Col("description"), Text("created_at"),
        Col("syllabus"), Col("prerequisites"), Text("archived_at"), Text("building_block_id"),
        Text("building_block_source_id"), Text("owner_organisation_id"), Col("exam_required")];
    correct_claims => "correct_claims" [Text("id"), Text("lecturer_id")];
    correct_jobs => "correct_jobs" [Col("lifecycle_version")] lock Update;
    correct_jobs_by_lifecycle_version => "correct_jobs" [Col("lifecycle_version")];
    correct_jobs_by_lifecycle_version_list => "correct_jobs" [Col("lifecycle_version"), Col("terms_version")];
    correct_offer_links => "correct_offer_links" [Col("id")] order ["id": Asc] limit 61 lock Update;
    correct_readiness => "correct_readiness" [Col("version"), Col("meeting_url")] lock Update;
    correct_runs => "correct_runs" [Text("id")] lock Update;
    correction_source => "correction_source" [Text("id"), Text("course_run_id"), Col("status"), Col("title"),
        Col("description"), Col("time_zone"), Col("delivery_type"), Col("location"), Col("lifecycle_version"),
        Col("terms_version"), Col("terms"), Col("requires_contract"), Text("claim_deadline"), Int("capacity"),
        Col("company_internal"), Col("owned"), Text("amount"), Text("total_amount"), Col("currency"),
        Col("rate_unit"), Col("gross"), Col("finance"), Col("management"), Col("price_own"), Col("commissioned"),
        Text("gross_amount"), Text("gross_total_amount"), Text("platform_percent_override"),
        Text("platform_share_per_teaching_day"), Col("structured"), Col("sibling"), Col("history")];
    correction_topics => "correction_topics" [Text("topic_id")] order ["topic_id": Asc] limit 50001;
    course_hook_source => "course_hook_source" [Text("course_id"), Col("internal"), Col("standard_only"),
        Col("installed_release"), Col("enabled"), Col("activation"), Col("webhook_access_epoch"), Col("version"),
        Col("audience"), Col("clean"), Col("required")];
    coursework_actor => "coursework_actor" [Text("actor"), Col("staff"), Col("manager"), Col("client"),
        Col("learner"), Col("editor"), Col("status"), Col("intake"), Col("writable")];
    coursework_entries => "coursework_entries" [Text("id"), Col("body"), Col("revision"), Col("approved"),
        Text("attachment_version"), Col("mime_type")] order ["id": Asc] limit 60;
    coursework_entries_by_body => "coursework_entries" [Col("body"), Col("revision"), Col("approved"),
        Text("attachment_version"), Col("mime_type")];
    coursework_incoming => "coursework_incoming" [Col("feedback"), Text("scores"), Col("dispute"),
        Col("resolution")];
    coursework_members => "coursework_members" [Text("team_id"), Text("user_id")] order ["user_id": Asc] limit 1001;
    coursework_moderation => "coursework_moderation" [Text("id"), Col("approved"), Col("feedback"),
        Text("scores"), Col("dispute"), Col("resolution")] order ["id": Asc] limit 60;
    coursework_outgoing => "coursework_outgoing" [Col("body"), Col("feedback"), Text("scores"),
        Text("attachment_version"), Col("mime_type")];
    coursework_teams => "coursework_teams" [Text("id"), Col("title"), Text("due_at"), Col("version"),
        Int("max_attempts"), Text("rubric"), Col("locked")] order ["title": Asc, "id": Asc] limit 50;
    coursework_teams_by_id => "coursework_teams" [Text("id"), Col("version"), Col("locked"), Int("max_attempts"),
        Text("rubric")] limit 51;
    creator_actor => "creator_actor" [Col("manager"), Col("internal"), Col("enquiries")];
    cw_remove_uploader => "cw_remove_uploader" [Text("uploaded_by")];
    dashboard_memberships => "dashboard_memberships" [Col("organisation_id")] limit 1;
    decision_write_invoices => "decision_write_invoices" [Col("id")] order ["id": Asc] limit 50001 lock Update;
    decision_write_items => "decision_write_items" [Col("decision")] lock Update;
    deletion_block_label => "deletion_block_label" [Col("title")];
    deletion_company_jobs => "deletion_company_jobs" [Text("id"), Col("title"), Text("organisation_id"),
        Col("organisation_name")] order ["created_at": Desc, "id": Asc] limit 500;
    deletion_index_actor => "deletion_index_actor" [Col("manager"), Col("roles"), Col("contracts"),
        Col("finance"), Col("client"), Col("companies"), Col("courses")];
    deletion_visible_room => "deletion_visible_room" [Text("id"), Text("kind"), Col("owned"), Col("authored")];
    discussion_assignment => "discussion_assignment" [Col("owned"), Col("assigned"), Col("enrolled")];
    discussion_change => "discussion_change" [Col("enabled"), Col("version")] lock Update;
    discussion_inspection => "discussion_inspection" [Col("premium")];
    discussion_protection => "discussion_protection" [Text("organisation_id"), Col("admin"), Col("writable"),
        Col("internal")];
    editor_actor => "editor_actor" [Col("manager")];
    emergency_positions => "emergency_positions" [Col("id")] limit 50001;
    enrol_premium => "enrol_premium" [Text("organisation_id"), Col("name")];
    enrol_roster => "enrol_roster" [Text("user_id"), Col("display_name"), Text("status"), Text("updated_at")] order ["display_name": Asc];
    enrol_write_registration => "enrol_write_registration" [Text("status"), Col("course_content_version")] lock Update;
    entry_worker_active => "entry_worker_active" [Col("active"), Col("confirmed"), Col("has_email")];
    entry_worker_enquiry => "entry_worker_enquiry" [Text("id"), Text("payload")];
    exam_lock_installation => "exam_lock_installation" [Text("edition")] lock Share;
    exchange_scope => "exchange_scope" [Col("staff"), Col("jobs"), Col("client")];
    favourite_write_profile => "favourite_write_profile" [Text("id")] lock Share;
    file_worker_begin_document => "file_worker_begin_document" [Text("id")] lock Share;
    file_worker_contract => "file_worker_contract" [Col("expected_sha256"), Text("retained_at"),
        Col("shared_with_company")];
    file_worker_contract_permissions => "file_worker_contract_permissions" [Col("permission")] order ["role": Asc, "permission": Asc] lock Share;
    file_worker_contract_roles => "file_worker_contract_roles" [Col("role")] order ["role": Asc] lock Share;
    file_worker_evidence => "file_worker_evidence" [Text("document_id"), Text("owner_id"), Col("scope"),
        Col("document_kind"), Col("object_path"), Col("original_name"), Col("mime_type"), Col("size_bytes"),
        Col("sha256")];
    file_worker_installation => "file_worker_installation" [Col("edition"), Col("route"), Col("release_matches"),
        Text("licence_starts_at"), Text("licence_expires_at"), Text("licence_grace_until")];
    file_worker_learning_path => "file_worker_learning_path" [Col("object_path"), Col("scanner_version"),
        Col("edition"), Col("operation_fence"), Col("storage_fence")];
    file_worker_origin => "file_worker_origin" [Text("document_id"), Text("uploader_id"), Col("kind"),
        Col("academy_intake"), Col("course_submission"), Col("portfolio_sha"), Col("scorm_sha"), Col("h5p_sha"),
        Col("expense_sha"), Col("package_withdrawn")];
    file_worker_scan_document => "file_worker_scan_document" [Col("status")] lock Update;
    file_worker_scan_version => "file_worker_scan_version" [Col("status"), Col("sha256"), Col("scanner_version")] lock Update;
    file_worker_submission_path => "file_worker_submission_path" [Col("object_path"), Col("operation_fence"),
        Col("storage_fence")];
    file_worker_version_guards => "file_worker_version_guards" [Col("retained"), Col("linked")];
    file_worker_wiki_path => "file_worker_wiki_path" [Col("object_path"), Col("allocated"),
        Col("academy_evidence")];
    filing_attachments => "filing_attachments" [Text("id")];
    filing_course => "filing_course" [Col("internal")];
    filing_delivery => "filing_delivery" [Text("id"), Text("owner_id"), Col("scope"), Col("kind"),
        Text("room_id"), Text("job_id"), Text("current_version_id"), Col("original_name"), Col("mime_type"),
        Col("size_bytes"), Col("status"), Col("object_path"), Col("sha256")];
    filing_labels => "filing_labels" [Col("version")] lock Update;
    filing_outlines => "filing_outlines" [Text("version_id"), Col("revision")] lock Update;
    filing_resources => "filing_resources" [Text("id")] lock Update;
    forum_moderate_thread => "forum_moderate_thread" [Col("locked"), Col("pinned"), Col("archived")] lock Update;
    grading_sources => "grading_sources" [Text("id"), Col("title")] order ["title": Asc, "id": Asc];
    grant_edit_profiles => "grant_edit_profiles" [Col("active"), Col("luminovia_user_id")] lock Update;
    grant_edit_roles => "grant_edit_roles" [Text("role")] order ["role": Asc];
    grant_place_membership => "grant_place_membership" [Col("version"), Col("status"), Text("class_id")] lock Update;
    handoff_dates => "handoff_dates" [Text("starts_at"), Text("ends_at")] limit 50001;
    handover_download => "handover_download" [Text("id"), Text("version_id"), Text("sha256"),
        Col("original_name")];
    history_pin_target => "history_pin_target" [Text("room_id")];
    history_room => "history_room" [Text("kind"), Col("owned"), Col("moderator")];
    history_write_message => "history_write_message" [Col("pin_generation")] lock Update;
    identity_academy => "identity_academy" [Text("actor_id"), Text("user_id"), Col("email"), Col("display_name"),
        Col("role"), Text("organisation_id"), Col("mode"), Col("status"), Col("company_invitation"),
        Col("delivery_course_bound"), Text("delivery_course_id"), Text("created_at")] lock Update;
    identity_academy_by_id => "identity_academy" [Text("id"), Col("email"), Col("display_name"), Col("role"),
        Text("organisation_id"), Col("mode"), Col("company_invitation"), Col("status"), Text("user_id"),
        Col("delivery_course_bound"), Text("delivery_course_id"), Text("created_at")] lock Update;
    identity_authority => "identity_authority" [Text("role"), Text("permission")];
    identity_dispatch => "identity_dispatch" [Text("class_id"), Col("delivery_class_bound"),
        Text("organisation_id")] order ["id": Asc] limit 2 lock Share;
    identity_licence => "identity_licence" [Col("licensed"), Col("installed"), Text("starts_at"),
        Text("expires_at")];
    identity_membership => "identity_membership" [Col("status"), Text("class_id"), Col("version")] lock Update;
    identity_pending => "identity_pending" [Col("invitation_status"), Text("created_at"), Col("link_status"),
        Text("expires_at")];
    import_writer => "import_writer" [Col("allowed")];
    integration_academy_revoke => "integration_academy_revoke" [Col("version")] lock Update;
    integration_candidates => "integration_candidates" [Col("version"), Col("purpose"), Col("issuer_authorized"),
        Col("revoked"), Text("expires_at")];
    integration_company => "integration_company" [Col("administrator"), Col("internal")];
    integration_company_by_id => "integration_company" [Text("id"), Col("internal"), Col("administrator"),
        Col("accounting"), Col("premium_admin"), Null("archived_at",true,Some("archived")), Col("platform"),
        Col("enabled"), Col("activation"), Int("webhook_access_epoch"), Int("version"), Col("installed_release")];
    integration_target => "integration_target" [Text("organisation_id")];
    invite_academy => "invite_academy" [Col("admin")];
    invite_lock_dispatch => "invite_lock_dispatch" [Text("class_id"), Col("delivery_class_bound"), Col("status")] limit 2 lock Share;
    invite_retry_scope => "invite_retry_scope" [Col("status"), Col("delivery_class_bound"), Col("has_class")] limit 2;
    invite_source => "invite_source" [Col("display_name"), Col("requested_role"), Text("organisation_id"),
        Null("superseded_at",true,Some("superseded"))] lock Update;
    launch_columns => "launch_columns" [Text("id")] limit 2;
    launch_consume_subject => "launch_consume_subject" [Text("subject_id")];
    launch_registration => "launch_registration" [Text("id"), Int("version"), Col("client_id"), Col("login_uri"),
        Col("target_uri"), Col("redirect_uri"), Text("context_id"), Col("deep_link_uri"), Col("pinned"),
        Col("ags_enabled"), Col("nrps_enabled"), Col("registration_scopes"), Col("premium"), Col("manager"),
        Col("teacher"), Col("learner"), Col("portal_origin"), Text("resource_link_id")];
    launch_scope => "launch_scope" [Text("edition")];
    learning_actor => "learning_actor" [Col("time_zone"), Col("personal"), Col("staff")];
    learning_completion_brand_facts => "learning_completion_brand_facts" [Col("override_name"),
        Col("override_short_name"), Col("override_theme_color"), Col("release_name"), Col("release_short_name"),
        Col("release_theme_color")];
    learning_file_writer => "learning_file_writer" [Text("edition")] limit 1;
    learning_worker_authorized => "learning_worker_authorized" [Col("edition"), Col("expected_sha256"),
        Col("kind"), Col("purpose"), Col("manager"), Col("teacher"), Col("client"), Col("mixed"),
        Col("verified"), Col("learner"), Col("premium")];
    learning_worker_document => "learning_worker_document" [Col("status")] lock Update;
    learning_worker_version => "learning_worker_version" [Col("status"), Col("sha256"), Col("scanner_version")] lock Update;
    learning_worker_version_guards => "learning_worker_version_guards" [Col("retained"), Col("linked")];
    lti_placement_scope => "lti_placement_scope" [Text("id"), Col("manager"), Col("teacher"), Col("learner"),
        Col("writable")];
    lw_course => "lw_course" [Text("edition")];
    lw_grant => "lw_grant" [Col("provider_origin"), Col("jwks_uri"), Col("allow_roster"), Col("allow_grades")] lock Update;
    lw_learners => "lw_learners" [Text("user_id")];
    lw_scores => "lw_scores" [Text("source_at"), Text("score_ratio")] lock NoKeyUpdate;
    lw_teachers => "lw_teachers" [Text("user_id")];
    lw_tool => "lw_tool" [Text("id"), Col("version"), Text("context_id"), Col("target_uri"), Col("ags_enabled"),
        Col("nrps_enabled"), Null("deep_link_uri",true,Some("picker"))] lock Share;
    lw_tool_by_id => "lw_tool" [Text("id"), Col("version"), Text("tool_public_key")] limit 2;
    lw_tool_by_id_locked => "lw_tool" [Text("id"), Col("version"), Col("nrps_enabled"), Col("ags_enabled"),
        Col("registration_scopes")] lock Update;
    mail_retry_item => "mail_retry_item" [Text("state"), Text("finished_at"), Int("attempts"), Col("error_code")] lock Update;
    mail_retry_recipient => "mail_retry_recipient" [Col("opted"), Col("implicit"), Col("reminders"),
        Col("events"), Col("job_updates"), Col("chat"), Col("release_current"), Text("email_choice"),
        Col("preference_version")];
    mail_save_settings => "mail_save_settings" [Col("version")] lock Update;
    market_actor => "market_actor" [Col("manager"), Col("teacher")];
    market_actor_by_teacher => "market_actor" [Col("teacher")];
    material_restore_file => "material_restore_file" [Null("deleted_at",true,None)] lock Update;
    materials_draft => "materials_draft" [Col("version"), Col("base_version"), Text("content"), Col("state"),
        Text("publish_at")];
    materials_edit_draft => "materials_edit_draft" [Col("version"), Col("base_version"), Text("content")] lock Update;
    messaging_retention => "messaging_retention" [Int("hours"), Int("version"), Col("administrator"),
        Col("moderator")];
    messaging_write_general => "messaging_write_general" [Text("id")];
    notice_actor => "notice_actor" [Col("edition"), Col("participant"), Text("id"), Col("locale")];
    notice_actor_by_edition => "notice_actor" [Text("edition")];
    notice_agreements => "notice_agreements" [Text("id"), Text("parent_contract_id"),
        Named("version","contract_version"), Text("effective_from"), Text("expires_at"), Col("status"),
        Null("revoked_at",true,Some("revoked"))] limit 50001;
    notice_credentials => "notice_credentials" [Text("topic_id"), Col("verified"), Text("valid_until"),
        Col("evidence")];
    notice_delivery_options => "notice_delivery_options" [Col("email_enabled"), Text("quiet_start"),
        Text("quiet_end"), Col("time_zone"), Col("version"), Col("edition"), Col("verified")];
    notice_push => "notice_push" [Col("enabled")];
    notice_taxonomy => "notice_taxonomy" [Text("id"), Text("parent_id"), Null("archived_at",true,None)];
    notice_teacher => "notice_teacher" [Col("exempt"), Col("cv")];
    order_import_replay => "order_import_replay" [Col("request_digest"), Col("same_company"), Col("available"),
        Text("template_id"), Text("course_run_id"), Text("client_request_id")];
    order_settings => "order_settings" [Text("contact_id")];
    organisation_company_course => "organisation_company_course" [Col("archived")];
    organisation_contact_plan => "organisation_contact_plan" [Col("authorised"), Col("confirmed"),
        Text("source_id"), Text("reassignment")];
    organisation_create_receipt => "organisation_create_receipt" [Col("name_fingerprint"),
        Text("organisation_id")];
    organisation_platform_read => "organisation_platform_read" [Col("enabled"), Col("version")];
    organisation_platform_write_flag => "organisation_platform_write_flag" [Col("enabled"), Col("version")] lock Update;
    organisation_platform_write_roles => "organisation_platform_write_roles" [Col("role")] order ["role": Asc] lock Share;
    organisation_retained_resources => "organisation_retained_resources" [Text("run_id"), Col("name"),
        Col("version"), Text("audience"), Col("removed")] order ["run_id": Asc, "name": Asc, "version": Asc];
    organisation_schedule_state => "organisation_schedule_state" [Col("archived"), Col("foreign_offer"),
        Col("completed"), Col("active"), Col("premium"), Col("certificates"), Col("attempts"), Col("documents"),
        Col("exam"), Col("ready")];
    other_active_admin => "other_active_admin" [Col("available")];
    oversight_transport => "oversight_transport" [Int("version"), Col("smtp_enabled"), Col("smtp_host"),
        Int("smtp_port"), Col("smtp_security"), Col("smtp_sender_email"), Col("smtp_sender_name"),
        Col("smtp_configured"), Col("imap_enabled"), Col("imap_host"), Int("imap_port"), Col("imap_security"),
        Col("imap_configured")];
    oversight_transport_by_version => "oversight_transport" [Int("version"), Col("smtp_enabled"),
        Col("smtp_configured"), Col("imap_enabled"), Col("imap_configured")];
    package_wiki_pages => "package_wiki_pages" [Col("current_version"), Col("published_version")] lock Update;
    package_wiki_scope => "package_wiki_scope" [Text("owner_organisation_id"), Col("courses"), Col("client"),
        Col("building_block"), Col("company_run"), Col("owned"), Col("exclusive_client"), Col("current_teacher"),
        Col("learner")];
    package_write_status => "package_write_status" [Text("through")] lock Update;
    participant_access => "participant_access" [Text("org"), Col("standard"), Col("platform"), Col("edition"),
        Col("enabled"), Col("activation")];
    participant_change_email => "participant_change_email" [Text("created_at")];
    participant_change_membership => "participant_change_membership" [Col("status"), Col("version"),
        Text("invitation_id"), Text("link_request_id")] lock Update;
    participant_change_receipt => "participant_change_receipt" [Text("organisation_id"), Text("user_id"),
        Col("command"), Text("result")];
    participant_class_membership => "participant_class_membership" [Col("version"), Text("class_id")] lock Update;
    participant_edit_membership => "participant_edit_membership" [Col("version"), Col("company_reference"),
        Col("company_reference_written_version"), Text("company_reference_written_by")] lock Update;
    participant_employer => "participant_employer" [Text("id"), Col("admin"), Col("management")];
    participant_invite_candidate => "participant_invite_candidate" [Text("id")];
    participant_invite_membership => "participant_invite_membership" [Text("status"), Col("version")] lock Update;
    participant_learner => "participant_learner" [Text("id")];
    participant_lock_roles => "participant_lock_roles" [Col("user_id"), Col("role")] order ["user_id": Asc, "role": Asc] lock Share;
    participant_profile => "participant_profile" [Col("display_name"), Text("locale"), Col("time_zone")];
    participant_profile_write => "participant_profile_write" [Col("display_name"), Text("locale"),
        Col("time_zone")];
    participant_target => "participant_target" [Text("id"), Text("org")];
    participant_writable => "participant_writable" [Text("edition")];
    passport_owner => "passport_owner" [Col("display_name"), Col("time_zone"), Col("declared"), Col("country"),
        Col("languages"), Col("teaching_experience")];
    path_enrol_courses => "path_enrol_courses" [Text("status")] lock Update;
    path_enrol_role => "path_enrol_role" [Col("user_id")] order ["user_id": Asc, "role": Asc] lock Share;
    path_enrol_rooms => "path_enrol_rooms" [Text("id")] order ["id": Asc] lock Update;
    path_lock_role => "path_lock_role" [Col("user_id")] order ["user_id": Asc, "role": Asc] lock Share;
    paths_actor => "paths_actor" [Text("id"), Col("display_name"), Col("edition"), Col("staff"), Col("writable")];
    paths_classes => "paths_classes" [Text("id"), Col("name")];
    paths_frameworks => "paths_frameworks" [Text("id")];
    paths_selected => "paths_selected" [Text("id"), Text("organisation_id"), Col("title"), Col("description"),
        Col("sequential"), Int("version"), Null("archived_at",true,Some("archived")), Text("path_rules"),
        Col("name"), Col("manager"), Col("learner"), Col("grades")];
    paths_skills => "paths_skills" [Text("organisation_id"), Col("manager"), Col("assessor"), Col("writable"),
        Col("edition")];
    paths_steps => "paths_steps" [Int("position"), Text("course_id")] order ["position": Asc];
    paths_steps_by_course_id => "paths_steps" [Text("course_id"), Col("title")] order ["position": Asc];
    paths_steps_by_course_id_list => "paths_steps" [Text("course_id"), Text("curriculum_course_id")] order ["position": Asc];
    people_authored => "people_authored" [Int("stars"), Col("comment")];
    people_contacts => "people_contacts" [Text("email"), Text("phone")];
    people_received => "people_received" [Text("id"), Int("stars"), Col("comment")] order ["updated_at": Desc, "id": Desc] limit 30;
    personal_attention => "personal_attention" [Col("enabled"), Col("starts_minute"), Col("ends_minute"),
        Col("time_zone"), Col("version"), Col("default_zone")];
    personal_colors => "personal_colors" [Col("personal_event_color"), Col("assignment_event_color"),
        Col("customer_event_color"), Col("version")];
    personal_notifications => "personal_notifications" [Col("chat"), Col("forum"), Col("job_updates"),
        Col("reminders"), Col("events"), Col("invoices"), Col("version")];
    personal_notifications_by_delivery_channels => "personal_notifications" [Text("delivery_channels"),
        Col("delivery_channels_version")];
    personal_write_notifications => "personal_write_notifications" [Col("reminders"), Text("last_refresh_at")] lock Update;
    placement_delivery => "placement_delivery" [Text("through"), Text("reported_at"), Col("submitted"),
        Col("retries"), Col("failure")];
    placement_save => "placement_save" [Col("client_id"), Col("version")] lock Update;
    placement_stage => "placement_stage" [Text("registration_id"), Text("selection"), Col("ags_enabled")];
    placement_statement_facts => "placement_statement_facts" [Text("happened"), Col("kind"), Text("version"),
        Text("data"), Text("source_id"), Text("user_id"), Text("organisation_id"), Col("part"), Col("score"),
        Col("passed"), Col("option_count"), Text("correct"), Text("maximums"), Col("threshold")] limit 2001;
    plan_batch_account => "plan_batch_account" [Text("id")] lock Share;
    plan_batch_platform => "plan_batch_platform" [Col("enabled")] lock Share;
    plan_cat_contracts => "plan_cat_contracts" [Text("id"), Text("parent_contract_id"),
        Named("version","contract_version"), Text("effective_from"), Text("expires_at"), Col("status"),
        Null("revoked_at",true,Some("revoked"))] limit 4097;
    plan_cat_cv => "plan_cat_cv" [Col("owner_id")] limit 1;
    plan_cat_job => "plan_cat_job" [Text("status"), Int("lifecycle_version"), Int("terms_version"),
        Col("commissioned")];
    plan_cat_previous => "plan_cat_previous" [Col("request_digest"), Text("template_id"), Text("course_run_id"),
        Text("job_id"), Col("published"), Col("template_present"), Col("run_present"), Col("job_present")];
    plan_cat_quote => "plan_cat_quote" [Col("version"), Col("senior"), Col("blocked")];
    plan_cat_runs => "plan_cat_runs" [Text("template_id")] lock Update;
    plan_cat_sessions => "plan_cat_sessions" [Text("starts_at"), Text("ends_at")] order ["starts_at": Asc] limit 61;
    plan_cat_slots => "plan_cat_slots" [Text("starts_at"), Text("ends_at")] limit 50001;
    plan_learning_class => "plan_learning_class" [Text("organisation_id"), Col("name"), Col("revision")];
    plan_learning_contact => "plan_learning_contact" [Text("organisation_id"), Col("name"), Col("position"),
        Col("email"), Col("phone"), Null("archived_at",true,Some("archived")), Col("revision")];
    plan_ops_actor => "plan_ops_actor" [Col("courses")];
    plan_preferences_actor => "plan_preferences_actor" [Text("id")];
    plan_tool_exam => "plan_tool_exam" [Col("settings_version"), Col("required"), Col("schedule_version"),
        Col("title"), Text("visible_from"), Text("starts_at"), Text("ends_at"), Int("pass_percent"),
        Col("published"), Col("results"), Col("submitted")];
    plan_tool_quiz => "plan_tool_quiz" [Col("version"), Text("questions"), Int("pass_percent"),
        Int("max_attempts"), Col("published"), Col("sourced"), Col("pooled")];
    plan_tool_readiness => "plan_tool_readiness" [Col("version"), Col("materials_required"),
        Col("customer_required"), Col("contact_required"), Col("agreement_required"),
        Col("instructions_required"), Text("preparation_deadline"), Col("meeting_url"), Col("instructions")];
    plan_tool_scope => "plan_tool_scope" [Col("manager"), Col("outline_revision")];
    plan_tool_staff => "plan_tool_staff" [Text("id"), Col("display_name"), Col("own"), Col("revision"),
        Text("file_id"), Col("original_name")] order ["display_name": Asc, "id": Asc];
    planner_access => "planner_access" [Text("id"), Col("staff"), Col("manager")];
    planner_access_by_staff => "planner_access" [Col("staff"), Col("manager")];
    portal_installation => "portal_installation" [Text("installation_id"), Text("edition"), Col("enabled"),
        Col("licensed"), Text("starts_at"), Text("expires_at"), Text("grace_until"), Col("matching_release"),
        Col("standard_modules")];
    pricing_policy => "pricing_policy" [Text("regular_percent"), Text("senior_percent"), Col("version")];
    pricing_writer => "pricing_writer" [Col("allowed")];
    profiles_account => "profiles_account" [Col("operational"), Text("profile"), Col("email")];
    profiles_details => "profiles_details" [Text("id"), Col("lecturer"), Col("moderator"),
        Text("luminovia_user_id"), Col("display_name"), Col("bio_de"), Col("bio_en"), Col("time_zone"),
        Col("country"), Col("teaching_experience"), Col("languages"), Col("labels")];
    profiles_welcome => "profiles_welcome" [Text("step"), Text("status"), Int("version")];
    proposal_review => "proposal_review" [Col("status"), Col("version"), Text("company_review_patch"),
        Text("claim_id"), Text("company_review_organisation_id"), Col("source_hash"), Col("reason")];
    pwa_manifest => "pwa_manifest" [Col("version"), Col("name"), Col("short_name"), Col("theme_color"),
        Col("release_name"), Col("release_short_name"), Col("release_theme_color")];
    pwa_publisher => "pwa_publisher" [Text("installation_id")];
    reader_roles => "reader_roles" [Text("role")] order ["role": Asc];
    receivable_invoice_lock => "receivable_invoice_lock" [Text("organisation_id"), Col("currency"),
        Text("issued_on"), Text("total_amount")] lock Update;
    receivable_ledger => "receivable_ledger" [Text("claim_id"), Text("job_id"), Col("title"),
        Text("organisation_id"), Col("currency"), Text("gross_total_amount"), Text("accepted_at"), Col("billed"),
        Text("reserved")] order ["claim_id": Asc];
    receivable_proof => "receivable_proof" [Text("id"), Col("sha256")];
    relay_config => "relay_config" [Int("version")];
    relay_config_by_version => "relay_config" [Int("version"), Col("smtp_enabled"), Col("imap_enabled")];
    relay_config_by_version_list => "relay_config" [Int("version"), Col("smtp_enabled"), Col("configured")];
    relay_credentials => "relay_credentials" [Int("version"), Col("host"), Int("port"), Col("security"),
        Col("sender_email"), Col("sender_name"), Col("username"), Col("password")];
    relay_device => "relay_device" [Text("device_token"), Col("endpoint"), Col("p256dh"), Col("auth_secret")];
    relay_heading => "relay_heading" [Col("title"), Text("job_id")];
    relay_recipient => "relay_recipient" [Text("id"), Text("user_id"), Text("resource_id"), Col("kind"),
        Col("locale"), Col("email"), Col("assignment_change_state"), Col("time_zone"), Text("quiet_start"),
        Text("quiet_end"), Col("email_enabled"), Col("version"), Col("has_preferences"),
        Text("delivery_channels"), Col("chat"), Col("events"), Col("invoices"), Col("reminders"), Col("forum"),
        Col("job_updates"), Col("academy_release_commit"), Col("release_commit"), Col("licence"),
        Col("recipient_roles"), Col("owner_invoice"), Col("unmuted"), Col("mail_duplicate"),
        Col("push_duplicate"), Col("contract_start_at"), Col("contract_expires_at"), Text("reminder_start"),
        Col("published_offer"), Text("offer_deadline")];
    relay_scope => "relay_scope" [Col("internal"), Text("starts_at"), Text("expires_at"), Text("grace_until"),
        Named("release_matches","matching")];
    relay_test => "relay_test" [Text("protocol"), Int("settings_version"), Text("status"), Text("expires_at")] lock Update;
    release_facts => "release_facts" [Col("other_draft")];
    release_facts_by_teaches => "release_facts" [Col("teaches"), Col("enrolled")];
    release_retired => "release_retired" [Col("allowed")];
    release_target => "release_target" [Text("job_id"), Text("lecturer_id")];
    release_write_claims => "release_write_claims" [Col("status")] lock Update;
    release_write_jobs => "release_write_jobs" [Col("status"), Int("capacity"), Col("lifecycle_version"),
        Text("claim_deadline")] lock Update;
    release_write_jobs_by_status => "release_write_jobs" [Col("status"), Int("capacity"),
        Col("lifecycle_version")] lock Update;
    removal_account_inventory => "removal_account_inventory" [Col("relation")] limit 50001;
    removal_assignment_job => "removal_assignment_job" [Text("id"), Col("status"), Col("capacity")] lock Update;
    removal_assignment_rooms => "removal_assignment_rooms" [Text("id"), Text("owner_id")] order ["id": Asc] limit 50001 lock Update;
    removal_dependent_jobs => "removal_dependent_jobs" [Text("id")] order ["id": Asc] limit 50001 lock Update;
    removal_dependent_rooms => "removal_dependent_rooms" [Text("id")] order ["id": Asc] limit 50001 lock Update;
    removal_dependent_staff => "removal_dependent_staff" [Text("room_id"), Text("user_id")] order ["room_id": Asc, "user_id": Asc] limit 50001;
    removal_storage_buckets => "removal_storage_buckets" [Col("id"), Col("public"), Col("versioning_status")] order ["id": Asc];
    replan_claims => "replan_claims" [Text("id")] order ["id": Asc] limit 21;
    replan_jobs => "replan_jobs" [Text("id"), Col("lifecycle_version"), Col("terms_version")] order ["id": Asc];
    replan_jobs_by_id => "replan_jobs" [Text("id")] order ["id": Asc] limit 21;
    replan_readiness => "replan_readiness" [Col("version")] lock Update;
    replan_students => "replan_students" [Text("user_id")] limit 50001;
    replan_topics => "replan_topics" [Col("user_id")] order ["user_id": Asc, "topic_id": Asc] lock Share;
    request_selection => "request_selection" [Text("status"), Text("job_id"), Text("payload"),
        Text("portable_offer"), Col("version"), Text("content")];
    reservation_actor => "reservation_actor" [Text("id"), Col("internal")];
    reservation_contract_target => "reservation_contract_target" [Col("company_shared")];
    reservation_invoice_profiles => "reservation_invoice_profiles" [Text("id")] order ["id": Asc] lock Share;
    reservation_portfolio_binding => "reservation_portfolio_binding" [Col("expected_sha256")];
    reservation_prior => "reservation_prior" [Text("document_id"), Text("version_id"), Col("version"),
        Col("object_path"), Col("status"), Col("original_name"), Col("mime_type"), Col("size_bytes"),
        Text("owner_id"), Col("kind"), Col("scope"), Text("room_id"), Text("job_id"), Col("message_only"),
        Col("accessible")];
    reservation_replace_row => "reservation_replace_row" [Col("scope"), Col("kind"), Text("room_id"),
        Text("job_id"), Text("uploaded_by")] lock Update;
    reservation_room_target => "reservation_room_target" [Col("participant_course")];
    reservation_scope => "reservation_scope" [Text("id"), Text("owner_id"), Col("users"), Col("verify"),
        Col("roles"), Col("finance"), Col("contracts"), Col("jobs")];
    reservation_upload_roles => "reservation_upload_roles" [Text("user_id"), Text("role")];
    reservation_usage => "reservation_usage" [Col("licensed_limit")];
    reservation_write_limits => "reservation_write_limits" [Col("owner_quota_bytes"), Col("total_quota_bytes")] lock Share;
    scan_contract => "scan_contract" [Text("document"), Col("status"), Col("scanner_version"), Col("sha256")];
    scan_portfolio => "scan_portfolio" [Text("id"), Col("scope"), Col("kind"), Text("owner_id"),
        Text("uploaded_by"), Text("room_id"), Text("job_id"), Col("original_name"), Col("mime_type"),
        Big("size_bytes"), Col("status"), Text("current_version_id"), Text("created_at"), Col("expected_sha256")];
    scan_worker_uploader => "scan_worker_uploader" [Text("actor")];
    settings_ui => "settings_ui" [Col("theme"), Col("sidebar_collapsed"), Col("version")] lock Update;
    sick_days => "sick_days" [Text("job_id"), Text("teaching_date"), Col("released_count"),
        Text("released_gross")] limit 50001;
    sick_topics => "sick_topics" [Text("topic_id")] limit 50001;
    staff_accounts_actor => "staff_accounts_actor" [Text("id"), Col("admin"), Col("management"), Col("owner"),
        Col("ordinary"), Col("users"), Col("roles"), Col("memberships"), Col("courses")];
    staff_accounts_permissions => "staff_accounts_permissions" [Text("role"), Text("permission")] order ["role": Asc, "permission": Asc];
    staff_accounts_target => "staff_accounts_target" [Col("active")] lock Share;
    staff_clock_billed => "staff_clock_billed" [Col("claim_id")] limit 1;
    staff_clock_claims => "staff_clock_claims" [Text("status"), Text("lecturer_id")] lock Update;
    staff_clock_profiles => "staff_clock_profiles" [Text("id"), Col("active")] order ["id": Asc] lock Share;
    staff_clock_requests => "staff_clock_requests" [Text("payload"), Text("result")];
    staff_clock_rows => "staff_clock_rows" [Text("id"), Text("session_id"), Text("lecturer_id"),
        Text("starts_at"), Text("ends_at"), Col("break_minutes"), Col("note"), Col("state"), Col("version"),
        Text("reviewed_by"), Text("reviewed_at"), Col("review_note"), Text("created_at"), Text("updated_at")] lock Update;
    staff_clock_sessions => "staff_clock_sessions" [Text("starts_at"), Text("ends_at"),
        Null("released_at",true,None)];
    staff_time_actor => "staff_time_actor" [Col("time_zone"), Col("review")];
    staff_time_items => "staff_time_items" [Text("id"), Text("session_id"), Text("lecturer_id"),
        Text("starts_at"), Text("ends_at"), Col("break_minutes"), Col("note"), Col("state"), Col("version"),
        Text("reviewed_by"), Text("reviewed_at"), Col("review_note"), Text("created_at"), Text("updated_at"),
        Text("claim_id"), Text("job_id"), Col("title"), Col("lecturer_name"), Col("time_zone")];
    staff_time_items_by_lecturer_id => "staff_time_items" [Text("lecturer_id"), Text("session_id")];
    staff_token_profile => "staff_token_profile" [Text("id")] lock Share;
    submission_items => "submission_items" [Text("claim_id")] order ["claim_id": Asc];
    submission_previous => "submission_previous" [Text("id"), Col("number"), Text("document_version_id"),
        Text("issued_on"), Text("due_on"), Text("series_approval_id"), Text("exception_approval_id")];
    target_catalogue_actor => "target_catalogue_actor" [Col("lms")];
    timed_exam_source => "timed_exam_source" [Col("required"), Col("untimed"), Col("scheduled"), Col("scanned"),
        Col("registered"), Col("resource"), Col("other_intake"), Col("other_exam"), Col("key_intake"),
        Col("key_conflict"), Col("student_conflict")];
    timed_extra_exam => "timed_extra_exam" [Text("starts_at"), Null("published_at",true,None)] lock Update;
    timed_owned_pdf => "timed_owned_pdf" [Text("version_id")];
    timed_roster_base => "timed_roster_base" [Col("participant_id")] limit 1;
    timed_roster_base_by_score => "timed_roster_base" [Null("score",true,None), Null("submitted_at",true,None)];
    timed_schedule_exam => "timed_schedule_exam" [Col("version")] lock Update;
    timed_schedule_settings => "timed_schedule_settings" [Col("version"), Col("required")] lock Update;
    timed_without_settings => "timed_without_settings" [Col("version"), Col("required"),
        Col("without_exam_version")] lock Update;
    timed_writer => "timed_writer" [Col("internal"), Col("manager"), Col("teacher")];
    upload_download => "upload_download" [Text("version_id"), Col("name"), Col("mime_type"), Col("size_bytes"),
        Col("sha256"), Col("review")];
    upload_packages => "upload_packages" [Text("run_id"), Col("expected_sha256"), Null("withdrawn_at",true,None)];
    upload_retry => "upload_retry" [Text("id"), Text("document_id"), Col("object_path"), Text("status"),
        Col("original_name"), Col("mime_type"), Big("size_bytes"), Col("expected_sha256"), Text("assignment_id"),
        Int("assignment_version"), Col("is_exam")];
    upload_scope => "upload_scope" [Col("internal")];
    wiki_author_page => "wiki_author_page" [Col("current_version"), Col("published_version")] lock Update;
    wiki_edit_page => "wiki_edit_page" [Col("current_version"), Col("published_version")] lock Update;
    wiki_reader_actor => "wiki_reader_actor" [Col("wiki")];
    wiki_reader_attachments => "wiki_reader_attachments" [Text("id"), Text("version_id"), Col("name"),
        Col("mime_type"), Col("sha256")];
    wiki_reader_history => "wiki_reader_history" [Col("version"), Col("title"), Col("locale"),
        Col("editor_name"), Text("created_at"), Col("published"), Text("content")] order ["version": Desc];
    ws_completion => "ws_completion" [Text("id")];
    ws_course_base => "ws_course_base" [Col("premium")];
    ws_scoring => "ws_scoring" [Text("questions")];
    ws_writer => "ws_writer" [Text("actor")];
    ws_writer_by_display_name => "ws_writer" [Col("display_name")];
}

// Filtered requests bind the key or key array on each call. Identifiers and
// lock modes stay fixed and cannot come from the caller.
macro_rules! keyed {
    (@filter single $key:literal $value:ident) => {Expr::col($key).eq(uuid($value))};
    (@filter batch $key:literal $value:ident) => {uuid_set($key,$value)};
    ($kind:ident, $ty:ty; $(
        $name:ident => $table:literal ($key:literal) [$($field:expr),+]
        $(order [$($keycol:literal : $dir:ident),+])?
        $(limit $bound:tt)? $(lock $mode:ident)?;
    )+) => {
        $(
            pub(super) fn $name(value:$ty) -> Projection {
                build(
                    $table, &[$($field),+], &[$($(($keycol, Order::$dir)),+)?],
                    None$(.or(Some($bound)))?, None$(.or(Some(LockType::$mode)))?,
                    Some(keyed!(@filter $kind $key value)),
                )
            }
        )+
    };
}
keyed! {single, &str;
    contract_candidates_bounded_by_owner_id => "contract_candidates" ("owner_id") [Text("version_id"), Col("original_name")] order ["created_at": Desc, "document_id": Asc] limit ROW_BOUND;
    feedback_topics_bounded_by_user_id => "feedback_topics" ("user_id") [Text("id"), Col("label_de"), Col("label_en"),
        Text("valid_until")] order ["label_de": Asc, "id": Asc] limit ROW_BOUND;
    materials_resources_bounded_by_run_id => "materials_resources" ("run_id") [Text("id")] limit ROW_BOUND;
    messaging_members_bounded_by_room_id => "messaging_members" ("room_id") [Text("user_id"), Col("display_name"),
        Text("joined_at")] order ["display_name": Asc, "user_id": Asc] limit ROW_BOUND;
    pricing_accepted_bounded_by_job_id => "pricing_accepted" ("job_id") [Text("claim_id"), Text("training_snapshot")] order ["claim_id": Asc] limit ROW_BOUND;
    pricing_policy_slots_bounded_by_job_id => "pricing_policy_slots" ("job_id") [Text("starts_at"), Text("ends_at")] limit ROW_BOUND;
    pricing_policy_slots_bounded_by_job_id_details => "pricing_policy_slots" ("job_id") [Text("starts_at"), Text("ends_at")] limit ROW_BOUND;
    pricing_slots_bounded_by_job_id => "pricing_slots" ("job_id") [Text("id"), Text("starts_at"), Text("ends_at"),
        Col("mode"), Col("overrides_enabled"), Col("override_mode")] limit ROW_BOUND;
    publication_claims_bounded_by_job_id => "publication_claims" ("job_id") [Text("lecturer_id"), Text("status"),
        Text("decision"), Null("rejection_released_at",true,Some("released"))] limit ROW_BOUND;
    publication_slots_bounded_by_job_id => "publication_slots" ("job_id") [Text("id"), Text("starts_at"), Text("ends_at"),
        Col("mode"), Col("overrides_enabled"), Col("override_mode")] limit ROW_BOUND;
    series_contracts_bounded_by_claim_id => "series_contracts" ("claim_id") [Text("id"), Col("version"), Col("kind"),
        Text("effective_from"), Text("expires_at"), Text("revoked_at")] order ["version": Desc, "id": Asc] limit ROW_BOUND;
    allocate_members_for_room_id => "allocate_members" ("room_id") [Null("removed_at",false,None)] lock Update;
    allocate_rooms_for_job_id => "allocate_rooms" ("job_id") [Text("id")] lock Update;
    allocation_history_for_idempotency_key => "allocation_history" ("idempotency_key") [Text("id"),
        Text("job_id"), Col("status"), Col("overridden")];
    allocation_history_for_idempotency_key_details => "allocation_history" ("idempotency_key") [Text("id"),
        Text("job_id"), Col("status")];
    amend_operations_for_request_id => "amend_operations" ("request_id") [Text("payload"), Text("result")];
    amend_requests_for_id => "amend_requests" ("id") [Text("id"), Text("claim_id"), Text("requester_id"),
        Text("lecturer_id"), Col("reason"), Col("status"), Col("version"), Text("original"), Text("proposed"),
        Col("source_hash"), Text("manager_approved_by"), Text("manager_approved_at"),
        Text("lecturer_approved_at"), Text("created_at"), Text("updated_at"), Text("applied_at"),
        Col("requested_by_customer"), Text("shared_schedule_group_id"), Col("shared_schedule_offer_hash"),
        Col("requires_coordination"), Col("staff_direct"), Text("company_review_patch"),
        Text("company_review_organisation_id"), Text("company_review_price")] lock Update;
    api_token_metadata_for_id => "api_token_metadata" ("id") [Text("id"), Col("label"), Col("scopes"),
        Text("created_at"), Text("expires_at"), Text("last_used_at"), Text("revoked_at")];
    assist_admin_for_id => "assist_admin" ("id") [Null("published_revision_id",true,None)];
    assist_edit_notices_for_id => "assist_edit_notices" ("id") [Col("version"), Null("archived_at",true,None),
        Text("draft_revision_id"), Text("published_revision_id")] lock Update;
    assist_tickets_for_id => "assist_tickets" ("id") [Text("id"), Col("title"), Col("category"), Col("status"),
        Col("priority"), Col("version"), Text("created_at"), Text("updated_at"), Col("requester_name"),
        Col("assigned_name"), Col("mine"), Col("description"), Text("closed_at"), Text("resolved_at"),
        Text("assigned_to"), Col("can_manage"), Text("course_run_id"), Text("claim_id"), Text("organisation_id")];
    att_ready_requests_for_request_id => "att_ready_requests" ("request_id") [Text("payload"), Text("result")];
    authoring_runs_for_id => "authoring_runs" ("id") [Col("published")];
    authoring_sessions_for_run_id => "authoring_sessions" ("run_id") [Col("mode"), Col("venue_type"),
        Col("platform"), Col("meeting_url"), Col("company_platform"), Col("default_mode"),
        Col("default_venue_type"), Col("default_platform"), Col("default_meeting_url")] limit 50001;
    billing_upload_write_receipt_for_version_id => "billing_upload_write_receipt" ("version_id") [
        Col("expected_sha256")];
    billing_worker_version_for_id => "billing_worker_version" ("id") [Text("status")] lock Update;
    block_assign_import_for_job_id => "block_assign_import" ("job_id") [Col("version")] lock Share;
    block_assign_job_for_id => "block_assign_job" ("id") [Col("terms_version"), Col("lifecycle_version")] lock Update;
    block_edit_imports_for_job_id => "block_edit_imports" ("job_id") [Col("version"), Text("reviewed"),
        Col("provisional"), Text("source")] lock Update;
    block_edit_jobs_for_id => "block_edit_jobs" ("id") [Col("lifecycle_version")];
    block_edit_jobs_for_id_locked => "block_edit_jobs" ("id") [Col("terms_version"), Col("terms"),
        Text("amount"), Text("total_amount")] lock Update;
    block_edit_jobs_for_id_locked_status => "block_edit_jobs" ("id") [Col("status")] lock Update;
    block_originals_for_job_id => "block_originals" ("job_id") [Col("external_id"), Col("source_version"),
        Col("module_key"), Text("source"), Text("reviewed")];
    calendar_presets_for_id => "calendar_presets" ("id") [Col("revision"), Text("archived_at"), Text("config")] lock Share;
    calendar_runs_for_id => "calendar_runs" ("id") [Text("organisation_id"), Col("time_zone")];
    case_requests_for_id => "case_requests" ("id") [Text("claim_id"), Col("reason"), Col("status")];
    case_submit_for_request_id => "case_submit" ("request_id") [Text("id"), Text("claim_id")];
    catalogue_lock_receipts_for_request_id => "catalogue_lock_receipts" ("request_id") [Col("request_digest")];
    catalogue_org_contacts_for_id => "catalogue_org_contacts" ("id") [Text("archived_at")] lock Update;
    catalogue_org_history_for_request_id => "catalogue_org_history" ("request_id") [Text("organisation_id"),
        Text("result")];
    catalogue_org_history_for_request_id_details => "catalogue_org_history" ("request_id") [
        Text("organisation_id"), Col("requested_enabled"), Col("expected_version"), Text("result")];
    change_claims_for_id => "change_claims" ("id") [Col("commissioned")];
    change_claims_for_id_details => "change_claims" ("id") [Col("staff")];
    change_courses_for_id => "change_courses" ("id") [Col("active")];
    change_offer_terms_for_run_id => "change_offer_terms" ("run_id") [Col("status"), Text("claim_deadline"),
        Col("time_zone"), Col("rate_unit")];
    change_pinned_for_run_id => "change_pinned" ("run_id") [Text("starts_at"), Text("ends_at")] limit 50001;
    channel_write_devices_for_id => "channel_write_devices" ("id") [Col("active"), Col("consent_generation")] lock Update;
    chat_write_message_receipt_for_id => "chat_write_message_receipt" ("id") [Col("content_version")];
    class_entries_for_id => "class_entries" ("id") [Text("organisation_id")];
    class_ratings_for_class_id => "class_ratings" ("class_id") [Text("id"), Text("run_id"), Col("mine"),
        Int("score"), Col("version"), Col("available_via_dispatch"), Col("premium")] limit 50001;
    commercial_status_for_id => "commercial_status" ("id") [Text("expires_at")] lock Update;
    commission_job_for_id => "commission_job" ("id") [Col("terms_version")] lock Update;
    company_directory_memberships_for_user_id => "company_directory_memberships" ("user_id") [
        Text("organisation_id")] order ["organisation_id": Asc] limit 10001;
    company_directory_notes_for_organisation_id => "company_directory_notes" ("organisation_id") [
        Col("private_notes")];
    company_dispatch_settings_for_contact_id => "company_dispatch_settings" ("contact_id") [
        Text("organisation_id")] order ["organisation_id": Asc] limit 50001;
    copy_versions_for_id => "copy_versions" ("id") [Col("lifecycle_version")];
    copy_versions_for_id_details => "copy_versions" ("id") [Col("terms_version")];
    copy_write_requests_for_request_id => "copy_write_requests" ("request_id") [Text("command"),
        Text("target_run_id")];
    copy_write_topics_for_template_id => "copy_write_topics" ("template_id") [Text("topic_id")] limit 50001;
    correct_claims_for_id => "correct_claims" ("id") [Text("lecturer_id")] lock Update;
    correct_receipts_for_request_id => "correct_receipts" ("request_id") [Col("request_digest"), Text("result"),
        Col("money_scope")];
    course_room_creator_for_offer => "course_room_creator" ("offer") [Text("actor"), Col("active"), Col("roles")];
    coursework_cursor_for_id => "coursework_cursor" ("id") [Text("created_at")];
    coursework_members_for_team_id => "coursework_members" ("team_id") [Text("user_id")] order ["user_id": Asc];
    create_job_companies_for_id => "create_job_companies" ("id") [Col("id")] lock Share;
    create_job_companies_for_id_locked => "create_job_companies" ("id") [Col("name")] lock Share;
    create_job_courses_for_course_run_id => "create_job_courses" ("course_run_id") [Col("id")] order ["id": Asc] limit 61 lock Share;
    create_job_jobs_for_id => "create_job_jobs" ("id") [Col("terms_version")];
    create_job_jobs_for_id_details => "create_job_jobs" ("id") [Col("lifecycle_version")];
    create_job_links_for_client_id => "create_job_links" ("client_id") [Text("parameters"), Text("job_id")];
    create_job_requests_for_client_id => "create_job_requests" ("client_id") [Text("creation_options"),
        Text("job_id")] lock Update;
    create_job_roster_for_organisation_id => "create_job_roster" ("organisation_id") [Col("lecturer_id")] limit 1;
    create_job_runs_for_id => "create_job_runs" ("id") [Text("template_id"), Text("organisation_id")] lock Update;
    create_job_sources_for_job_id => "create_job_sources" ("job_id") [Text("training_creation_preset")];
    creation_source_for_id => "creation_source" ("id") [Text("template_id"), Text("building_block_id"),
        Text("building_block_source_id"), Col("title"), Col("description"), Col("syllabus"),
        Col("prerequisites"), Text("organisation_id"), Col("customer_name"), Col("delivery_type"), Col("venue"),
        Col("time_zone"), Col("own_lecturers_only"), Col("roster")];
    creation_topics_for_id => "creation_topics" ("id") [Text("topic_id")] order ["topic_id": Asc] limit 50001;
    creator_budget_for_id => "creator_budget" ("id") [Text("amount"), Col("currency"), Col("rate_unit")];
    creator_copy_topics_for_template_id => "creator_copy_topics" ("template_id") [Text("topic_id")] limit 50001;
    creator_edit_drafts_for_id => "creator_edit_drafts" ("id") [Col("state"), Col("revision"), Text("payload"),
        Text("enquiry_id"), Col("enquiry_version")] lock Update;
    deletion_account_target_for_id => "deletion_account_target" ("id") [Col("display_name")];
    deletion_document_target_for_id => "deletion_document_target" ("id") [Col("owned")];
    deletion_index_operations_for_id => "deletion_index_operations" ("id") [Text("id"), Text("status"),
        Col("kind"), Text("target_id")];
    deselect_proof_for_id => "deselect_proof" ("id") [Null("withdrawn_at",false,None)] lock Update;
    directory_people_for_id => "directory_people" ("id") [Text("id"), Col("luminovia_user_id"),
        Col("display_name"), Col("bio_de"), Col("bio_en"), Col("phone"), Col("time_zone"), Col("locale"),
        Col("active")];
    directory_roles_for_user_id => "directory_roles" ("user_id") [Text("role")] order ["role": Asc];
    dispatch_classes_for_organisation_id => "dispatch_classes" ("organisation_id") [Text("id"), Col("name"),
        Col("meeting_url")] limit 50001;
    dispatch_course_times_for_job_id => "dispatch_course_times" ("job_id") [Text("id"), Text("starts_at"),
        Text("ends_at"), Col("attendance"), Col("reviewed"), Col("evidence")] limit 50001;
    dispatch_job_times_for_job_id => "dispatch_job_times" ("job_id") [Text("course_session_id"),
        Text("starts_at"), Text("ends_at")] limit 50001;
    dispatch_prices_for_id => "dispatch_prices" ("id") [Col("commissioned")];
    dispatch_scope_for_id => "dispatch_scope" ("id") [Col("status"), Col("lifecycle_version"), Int("capacity"),
        Col("capacity_basis"), Text("course_run_id"), Text("organisation_id"), Col("archived"), Col("active"),
        Col("manager"), Col("teacher"), Col("courses"), Col("gross"), Col("visible"), Col("company"),
        Col("released"), Col("assigned")];
    dispatch_write_jobs_for_id => "dispatch_write_jobs" ("id") [Col("lifecycle_version")] lock Update;
    duplicate_source_for_id => "duplicate_source" ("id") [Col("own_lecturers_only"), Text("template_id"),
        Col("time_zone")] lock Share;
    edit_run_for_id => "edit_run" ("id") [Text("template_id"), Text("organisation_id"), Col("teaching_language"),
        Text("archived_at")] lock Update;
    edit_slot_for_course_run_id => "edit_slot" ("course_run_id") [Text("id"), Text("starts_at"), Text("ends_at")] limit 61;
    edit_template_for_id => "edit_template" ("id") [Text("owner_organisation_id"), Col("exam_required"),
        Col("title")] lock Update;
    edit_topic_for_template_id => "edit_topic" ("template_id") [Text("topic_id")] limit 50001;
    editor_bindings_for_template_id => "editor_bindings" ("template_id") [Text("organisation_id"),
        Col("published"), Null("archived_at",false,Some("active")), Col("status")] limit 50001;
    editor_templates_for_id => "editor_templates" ("id") [Null("building_block_id",true,None),
        Null("building_block_source_id",true,None)];
    enrol_write_members_for_room_id => "enrol_write_members" ("room_id") [Null("removed_at",false,None)] lock Update;
    enrol_write_origins_for_room_id => "enrol_write_origins" ("room_id") [Col("assignment"), Col("manual"),
        Col("unknown")] lock Update;
    evaluation_courses_for_id => "evaluation_courses" ("id") [Col("manager"), Col("client"), Col("teacher"),
        Col("learner"), Text("organisation_id"), Col("title"), Col("name"), Col("edition"), Text("expires_at"),
        Col("verified"), Text("actor"), Col("customer")];
    evaluation_moderate_for_id => "evaluation_moderate" ("id") [Col("version")] lock Update;
    exam_lock_settings_for_run_id => "exam_lock_settings" ("run_id") [Col("version"), Col("required")] lock Update;
    feedback_people_for_id => "feedback_people" ("id") [Text("id"), Col("display_name")];
    file_worker_fence_facts_for_document_id => "file_worker_fence_facts" ("document_id") [Col("operation_fence"),
        Col("storage_fence")];
    forum_lock_category_for_id => "forum_lock_category" ("id") [Col("id")] lock Share;
    forum_own_cases_for_post_id => "forum_own_cases" ("post_id") [Text("id")];
    forum_own_posts_for_client_id => "forum_own_posts" ("client_id") [Text("id"), Text("thread_id"),
        Col("request_hash")];
    handoff_write_offers_for_id => "handoff_write_offers" ("id") [Col("status"), Text("expires_at"),
        Text("quote"), Col("quote_hash"), Text("pricing_context"), Text("accepted_claim_id")] lock Update;
    handover_claims_for_id => "handover_claims" ("id") [Text("job_id"), Text("lecturer_id"), Col("status"),
        Col("invoiced"), Col("emergency"), Col("job_status"), Col("billed"), Col("occupied"), Col("block"),
        Col("courses"), Col("staff")];
    handover_training_ends_for_job_id => "handover_training_ends" ("job_id") [Text("lecturer_id"), Col("state"),
        Col("reserved"), Text("ends_at")] limit 50001;
    identity_password_facts_for_target => "identity_password_facts" ("target") [Col("mode"), Col("confirmed"),
        Col("invited"), Col("password_present"), Col("temporary"), Col("pending"), Text("registered_at"),
        Text("reserved_at")];
    identity_profile_for_id => "identity_profile" ("id") [Col("active")] lock Update;
    identity_roles_for_user_id => "identity_roles" ("user_id") [Text("role")] order ["role": Asc] lock Share;
    identity_users_for_id => "identity_users" ("id") [Text("email")] lock Update;
    import_companies_for_id => "import_companies" ("id") [Col("name")];
    import_contracts_for_user_id => "import_contracts" ("user_id") [Text("id"), Text("parent_contract_id"),
        Named("version","contract_version"), Text("effective_from"), Text("expires_at"), Col("status"),
        Null("revoked_at",true,Some("revoked"))] limit 4097;
    import_jobs_for_id => "import_jobs" ("id") [Col("status"), Text("claim_deadline")] lock Update;
    import_runs_for_id => "import_runs" ("id") [Null("archived_at",true,None)] lock Update;
    import_sessions_for_course_run_id => "import_sessions" ("course_run_id") [Text("id"), Text("starts_at"),
        Text("ends_at")] limit 61;
    import_slots_for_job_id => "import_slots" ("job_id") [Text("starts_at"), Text("ends_at")] limit 50001;
    intake_records_for_id => "intake_records" ("id") [Text("payload"), Col("status"), Text("responsible_id"),
        Text("organisation_id"), Text("course_run_id"), Col("version"), Text("received_at"), Text("updated_at")];
    intake_write_receipts_for_request_id => "intake_write_receipts" ("request_id") [Text("signature")];
    invite_academy_course_for_id => "invite_academy_course" ("id") [Col("id")] lock Share;
    invite_creation_for_request_id => "invite_creation" ("request_id") [Text("id"), Text("auth_user_id"),
        Col("email"), Col("requested_role"), Col("display_name"), Text("organisation_id"),
        Text("participant_organisation_id"), Text("participant_class_id"), Col("status")] lock Update;
    invite_dispatch_for_request_id => "invite_dispatch" ("request_id") [Text("id"), Col("email"),
        Col("display_name"), Text("organisation_id"), Text("class_id")];
    launch_lock_link_for_id => "launch_lock_link" ("id") [Col("target_uri"), Text("custom")] lock Share;
    learning_clients_for_id => "learning_clients" ("id") [Col("company")];
    learning_file_writer_for_id => "learning_file_writer" ("id") [NamedText("organisation_id","org"), Col("edition"),
        Col("manager"), Col("client"), Col("teacher"), Col("premium")];
    library_export_topics_for_template_id => "library_export_topics" ("template_id") [Text("kind"),
        Col("label_de"), Col("label_en")] order ["kind": Asc, "label_de": Asc, "label_en": Asc] limit 51;
    library_templates_for_id => "library_templates" ("id") [Text("building_block_id"),
        Text("building_block_source_id")];
    lifecycle_company_for_id => "lifecycle_company" ("id") [Col("name")] lock Share;
    lifecycle_offer_for_id => "lifecycle_offer" ("id") [Text("id"), Col("status"), Col("lifecycle_version"),
        Col("terms_version"), Text("course_run_id"), Col("title"), Col("description"), Col("customer_name"),
        Col("delivery_type"), Col("location"), Col("time_zone"), Col("terms"), Text("claim_deadline"),
        Int("capacity"), Col("company_internal")] lock Update;
    lifecycle_offer_for_id_details => "lifecycle_offer" ("id") [Col("lifecycle_version")];
    lifecycle_offer_for_id_locked => "lifecycle_offer" ("id") [Col("lifecycle_version"), Text("claim_deadline"),
        Col("status")] lock Update;
    lifecycle_slots_for_job_id => "lifecycle_slots" ("job_id") [Text("id")] limit 50001;
    lifecycle_subjects_for_job_id => "lifecycle_subjects" ("job_id") [Text("topic_id")] limit 50001;
    lifecycle_templates_for_id => "lifecycle_templates" ("id") [Text("owner_organisation_id")] lock Share;
    lw_links_for_id => "lw_links" ("id") [Text("custom"), Col("target_uri")] lock Share;
    market_plans_for_id => "market_plans" ("id") [Text("state")];
    market_write_actions_for_request_id => "market_write_actions" ("request_id") [Text("payload"),
        Text("result")];
    materials_edit_enrolled_for_user_id => "materials_edit_enrolled" ("user_id") [Col("course_content_version")] lock Update;
    messaging_message_keys_for_id => "messaging_message_keys" ("id") [Text("room_id")];
    messaging_rooms_for_id => "messaging_rooms" ("id") [Col("kind")];
    messaging_rooms_for_id_details => "messaging_rooms" ("id") [Col("kind"), Col("title"), Col("description"),
        Big("settings_version")];
    messaging_rooms_for_id_details_kind => "messaging_rooms" ("id") [Col("kind"), Col("owned"),
        Int("retention_hours"), Int("retention_version")];
    messaging_write_generation_for_room_id => "messaging_write_generation" ("room_id") [Col("hidden_generation")] lock Update;
    messaging_write_pins_for_room_id => "messaging_write_pins" ("room_id") [Col("pinned")] lock Update;
    messaging_write_settings_for_id => "messaging_write_settings" ("id") [Int("settings_version")] lock Update;
    notification_published_jobs_for_job_id => "notification_published_jobs" ("job_id") [Col("status"),
        Col("cancelled")];
    operational_presets_for_id => "operational_presets" ("id") [Col("name"), Text("config"), Col("revision"),
        Text("archived_at")];
    order_contacts_for_id => "order_contacts" ("id") [Col("email")];
    order_request_for_id => "order_request" ("id") [Text("organisation_id"), Text("requested_by")];
    package_academy_drafts_for_request_id => "package_academy_drafts" ("request_id") [Col("request_digest"),
        Text("run_id")];
    package_academy_preparation_for_request_id => "package_academy_preparation" ("request_id") [
        Text("course_id"), Col("digest"), Text("item_id")];
    participant_assign_enrolments_for_course_run_id => "participant_assign_enrolments" ("course_run_id") [
        Text("status"), Col("course_content_version")] lock Update;
    participant_invite_prior_for_request_id => "participant_invite_prior" ("request_id") [
        Text("organisation_id"), Text("luminovia_user_id")];
    path_skill_framework_for_id => "path_skill_framework" ("id") [Int("revision"), Col("archived")] lock Update;
    personal_write_availability_for_id => "personal_write_availability" ("id") [Col("version"), Col("kind"),
        Text("starts_at"), Text("ends_at"), Col("time_zone"), Col("notes"), Col("share_with_management")] lock Update;
    personal_write_availability_for_id_details => "personal_write_availability" ("id") [Col("kind"),
        Col("notes"), Col("share_with_management"), Text("starts_at"), Text("ends_at"), Col("time_zone"),
        Col("version")];
    personal_write_availability_for_id_locked => "personal_write_availability" ("id") [Col("version")] lock Update;
    plan_batch_receipts_for_request_id => "plan_batch_receipts" ("request_id") [Col("request_digest"),
        Text("operation_receipts")];
    plan_cat_sessions_for_course_run_id => "plan_cat_sessions" ("course_run_id") [Text("id"), Text("starts_at"),
        Text("ends_at")] limit 61;
    plan_cat_templates_for_id => "plan_cat_templates" ("id") [Col("id")] lock Share;
    plan_learning_lock_class_for_organisation_id => "plan_learning_lock_class" ("organisation_id") [
        Col("meeting_url")] lock Update;
    plan_learning_lock_contact_for_organisation_id => "plan_learning_lock_contact" ("organisation_id") [
        Col("notes")] lock Update;
    plan_ops_dispatch_for_id => "plan_ops_dispatch" ("id") [Text("contact_id")];
    plan_ops_presets_for_id => "plan_ops_presets" ("id") [Text("organisation_id"), Col("revision"), Col("name"),
        Text("config"), Col("archived")];
    plan_ops_templates_for_id => "plan_ops_templates" ("id") [Col("version"), Col("title"), Col("shared"),
        Col("archived"), Text("items")];
    plan_ops_workflow_for_id => "plan_ops_workflow" ("id") [Col("version")] lock Update;
    planner_write_commands_for_request_id => "planner_write_commands" ("request_id") [Col("request_digest"),
        Text("result")];
    planner_write_events_for_id => "planner_write_events" ("id") [Col("title"), Col("description"),
        Col("meeting_url"), Text("starts_at"), Text("ends_at"), Col("time_zone"),
        Named("edit_version","version")];
    planner_write_global_for_id => "planner_write_global" ("id") [Text("id"), Col("title"), Col("description"),
        Col("link_url"), Col("time_zone"), Text("starts_at"), Text("ends_at"), Col("version"), Col("published"),
        Text("archived_at"), Text("updated_at")] lock Update;
    planner_write_links_for_id => "planner_write_links" ("id") [Col("version")] lock Update;
    planner_write_series_for_request_id => "planner_write_series" ("request_id") [Text("id"),
        Col("payload_digest"), Col("created_count")];
    portable_claims_for_job_id => "portable_claims" ("job_id") [Text("id"), Col("display_name"), Col("recorded")] limit 2;
    portable_course_slots_for_course_run_id => "portable_course_slots" ("course_run_id") [Text("starts_at"),
        Text("ends_at"), Col("mode"), Col("platform"), Col("has_venue"), Col("venue_name")] order ["starts_at": Asc, "id": Asc] limit 61;
    portable_jobs_for_id => "portable_jobs" ("id") [Text("id"), Text("course_run_id"), Col("title"),
        Col("description"), Col("customer_name"), Col("delivery_type"), Col("time_zone"), Col("location"),
        Col("terms"), Col("requires_contract"), Text("claim_deadline"), Col("status"), Col("currency"),
        Col("rate_unit"), Text("amount"), Text("total_amount"), Col("company_internal"),
        Col("own_lecturers_only"), Col("capacity_source"), Col("standalone"), Col("quoted"),
        Col("has_components")];
    portable_runs_for_id => "portable_runs" ("id") [Text("id"), Text("template_id"), Col("venue"),
        Col("delivery_type"), Col("time_zone"), Col("teaching_language"), Col("required"), Col("name"),
        Col("overrides_enabled"), Col("mode"), Col("platform"), Col("has_venue"), Col("venue_name")];
    portable_templates_for_id => "portable_templates" ("id") [Col("title"), Col("description"), Col("syllabus"),
        Col("prerequisites"), Col("exam_required"), Col("name"), Text("amount"), Col("currency"),
        Col("rate_unit")];
    price_job_for_id => "price_job" ("id") [Col("terms_version")] lock Update;
    pricing_clients_for_id => "pricing_clients" ("id") [Text("id")];
    pricing_internal_for_id => "pricing_internal" ("id") [Col("company_internal"), Col("currency"),
        Text("amount"), Text("calculation")];
    pricing_jobs_for_id => "pricing_jobs" ("id") [Text("training_components")];
    pricing_jobs_for_id_details => "pricing_jobs" ("id") [Text("id"), Col("capacity"), Col("currency"),
        Col("time_zone"), Col("status"), Col("rate_unit"), Col("terms_version"), Col("delivery_type"),
        Text("organisation_id"), Text("gross_amount"), Text("gross_total_amount"), Text("regular_percent"),
        Text("training_components"), Col("claimed"), Text("platform_share_fixed_total"),
        Text("platform_share_per_teaching_day")];
    pricing_personal_for_id => "pricing_personal" ("id") [Col("currency"), Text("lecturer_net_total_amount"),
        Text("training_snapshot")];
    pricing_visible_policy_for_id => "pricing_visible_policy" ("id") [Col("gross"), Col("policy_version"),
        Col("pricing_mode"), Text("gross_amount"), Text("gross_total_amount"), Col("currency"),
        Text("platform_share_fixed_total"), Text("platform_share_per_teaching_day"),
        Text("platform_percent_override"), Text("platform_percent")];
    profile_reviews_for_lecturer_id => "profile_reviews" ("lecturer_id") [Text("id"), Text("course_run_id"),
        Text("created_at"), Text("updated_at"), Int("rating"), Col("comment"), Int("version"), Col("mine"),
        Col("hidden"), Null("deleted_at",true,Some("deleted")), Col("title"), Text("status"), Col("moderator"),
        Text("reviewer_id"), Col("reason"), Col("premium"), Col("client"), Col("member"), Col("staff"),
        Col("participant"), Col("own_profile")] order ["created_at": Desc, "id": Asc] limit 100;
    receivable_notes_for_id => "receivable_notes" ("id") [Text("amount")];
    receivable_operations_for_request_id => "receivable_operations" ("request_id") [Text("payload"),
        Text("result")];
    release_claims_v2_for_id => "release_claims_v2" ("id") [Col("own"), Col("invoiced"), Col("emergency")];
    release_write_actions_for_request_id => "release_write_actions" ("request_id") [Text("payload"),
        Text("result")];
    release_write_origins_for_room_id => "release_write_origins" ("room_id") [Col("manual"), Col("unknown"),
        Col("assignment")] lock Update;
    removal_account_references_for_target => "removal_account_references" ("target") [Col("constraint_id"),
        Col("key_hash")] limit 50001;
    request_write_recent_for_client_id => "request_write_recent" ("client_id") [Text("id")];
    request_write_roster_for_organisation_id => "request_write_roster" ("organisation_id") [
        Col("organisation_id")] limit 1;
    reservation_contract_prior_for_version_id => "reservation_contract_prior" ("version_id") [
        Text("organisation_id"), Col("shared_with_company"), Col("expected_sha256"), Col("document_ok")];
    roster_people_for_id => "roster_people" ("id") [Col("active"), Col("teacher")];
    roster_scope_for_id => "roster_scope" ("id") [Col("manager"), Col("client"), Col("edition"),
        Text("expires_at")];
    skill_write_requests_for_request_id => "skill_write_requests" ("request_id") [Col("request_hash")];
    staff_accounts_roles_for_user_id => "staff_accounts_roles" ("user_id") [Text("role")] order ["role": Asc];
    staff_finance_subjects_for_id => "staff_finance_subjects" ("id") [Col("display_name")];
    staff_token_meter_for_user_id => "staff_token_meter" ("user_id") [Col("scopes"), Text("expires_at"),
        Null("revoked_at",true,Some("revoked")), Text("window_started_at"), Int("window_requests")] lock Update;
    support_tickets_for_course_run_id => "support_tickets" ("course_run_id") [Text("id")] order ["id": Asc] limit 5;
    table_input_receipts_for_row_key => "table_input_receipts" ("row_key") [Col("fingerprint")];
    timed_draft_for_version_id => "timed_draft" ("version_id") [Col("name")];
    timed_pdf_links_for_version_id => "timed_pdf_links" ("version_id") [Text("id"), Col("audience"),
        Null("removed_at",false,None)] lock Update;
    upload_package_metadata_for_id => "upload_package_metadata" ("id") [Text("id"), Text("owner_id"),
        Text("uploaded_by"), Col("scope"), Col("kind"), Text("room_id"), Text("job_id"), Col("original_name"),
        Col("mime_type"), Col("size_bytes"), Col("status"), Text("client_id"), Text("current_version_id"),
        Text("created_at"), Text("deleted_at"), Col("message_only"), Col("expected_sha256")];
    upload_submission_status_for_id => "upload_submission_status" ("id") [Text("id"), Text("owner_id"),
        Text("uploaded_by"), Col("scope"), Col("kind"), Text("room_id"), Text("job_id"), Col("original_name"),
        Col("mime_type"), Col("size_bytes"), Col("status"), Text("current_version_id"), Text("created_at"),
        Text("deleted_at"), Text("assignment_id"), Col("is_exam"), Col("sha256")];
    website_enquiries_for_course_run_id => "website_enquiries" ("course_run_id") [Text("id")];
    work_venues_for_id => "work_venues" ("id") [Text("organisation_id"), Col("revision"), Text("details"),
        Col("is_default"), Null("archived_at",true,None)];
    ws_edit_attempt_for_request_id => "ws_edit_attempt" ("request_id") [Text("id"), Col("score"), Col("passed"),
        Text("answers"), Col("quiz_version")];
    ws_edit_cert_for_id => "ws_edit_cert" ("id") [Text("user_id")];
    ws_session_facts_for_id => "ws_session_facts" ("id") [Text("starts_at"), Text("ends_at")];
}
keyed! {batch, &[impl AsRef<str>];
    case_schedule_bounded_by_job_id => "case_schedule" ("job_id") [Text("job_id")] limit ROW_BOUND;
    case_sessions_bounded_by_claim_id => "case_sessions" ("claim_id") [Text("claim_id"), Text("ends_at"),
        Null("released_at",true,None), Col("superseded")] limit ROW_BOUND;
    exchange_blocks_bounded_by_organisation_id => "exchange_blocks" ("organisation_id") [Text("lecturer_id")] limit ROW_BOUND;
    exchange_labels_bounded_by_id => "exchange_labels" ("id") [Text("id"), Col("display_name")] limit ROW_BOUND;
    exchange_roster_bounded_by_organisation_id => "exchange_roster" ("organisation_id") [Text("lecturer_id"),
        Text("organisation_id")] limit ROW_BOUND;
    feedback_sessions_bounded_by_course_run_id => "feedback_sessions" ("course_run_id") [Text("course_run_id"), Text("ends_at")] limit ROW_BOUND;
    participant_sessions_bounded_by_course_run_id_details => "participant_sessions" ("course_run_id") [Text("course_run_id"),
        Text("starts_at"), Text("ends_at"), Text("register_status"), Text("state")] limit ROW_BOUND;
    people_scores_bounded_by_lecturer_id => "people_scores" ("lecturer_id") [Text("lecturer_id"), Int("rating")] limit ROW_BOUND;
    people_topics_bounded_by_user_id => "people_topics" ("user_id") [Text("user_id"), Text("id"), Col("label_de"),
        Col("label_en"), Text("kind"), Col("verified"), Text("valid_until")] order ["user_id": Asc, "id": Asc] limit ROW_BOUND;
    pricing_slots_bounded_by_job_id_details => "pricing_slots" ("job_id") [Text("job_id"), Text("starts_at"),
        Text("ends_at")] order ["job_id": Asc, "starts_at": Asc, "id": Asc] limit ROW_BOUND;
    publication_contracts_bounded_by_user_id => "publication_contracts" ("user_id") [Text("user_id"), Text("id"),
        Text("parent_contract_id"), Named("version","contract_version"), Text("status"), Text("effective_from"),
        Text("expires_at"), Null("revoked_at",true,Some("revoked"))] limit ROW_BOUND;
    publication_sources_bounded_by_job_id => "publication_sources" ("job_id") [Text("job_id"), Text("lecturer_id"),
        Text("source")] limit ROW_BOUND;
    receivable_releases_bounded_by_source_claim_id => "receivable_releases" ("source_claim_id") [Text("source_claim_id"),
        Text("released_gross")] limit ROW_BOUND;
    receivable_replacements_bounded_by_claim_id => "receivable_replacements" ("claim_id") [Text("claim_id"), Text("other"),
        Text("first_at"), Text("second_at"), Text("source"), Text("starts_at"), Text("released_at")] limit ROW_BOUND;
    series_items_bounded_by_claim_id => "series_items" ("claim_id") [Text("claim_id"), Text("id"), Col("interim"),
        Col("number"), Col("status"), Text("series_approval_id")] limit ROW_BOUND;
    series_repayments_bounded_by_correction_id => "series_repayments" ("correction_id") [Text("correction_id"), Text("id"),
        Text("amount"), Text("received_on"), Col("reference"), Text("recorded_at"), Text("voided_at"),
        Col("void_note")] order ["received_on": Asc, "id": Asc] limit ROW_BOUND;
    spend_ledger_bounded_by_organisation_id => "spend_ledger" ("organisation_id") [Text("organisation_id"), Col("currency"),
        Text("accepted_at"), Text("gross_total_amount")] limit ROW_BOUND;
    spend_teachers_bounded_by_job_id => "spend_teachers" ("job_id") [Text("job_id"), Text("teacher"), Col("display_name")] order ["job_id": Asc, "created_at": Asc, "id": Asc] limit ROW_BOUND;
    archives_attachments_for_many_id => "archives_attachments" ("id") [Text("id"), Col("original_name"),
        Col("mime_type"), Big("size_bytes")];
    archives_reactions_for_many_message_id => "archives_reactions" ("message_id") [Text("message_id"),
        Col("emoji")];
    assessment_bank_for_many_id => "assessment_bank" ("id") [Text("id"), Col("revision"), Text("content"),
        Col("topic"), Col("difficulty"), Col("archived"), Col("own")] limit 21;
    change_courses_for_many_id => "change_courses" ("id") [Text("id"), Null("archived_at",false,Some("live")),
        Col("enrolled"), Col("active"), Col("completed"), Col("premium"), Col("certificates"), Col("attempts"),
        Col("documents"), Col("exam"), Col("ready")] limit 50001;
    change_offer_slots_for_many_job_id => "change_offer_slots" ("job_id") [Text("job_id"),
        Text("course_session_id"), Text("starts_at"), Text("ends_at")] limit 50001;
    change_slots_for_many_course_run_id => "change_slots" ("course_run_id") [Text("course_run_id"), Text("id"),
        Text("starts_at"), Text("ends_at"), Col("attendance"), Col("history"), Col("evidence"), Col("delivery"),
        Col("foreign_job")] limit 50001;
    change_staffing_for_many_job_id => "change_staffing" ("job_id") [Text("job_id")] limit 50001;
    create_job_known_for_many_id => "create_job_known" ("id") [Text("id")];
    exchange_clients_for_many_id => "exchange_clients" ("id") [Text("id")];
    history_mentions_for_many_id => "history_mentions" ("id") [Text("id"), Text("user_id"), Col("display_name")] order ["display_name": Asc, "user_id": Asc];
    history_parents_for_many_child_id => "history_parents" ("child_id") [Text("child_id"), Text("id"),
        Text("room_id"), Col("sender_name"), Col("ciphertext")];
    library_assignments_for_many_job_id => "library_assignments" ("job_id") [Text("job_id"), Text("lecturer_id"),
        Col("display_name")] order ["job_id": Asc, "lecturer_id": Asc] limit 10001;
    library_customers_for_many_id => "library_customers" ("id") [Text("id"), Col("name"), Text("archived_at")];
    library_topics_for_many_template_id => "library_topics" ("template_id") [Text("template_id"),
        Text("topic_id")] order ["template_id": Asc, "topic_id": Asc] limit 10001;
    notice_chats_for_many_id => "notice_chats" ("id") [Text("id"), Text("room_id"), Col("title"), Text("run_id"),
        Col("course")];
    notice_job_access_for_many_id => "notice_job_access" ("id") [Text("id")];
    notice_offers_for_many_id => "notice_offers" ("id") [Text("id"), Col("title"), Col("status"),
        Text("claim_deadline"), Null("urgent_reopened_at",true,Some("urgent"))];
    notice_orders_for_many_id => "notice_orders" ("id") [Text("id"), Text("request_id"), Text("linked_id"),
        Col("request_title"), Col("job_title"), Col("job_status"), Col("assignment_status")];
    notice_replacement_slots_for_many_id => "notice_replacement_slots" ("id") [Text("id"), Text("starts_at"),
        Text("ends_at")];
    notice_replacements_for_many_id => "notice_replacements" ("id") [Text("id"), Col("title"), Col("status"),
        Col("assignment"), Col("job_status"), Col("lifecycle_version"), Col("job_version"), Col("involved"),
        Col("manager"), Col("teacher"), Col("unblocked"), Col("invited"), Col("invoiced"), Col("assigned"),
        Col("emergency"), Col("rejected")];
    notice_run_events_for_many_id => "notice_run_events" ("id") [Col("source"), Text("id"), Text("run_id"),
        Text("related"), Col("flag"), Col("title")];
    notice_start_for_many_id => "notice_start" ("id") [Text("id"), Col("title"), Text("run_id")];
    oversight_dispatch_for_many_id => "oversight_dispatch" ("id") [Text("id"), Text("status"),
        Col("delivery_class_bound"), Col("placed")];
    path_lock_run_for_many_id => "path_lock_run" ("id") [Col("id")] order ["id": Asc] lock Share;
    paths_evidence_for_many_entry_id => "paths_evidence" ("entry_id") [Text("entry_id"), Int("revision"),
        Text("version_id"), Col("original_name")] order ["original_name": Asc, "version_id": Asc];
    pricing_internal_for_many_id => "pricing_internal" ("id") [Text("id"), Col("company_internal"),
        Col("confirmed"), Col("multiple_claims"), Col("time_zone"), Text("amount"), Text("calculation")] order ["id": Asc];
    relay_due_choices_for_many_id => "relay_due_choices" ("id") [Text("id"), Col("email_enabled"),
        Col("version"), Col("recipient_roles"), Col("verified"), Col("active"), Col("reminders"),
        Col("push_enabled"), Text("email_choice"), Text("push_choice")];
    request_materials_for_many_id => "request_materials" ("id") [Text("id"), Col("original_name"), Col("sha256")] order ["original_name": Asc, "id": Asc] limit 20;
    request_write_topics_for_many_id => "request_write_topics" ("id") [Col("id")];
    resource_comments_for_many_job_id => "resource_comments" ("job_id") [Text("id")] order ["id": Asc] limit 50001;
    submission_lock_claim_for_many_id => "submission_lock_claim" ("id") [Col("id")] order ["id": Asc] lock Update;
}

#[test]
fn keyed_reads_bind_values_and_preserve_scope() {
    let key = "opaque-key";
    let locked = forum_lock_category_for_id(key);
    assert_eq!(locked.1.0.0.len(), 1);
    assert!(!locked.0.as_ref().contains(key));
    assert!(locked.0.as_ref().ends_with("FOR SHARE"));
    let named = learning_file_writer_for_id(key);
    assert!(
        named
            .0
            .as_ref()
            .contains(r#"CAST("organisation_id" AS text) AS "org""#)
    );
    let empty = change_staffing_for_many_job_id(&[] as &[&str]);
    let batch = change_staffing_for_many_job_id(&[key, "other"]);
    assert_eq!(empty.0.as_ref(), batch.0.as_ref());
    assert_eq!(batch.1.0.0.len(), 2);
    assert!(!batch.0.as_ref().contains(key));
    assert!(batch.0.as_ref().ends_with("LIMIT $2"));
}

#[test]
fn bounded_reads_keep_the_overflow_row_and_lock_after_the_limit() {
    let prices = pricing_accepted_bounded_by_job_id("opaque-key");
    assert_eq!(prices.1.0.0.len(), 2);
    assert_eq!(
        prices.1.0.0[1],
        sea_query::Value::from(super::MAX_PAYMENTS as u64 + 1)
    );
    assert!(prices.0.as_ref().ends_with("LIMIT $2"));
    assert!(
        correct_offer_links()
            .0
            .as_ref()
            .ends_with("LIMIT $1 FOR UPDATE")
    );
    let scores = people_instructor_scores_bounded();
    assert_eq!(scores.1.0.0, vec![sea_query::Value::from(ROW_BOUND)]);
    assert!(scores.0.as_ref().ends_with("LIMIT $1"));
}
