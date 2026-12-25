use super::DeclEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::Config;

pub(super) const ENTRIES: &[(&str, &str)] = &[
    ("company_lecturer_blocks", "CompanyLecturerBlocksResponse"),
    (
        "company_lecturer_decisions",
        "Array<CompanyLecturerDecisionItemResponse>",
    ),
    (
        "company_lecturer_feedback",
        "CompanyLecturerFeedbackResponse",
    ),
    ("company_lecturer_roster", "CompanyLecturerRosterResponse"),
    ("company_lms_activation", "CompanyLmsActivationResponse"),
    (
        "company_monthly_accepted_spending",
        "Array<CompanyMonthlySpendingItemResponse>",
    ),
    (
        "company_monthly_spending_window",
        "Array<CompanyMonthlySpendingItemResponse>",
    ),
    (
        "company_participant_access",
        "CompanyParticipantAccessResponse",
    ),
    (
        "company_participant_assignable_courses",
        "CompanyParticipantAssignableCoursesResponse",
    ),
    (
        "company_participant_history",
        "CompanyParticipantHistoryResponse",
    ),
    (
        "company_participant_overview",
        "CompanyParticipantOverviewResponse",
    ),
    (
        "company_participants",
        "Array<CompanyParticipantItemResponse>",
    ),
    (
        "company_premium_settings",
        "Array<CompanyPremiumSettingItemResponse>",
    ),
    (
        "company_rejected_lecturers",
        "Array<CompanyRejectedLecturerItemResponse>",
    ),
    (
        "configure_compensation_policy",
        "ConfigureCompensationPolicyResponse",
    ),
    ("configure_learning_program_curriculum", "number"),
    ("confirm_course_closeout", "CourseCloseoutResponse"),
    ("confirm_customer_delivery", "DeliverySessionResponse"),
    (
        "contact_visibility_preferences",
        "ContactVisibilityPreferencesResponse",
    ),
    ("contract_records", "Array<ContractRecordItemResponse>"),
    (
        "contract_registration_candidates",
        "Array<ContractRegistrationCandidateResponse>",
    ),
    ("control_center", "ControlCenterResponse"),
    ("copy_training_course", "CopyTrainingCourseResponse"),
    ("course_assignment_action", "CourseAssignmentActionResponse"),
    ("course_assignments", "CourseAssignmentsResponse"),
    (
        "course_card_readiness",
        "Array<CourseCardReadinessItemResponse>",
    ),
    (
        "course_catalogue_json_apply",
        "CourseCatalogueJsonApplyResponse",
    ),
    ("course_chat_protection", "CourseChatProtectionResponse"),
    ("course_closeout", "CourseCloseoutResponse"),
    (
        "course_closeout_followups",
        "CourseCloseoutFollowupsResponse",
    ),
    ("course_completion_policy", "CourseCompletionPolicyResponse"),
    ("course_completion_policy_action", "number"),
    ("course_completion_status", "CourseCompletionStatusResponse"),
    ("course_content_action", "CourseContentStudioResponse"),
    ("course_content_studio", "CourseContentStudioResponse"),
    ("course_creator_draft_action", "CourseCreatorDraftResponse"),
    ("course_creator_drafts", "Array<CourseCreatorDraftResponse>"),
    (
        "course_enrolment_candidates",
        "Array<CourseEnrolmentCandidateItemResponse>",
    ),
    ("course_enrolments", "Array<CourseEnrolmentItemResponse>"),
    (
        "course_evaluation_comments",
        "CourseEvaluationCommentsResponse",
    ),
    ("course_evaluations", "CourseEvaluationsResponse"),
    ("course_exam_state", "CourseExamStateResponse | null"),
    ("course_gradebook", "CourseGradebookResponse"),
    (
        "course_gradebook_export",
        "Array<CourseGradebookExportItemResponse>",
    ),
    ("course_gradebook_history", "CourseGradebookHistoryResponse"),
    (
        "course_json_batch_existing",
        "Record<string, Array<CourseJsonBatchExistingCandidateResponse>>",
    ),
    ("course_json_export", "CourseJsonExportResponse"),
    ("course_peer_feedback", "CoursePeerFeedbackResponse"),
    ("course_peer_feedback_action", "boolean"),
    (
        "course_peer_feedback_attachment",
        "CoursePeerFeedbackAttachmentResponse",
    ),
    (
        "course_json_lecturer_candidates",
        "Array<CourseJsonLecturerCandidateResponse>",
    ),
    (
        "course_json_marketplace_lecturer_candidates",
        "Array<CourseJsonLecturerCandidateResponse>",
    ),
    ("course_lesson_log_detail", "CourseLessonLogDetailResponse"),
    ("course_lesson_log_list", "CourseLessonLogListResponse"),
    ("course_library", "CourseLibraryResponse | null"),
    (
        "course_lti_ags_grades",
        "Array<CourseLtiAgsGradeItemResponse>",
    ),
    ("course_lti_tools", "CourseLtiToolsResponse"),
    (
        "course_offer_publication_preview",
        "CourseOfferPublicationPreviewResponse",
    ),
    ("course_readiness", "Array<CourseReadinessItemResponse>"),
    (
        "course_readiness_overview",
        "Array<CourseReadinessOverviewItemResponse>",
    ),
    ("course_run_job_defaults", "CourseRunJobDefaultsResponse"),
    (
        "course_series_classes",
        "Array<CourseSeriesClassItemResponse>",
    ),
    ("course_series_for_run", "CourseSeriesForRunResponse | null"),
    ("course_session_register", "CourseSessionRegisterResponse"),
    ("course_start_planning", "CourseStartPlanningResponse"),
    ("course_submissions", "CourseSubmissionsResponse"),
    (
        "course_template_planning_budget",
        "CourseTemplatePlanningBudgetResponse | null",
    ),
    ("course_text_exam", "CourseTextExamResponse"),
    ("course_text_exam_action", "number"),
    (
        "course_text_exam_grade_export",
        "CourseTextExamGradeExportResponse",
    ),
    (
        "course_weighted_gradebook",
        "CourseWeightedGradebookResponse",
    ),
    (
        "course_weighted_gradebook_command",
        "CourseWeightedGradebookCommandResponse",
    ),
    ("course_withdrawal_window", "CourseWithdrawalWindowResponse"),
    ("course_workspace", "CourseWorkspaceResponse"),
    ("course_workspace_action", "CourseWorkspaceActionResponse"),
    (
        "course_workspace_navigation",
        "CourseWorkspaceNavigationResponse",
    ),
    (
        "course_xapi_delivery_monitor",
        "CourseXapiDeliveryMonitorResponse | null",
    ),
    ("course_xapi_statements", "CourseXapiStatementsResponse"),
    ("create_accounting_export", "CreateAccountingExportResponse"),
    ("create_capacity_job", "string"),
    ("create_commission_job", "string"),
    ("create_course_run_job", "string"),
    ("create_job", "string"),
    (
        "create_my_personal_event_series",
        "CreateMyPersonalEventSeriesResponse",
    ),
    ("create_training_offer_from_preset", "string"),
    (
        "dashboard_next_course_preparation",
        "DashboardNextCoursePreparationResponse | null",
    ),
    ("dashboard_preferences", "DashboardPreferencesResponse"),
    ("delete_chat_archive", "DeleteChatArchiveResponse"),
    ("delete_course_review", "null"),
    ("deletion_contact_choices", "DeletionContactChoicesResponse"),
    ("delivery_history", "DeliveryHistoryResponse"),
    ("delivery_preferences", "DeliveryPreferencesResponse"),
    ("delivery_session", "DeliverySessionResponse"),
    ("delivery_sessions", "DeliverySessionsResponse"),
    ("document_discovery", "DocumentDiscoveryResponse"),
    ("document_index", "DocumentIndexResponse | null"),
    ("duplicate_course_run", "string"),
    (
        "edit_message_with_mentions",
        "EditMessageWithMentionsResponse",
    ),
    ("enquiry_context", "EnquiryContextResponse"),
    ("enquiry_detail", "EnquiryDetailResponse"),
    ("enquiry_inbox", "EnquiryInboxResponse"),
    ("enrol_learning_program", "null"),
    ("escalate_training_issue", "EscalateTrainingIssueResponse"),
    (
        "expense_receipt_download",
        "ExpenseReceiptDownloadResponse | null",
    ),
    (
        "export_admin_audit_events",
        "ExportAdminAuditEventsResponse",
    ),
    ("export_chat_archive", "ExportChatArchiveResponse"),
    ("export_my_calendar", "Array<ExportMyCalendarItemResponse>"),
    ("finance_earnings", "Array<FinanceEarningsItemResponse>"),
    (
        "finance_earnings_export",
        "Array<FinanceEarningsExportItemResponse>",
    ),
    (
        "finance_earnings_snapshot",
        "Array<FinanceEarningsItemResponse>",
    ),
    ("finance_forecast", "FinanceForecastResponse"),
    (
        "finance_pending_invoice_exceptions",
        "Array<FinancePendingInvoiceExceptionItemResponse>",
    ),
    ("forum_posts", "Array<ForumPostItemResponse>"),
    ("forum_quote", "string"),
    ("forum_reports", "Array<ForumReportItemResponse>"),
    ("forum_thread", "ForumThreadResponse"),
    (
        "forum_threads_list",
        "Array<ForumThreadSummaryItemResponse>",
    ),
    ("get_mail_configuration", "GetMailConfigurationResponse"),
    (
        "get_my_calendar_color_preferences",
        "GetMyCalendarColorPreferencesResponse",
    ),
    ("get_welcome_progress", "GetWelcomeProgressResponse"),
    ("global_calendar_events", "GlobalCalendarEventsResponse"),
    ("import_chat_archive", "ImportChatArchiveResponse"),
    ("import_course_exam_grades", "number"),
    ("import_course_json", "ImportCourseJsonResponse"),
    ("import_course_json_batch_item", "ImportCourseJsonResponse"),
    ("import_my_calendar", "ImportMyCalendarResponse"),
    ("import_table_row", "boolean"),
    ("import_training_blocks", "ImportTrainingBlocksResponse"),
    (
        "internal_course_price",
        "InternalCoursePriceResponse | null",
    ),
];

// ---------------------------------------------------------------------------
// 1. Company Lecturer, LMS, Participants & Compensation
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerBlockRowResponse")]
struct CompanyLecturerBlockRowResponse {
    lecturer_id: String,
    display_name: String,
    blocked: bool,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerBlocksResponse")]
struct CompanyLecturerBlocksResponse {
    organisation_id: String,
    can_write: bool,
    rows: Vec<CompanyLecturerBlockRowResponse>,
    more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerDecisionItemResponse")]
struct CompanyLecturerDecisionItemResponse {
    claim_id: String,
    lecturer_id: String,
    lecturer_name: String,
    status: String,
    deadline: String,
    can_reject: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackDirectoryItemResponse")]
struct CompanyLecturerFeedbackDirectoryItemResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackDirectoryResponse")]
struct CompanyLecturerFeedbackDirectoryResponse {
    lecturers: Vec<CompanyLecturerFeedbackDirectoryItemResponse>,
    next: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackProfileResponse")]
struct CompanyLecturerFeedbackProfileResponse {
    id: String,
    display_name: String,
    teaching_minutes: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackQualificationResponse")]
struct CompanyLecturerFeedbackQualificationResponse {
    id: String,
    label_de: String,
    label_en: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackReviewResponse")]
struct CompanyLecturerFeedbackReviewResponse {
    id: String,
    rater_role: String,
    score: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerFeedbackDetailResponse")]
struct CompanyLecturerFeedbackDetailResponse {
    lecturer: CompanyLecturerFeedbackProfileResponse,
    qualifications: Vec<CompanyLecturerFeedbackQualificationResponse>,
    reviews: Vec<CompanyLecturerFeedbackReviewResponse>,
    next: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "CompanyLecturerFeedbackResponse")]
enum CompanyLecturerFeedbackResponse {
    Directory(CompanyLecturerFeedbackDirectoryResponse),
    Detail(CompanyLecturerFeedbackDetailResponse),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerRosterPersonResponse")]
struct CompanyLecturerRosterPersonResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLecturerRosterResponse")]
struct CompanyLecturerRosterResponse {
    members: Vec<CompanyLecturerRosterPersonResponse>,
    candidates: Vec<CompanyLecturerRosterPersonResponse>,
    can_add: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyLmsActivationResponse")]
struct CompanyLmsActivationResponse {
    entitled: bool,
    active: bool,
    delegated: bool,
    version: i32,
    can_delegate: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyMonthlySpendingItemResponse")]
struct CompanyMonthlySpendingItemResponse {
    organisation_id: String,
    organisation_name: String,
    time_zone: String,
    currency: String,
    month_start: String,
    gross_amount: f64,
    claim_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantAccessResponse")]
struct CompanyParticipantAccessResponse {
    organisation_id: String,
    premium_enabled: bool,
    standard_enabled: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantAssignableCourseItemResponse")]
struct CompanyParticipantAssignableCourseItemResponse {
    run_id: String,
    title: String,
    time_zone: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantAssignableCoursesResponse")]
struct CompanyParticipantAssignableCoursesResponse {
    items: Vec<CompanyParticipantAssignableCourseItemResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantHistoryItemResponse")]
struct CompanyParticipantHistoryItemResponse {
    id: String,
    kind: String,
    occurred_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantHistoryResponse")]
struct CompanyParticipantHistoryResponse {
    items: Vec<CompanyParticipantHistoryItemResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantOverviewItemResponse")]
struct CompanyParticipantOverviewItemResponse {
    run_id: String,
    title: String,
    time_zone: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    status: Option<String>,
    session_count: usize,
    present_count: usize,
    absent_count: usize,
    excused_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantOverviewResponse")]
struct CompanyParticipantOverviewResponse {
    items: Vec<CompanyParticipantOverviewItemResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyParticipantItemResponse")]
struct CompanyParticipantItemResponse {
    user_id: String,
    luminovia_user_id: String,
    display_name: String,
    joined_at: String,
    version: i32,
    company_reference: Option<String>,
    class_id: Option<String>,
    class_name: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyPremiumSettingItemResponse")]
struct CompanyPremiumSettingItemResponse {
    organisation_id: String,
    enabled: bool,
    version: i32,
    updated_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CompanyRejectedLecturerItemResponse")]
struct CompanyRejectedLecturerItemResponse {
    claim_id: String,
    lecturer_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ConfigureCompensationPolicyResponse")]
struct ConfigureCompensationPolicyResponse {
    can_manage_gross: bool,
    can_manage_client_memberships: bool,
    can_request: bool,
    policy_configured: bool,
    #[ts(optional = nullable)]
    regular_lecturer_percent: Option<f64>,
    #[ts(optional = nullable)]
    senior_lecturer_percent: Option<f64>,
    #[ts(optional)]
    policy_version: Option<i32>,
    #[ts(optional)]
    can_manage_own_course_pricing: Option<bool>,
}

// ---------------------------------------------------------------------------
// 2. Contact, Contracts, Control Center & Course Copy
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ContactVisibilityPreferencesResponse")]
struct ContactVisibilityPreferencesResponse {
    email_address: Option<String>,
    phone_number: Option<String>,
    can_share: bool,
    phone_visible: bool,
    email_visible: bool,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ContractRecordItemResponse")]
struct ContractRecordItemResponse {
    version: i32,
    id: Option<String>,
    user_id: Option<String>,
    user_name: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    parent_contract_id: Option<String>,
    status: Option<String>,
    document_version_id: Option<String>,
    document_id: Option<String>,
    sha256: Option<String>,
    effective_from: Option<String>,
    expires_at: Option<String>,
    acknowledged_at: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ContractRegistrationCandidateDetailResponse")]
struct ContractRegistrationCandidateDetailResponse {
    user_id: String,
    document_id: String,
    version_id: String,
    file_name: String,
    sha256: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ContractRegistrationCandidateSummaryResponse")]
struct ContractRegistrationCandidateSummaryResponse {
    version_id: String,
    file_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "ContractRegistrationCandidateResponse")]
enum ContractRegistrationCandidateResponse {
    Detail(ContractRegistrationCandidateDetailResponse),
    Summary(ContractRegistrationCandidateSummaryResponse),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterUnstaffedItemResponse")]
struct ControlCenterUnstaffedItemResponse {
    id: String,
    title: String,
    customer_name: String,
    starts_at: String,
    open_positions: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterMissingDocumentItemResponse")]
struct ControlCenterMissingDocumentItemResponse {
    id: String,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterCancellationItemResponse")]
struct ControlCenterCancellationItemResponse {
    id: String,
    job_id: String,
    title: String,
    lecturer_id: String,
    event_type: String,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterOverdueTaskItemResponse")]
struct ControlCenterOverdueTaskItemResponse {
    id: String,
    title: String,
    due_at: String,
    state: String,
    assignee_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterRequestItemResponse")]
struct ControlCenterRequestItemResponse {
    id: String,
    organisation_id: String,
    organisation_name: String,
    title: String,
    status: String,
    job_id: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterExpiringContractItemResponse")]
struct ControlCenterExpiringContractItemResponse {
    id: String,
    user_id: String,
    expires_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterExpiringQualificationItemResponse")]
struct ControlCenterExpiringQualificationItemResponse {
    user_id: String,
    topic_id: String,
    label_de: String,
    label_en: String,
    valid_until: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterPreparationItemResponse")]
struct ControlCenterPreparationItemResponse {
    run_id: String,
    total: i64,
    complete: i64,
    customer_visible: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterQualityItemResponse")]
struct ControlCenterQualityItemResponse {
    run_id: String,
    responses: i64,
    average_rating: Option<f64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ControlCenterResponse")]
struct ControlCenterResponse {
    from: String,
    until: String,
    time_zone: String,
    unstaffed: Vec<ControlCenterUnstaffedItemResponse>,
    missing_documents: Vec<ControlCenterMissingDocumentItemResponse>,
    cancellations: Vec<ControlCenterCancellationItemResponse>,
    overdue_tasks: Vec<ControlCenterOverdueTaskItemResponse>,
    requests: Vec<ControlCenterRequestItemResponse>,
    contracts_expiring: Vec<ControlCenterExpiringContractItemResponse>,
    qualifications_expiring: Vec<ControlCenterExpiringQualificationItemResponse>,
    preparation: Vec<ControlCenterPreparationItemResponse>,
    quality: Vec<ControlCenterQualityItemResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CopyTrainingCourseOptionResponse")]
struct CopyTrainingCourseOptionResponse {
    id: String,
    title: String,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CopyTrainingCourseSessionPreviewResponse")]
struct CopyTrainingCourseSessionPreviewResponse {
    starts_at: String,
    ends_at: String,
    #[serde(rename = "override")]
    r#override: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CopyTrainingCourseOfferPreviewResponse")]
struct CopyTrainingCourseOfferPreviewResponse {
    title: Value,
    currency: Value,
    base_total: Value,
    requirements: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CopyTrainingCoursePreviewResponse")]
struct CopyTrainingCoursePreviewResponse {
    source_run_id: String,
    organisation_id: Option<String>,
    time_zone: String,
    teaching_language: Option<String>,
    title: String,
    sessions: Vec<CopyTrainingCourseSessionPreviewResponse>,
    structured_delivery: bool,
    preparation_count: usize,
    material_count: usize,
    contact: bool,
    offer: Option<CopyTrainingCourseOfferPreviewResponse>,
    revision: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CopyTrainingCourseSaveResponse")]
struct CopyTrainingCourseSaveResponse {
    course_run_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "CopyTrainingCourseResponse")]
enum CopyTrainingCourseResponse {
    Options(Vec<CopyTrainingCourseOptionResponse>),
    Preview(Box<CopyTrainingCoursePreviewResponse>),
    Save(CopyTrainingCourseSaveResponse),
}

// ---------------------------------------------------------------------------
// 3. Course Assignments, Readiness, Closeout, Completion & Content Studio
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentActionResponse")]
struct CourseAssignmentActionResponse {
    id: String,
    #[ts(optional)]
    imported: Option<usize>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsRubricLevelResponse")]
struct CourseAssignmentsRubricLevelResponse {
    label: String,
    points: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsRubricCriterionResponse")]
struct CourseAssignmentsRubricCriterionResponse {
    label: String,
    levels: Vec<CourseAssignmentsRubricLevelResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsListItemResponse")]
struct CourseAssignmentsListItemResponse {
    id: String,
    title: String,
    due_at: String,
    published_version: Option<i32>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsExtensionResponse")]
struct CourseAssignmentsExtensionResponse {
    user_id: String,
    version: i32,
    due_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsTeamResponse")]
struct CourseAssignmentsTeamResponse {
    id: String,
    title: String,
    due_at: Option<String>,
    version: i32,
    max_attempts: Option<i32>,
    rubric: Option<Vec<CourseAssignmentsRubricCriterionResponse>>,
    locked: bool,
    member_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsAttemptReviewResponse")]
struct CourseAssignmentsAttemptReviewResponse {
    state: String,
    version: i32,
    scores: Vec<i32>,
    feedback: String,
    private_note: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsAttemptResponse")]
struct CourseAssignmentsAttemptResponse {
    id: String,
    user_id: String,
    display_name: String,
    attempt_no: i32,
    file_version_id: String,
    file_name: String,
    submitted_at: String,
    team_title: Option<String>,
    rubric_version: i32,
    import_eligible: Option<bool>,
    rubric: Vec<CourseAssignmentsRubricCriterionResponse>,
    review: Option<CourseAssignmentsAttemptReviewResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsDetailResponse")]
struct CourseAssignmentsDetailResponse {
    assignment_id: String,
    version: i32,
    title: String,
    instructions: String,
    due_at: String,
    max_attempts: i32,
    rubric: Vec<CourseAssignmentsRubricCriterionResponse>,
    published_version: Option<i32>,
    can_submit: bool,
    effective_due_at: String,
    extensions: Vec<CourseAssignmentsExtensionResponse>,
    teams: Vec<CourseAssignmentsTeamResponse>,
    attempts: Vec<CourseAssignmentsAttemptResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseAssignmentsResponse")]
struct CourseAssignmentsResponse {
    can_manage: bool,
    assignments: Vec<CourseAssignmentsListItemResponse>,
    detail: Option<CourseAssignmentsDetailResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCardReadinessItemResponse")]
struct CourseCardReadinessItemResponse {
    id: String,
    title: String,
    percentage: usize,
    applicable_count: usize,
    completed_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCatalogueJsonApplyResponse")]
struct CourseCatalogueJsonApplyResponse {
    kind: String,
    id: String,
    revision: String,
    editable: Vec<String>,
    values: BTreeMap<String, Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseChatProtectionToggleResponse")]
struct CourseChatProtectionToggleResponse {
    enabled: bool,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseChatProtectionResponse")]
struct CourseChatProtectionResponse {
    global: Option<CourseChatProtectionToggleResponse>,
    company: Option<CourseChatProtectionToggleResponse>,
    global_enforced: bool,
    can_write: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutItemResponse")]
struct CourseCloseoutItemResponse {
    kind: String,
    person_id: String,
    person: String,
    session_id: Option<String>,
    session_start: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutStaffResponse")]
struct CourseCloseoutStaffResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutFollowupTaskResponse")]
struct CourseCloseoutFollowupTaskResponse {
    task_id: String,
    state: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutResponse")]
struct CourseCloseoutResponse {
    can_close: bool,
    review_token: String,
    items: Vec<CourseCloseoutItemResponse>,
    staff: Vec<CourseCloseoutStaffResponse>,
    confirmed_at: Option<String>,
    followups: BTreeMap<String, CourseCloseoutFollowupTaskResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutFollowupItemResponse")]
struct CourseCloseoutFollowupItemResponse {
    id: String,
    title: String,
    course_title: String,
    state: String,
    due_at: Option<String>,
    time_zone: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutFollowupsCursorResponse")]
struct CourseCloseoutFollowupsCursorResponse {
    at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCloseoutFollowupsResponse")]
struct CourseCloseoutFollowupsResponse {
    items: Vec<CourseCloseoutFollowupItemResponse>,
    next_cursor: Option<CourseCloseoutFollowupsCursorResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionPolicyHeadResponse")]
struct CourseCompletionPolicyHeadResponse {
    version: i32,
    attendance_percent: i32,
    assignment_id: Option<String>,
    competency_pin: Option<i32>,
    competency_id: Option<String>,
    minimum_level_id: Option<String>,
    lecturer_verification: bool,
    target_at: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionPolicyFrameworkResponse")]
struct CourseCompletionPolicyFrameworkResponse {
    pin_version: i32,
    title: Value,
    competencies: Option<Value>,
    levels: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionPolicyAssignmentResponse")]
struct CourseCompletionPolicyAssignmentResponse {
    id: String,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionPolicyResponse")]
struct CourseCompletionPolicyResponse {
    head: Option<CourseCompletionPolicyHeadResponse>,
    framework: Option<CourseCompletionPolicyFrameworkResponse>,
    assignments: Vec<CourseCompletionPolicyAssignmentResponse>,
    can_manage: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionStatusExceptionResponse")]
struct CourseCompletionStatusExceptionResponse {
    accepted: bool,
    revision: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionStatusAssignmentResponse")]
struct CourseCompletionStatusAssignmentResponse {
    title: String,
    met: bool,
    exception: CourseCompletionStatusExceptionResponse,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionStatusCompetencyResponse")]
struct CourseCompletionStatusCompetencyResponse {
    title: String,
    minimum_level: String,
    met: bool,
    exception: CourseCompletionStatusExceptionResponse,
    review_available: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionStatusPolicyResponse")]
struct CourseCompletionStatusPolicyResponse {
    version: i32,
    attendance_percent: i32,
    assignment: Option<CourseCompletionStatusAssignmentResponse>,
    competency: Option<CourseCompletionStatusCompetencyResponse>,
    verification: Option<CourseCompletionStatusExceptionResponse>,
    target_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCompletionStatusResponse")]
struct CourseCompletionStatusResponse {
    enrolment_completed: bool,
    session_count: usize,
    ended_count: usize,
    verified_count: usize,
    ends_at: Option<String>,
    quiz_version: Option<i32>,
    quiz_passed: bool,
    reverify_required: bool,
    state: String,
    rule_version: i32,
    #[ts(optional)]
    policy: Option<CourseCompletionStatusPolicyResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentBodyResponse")]
struct CourseContentBodyResponse {
    #[serde(rename = "type")]
    r#type: String,
    content: Vec<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentBlockResponse")]
struct CourseContentBlockResponse {
    id: String,
    kind: String,
    title: String,
    text: String,
    #[ts(optional)]
    answer: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentLessonResponse")]
struct CourseContentLessonResponse {
    id: String,
    title: String,
    objectives: String,
    duration_minutes: i32,
    body: CourseContentBodyResponse,
    #[ts(optional)]
    archived: Option<bool>,
    #[ts(optional)]
    material_ids: Option<Vec<String>>,
    #[ts(optional)]
    blocks: Option<Vec<CourseContentBlockResponse>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentModuleResponse")]
struct CourseContentModuleResponse {
    id: String,
    title: String,
    description: String,
    lessons: Vec<CourseContentLessonResponse>,
    #[ts(optional)]
    archived: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentCurriculumResponse")]
struct CourseContentCurriculumResponse {
    modules: Vec<CourseContentModuleResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentVersionSummaryResponse")]
struct CourseContentVersionSummaryResponse {
    version: i32,
    published_at: String,
    module_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentReviewResponse")]
struct CourseContentReviewResponse {
    state: String,
    publish_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseContentStudioResponse")]
struct CourseContentStudioResponse {
    can_edit: bool,
    published_version: i32,
    published_at: Option<String>,
    draft_version: i32,
    draft_base_version: i32,
    draft_content: Option<CourseContentCurriculumResponse>,
    versions: Vec<CourseContentVersionSummaryResponse>,
    #[ts(optional = nullable)]
    review: Option<CourseContentReviewResponse>,
    published_content: CourseContentCurriculumResponse,
}

// ---------------------------------------------------------------------------
// 4. Creator Drafts, Enrolments, Evaluations, Exams & Gradebook
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseCreatorDraftResponse")]
struct CourseCreatorDraftResponse {
    id: String,
    revision: i32,
    updated_at: String,
    title: String,
    from_enquiry: bool,
    state: String,
    course_run_id: Option<String>,
    next_action: Option<String>,
    payload: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEnrolmentCandidateItemResponse")]
struct CourseEnrolmentCandidateItemResponse {
    user_id: String,
    display_name: String,
    luminovia_user_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEnrolmentItemResponse")]
struct CourseEnrolmentItemResponse {
    user_id: String,
    display_name: String,
    status: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationCommentItemResponse")]
struct CourseEvaluationCommentItemResponse {
    id: String,
    comment: String,
    score: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationCommentsResponse")]
struct CourseEvaluationCommentsResponse {
    items: Vec<CourseEvaluationCommentItemResponse>,
    next: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationTargetResponse")]
struct CourseEvaluationTargetResponse {
    rater_role: String,
    subject_kind: String,
    subject_id: String,
    label: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationMineResponse")]
struct CourseEvaluationMineResponse {
    rater_role: String,
    subject_kind: String,
    subject_id: String,
    label: String,
    score: i32,
    comment: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationSummaryResponse")]
struct CourseEvaluationSummaryResponse {
    rater_role: String,
    subject_kind: String,
    subject_id: String,
    label: String,
    count: i64,
    average: f64,
    can_read_comments: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseEvaluationsResponse")]
struct CourseEvaluationsResponse {
    completed: bool,
    writable: bool,
    targets: Vec<CourseEvaluationTargetResponse>,
    mine: Vec<CourseEvaluationMineResponse>,
    summaries: Vec<CourseEvaluationSummaryResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseExamStateNavResponse")]
struct CourseExamStateNavResponse {
    required: bool,
    published: bool,
    open: bool,
    can_grade: bool,
    has_rows: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseExamStateDraftResponse")]
struct CourseExamStateDraftResponse {
    version_id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseExamStateTimeAllowanceResponse")]
struct CourseExamStateTimeAllowanceResponse {
    extra_minutes: i32,
    revision: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseExamStateRowResponse")]
struct CourseExamStateRowResponse {
    participant_id: String,
    name: String,
    submitted_at: Option<String>,
    score: Option<i32>,
    version_id: Option<String>,
    file_name: Option<String>,
    grade_import_eligible: Option<bool>,
    time_allowance: Option<CourseExamStateTimeAllowanceResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseExamStateFullResponse")]
struct CourseExamStateFullResponse {
    title: String,
    visible_from: String,
    starts_at: String,
    ends_at: String,
    pass_percent: i32,
    version: i32,
    required: bool,
    published: bool,
    open: bool,
    grading_open: bool,
    learner_ends_at: Option<String>,
    can_set_extra_time: bool,
    student_paper_available: Option<bool>,
    can_submit: bool,
    can_grade: bool,
    submitted_at: Option<String>,
    draft: Option<CourseExamStateDraftResponse>,
    rows: Vec<CourseExamStateRowResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "CourseExamStateResponse")]
enum CourseExamStateResponse {
    Nav(CourseExamStateNavResponse),
    Full(Box<CourseExamStateFullResponse>),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookPolicyResponse")]
struct CourseGradebookPolicyResponse {
    version: i32,
    scheme: String,
    bands: Value,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookBestAttemptResponse")]
struct CourseGradebookBestAttemptResponse {
    id: String,
    quiz_version: i32,
    score: i32,
    passed: bool,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookPreviewResponse")]
struct CourseGradebookPreviewResponse {
    grade_percent: Option<i32>,
    grade_label: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookRecordResponse")]
struct CourseGradebookRecordResponse {
    revision: i32,
    attempt_id: String,
    quiz_version: i32,
    score: i32,
    passed: bool,
    policy_version: i32,
    grade_percent: Option<i32>,
    grade_label: Option<String>,
    corrected: bool,
    published_at: String,
    #[ts(optional = nullable)]
    reason: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookLearnerResponse")]
struct CourseGradebookLearnerResponse {
    user_id: String,
    name: String,
    status: String,
    best_attempt: Option<CourseGradebookBestAttemptResponse>,
    preview: Option<CourseGradebookPreviewResponse>,
    grade: Option<CourseGradebookRecordResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookResponse")]
struct CourseGradebookResponse {
    can_manage: bool,
    policy: Option<CourseGradebookPolicyResponse>,
    learners: Vec<CourseGradebookLearnerResponse>,
    own_grade: Option<CourseGradebookRecordResponse>,
    total: i64,
    offset: i32,
    limit: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookExportGradeResponse")]
struct CourseGradebookExportGradeResponse {
    revision: i32,
    attempt_id: String,
    quiz_version: i32,
    score: i32,
    passed: bool,
    policy_version: i32,
    grade_percent: Option<i32>,
    grade_label: Option<String>,
    corrected: bool,
    published_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookExportItemResponse")]
struct CourseGradebookExportItemResponse {
    user_id: String,
    name: String,
    grade: CourseGradebookExportGradeResponse,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseGradebookHistoryResponse")]
struct CourseGradebookHistoryResponse {
    revisions: Vec<CourseGradebookRecordResponse>,
    next_before: Option<i32>,
}

// ---------------------------------------------------------------------------
// 5. Course JSON Exchange, Lesson Logs, Library, LTI & Offer Publication
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseJsonBatchExistingCandidateResponse")]
struct CourseJsonBatchExistingCandidateResponse {
    id: String,
    label: String,
    kind: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseJsonExportMaterialResponse")]
struct CourseJsonExportMaterialResponse {
    id: String,
    name: String,
    size_bytes: i64,
    sha256: String,
    audience: String,
    category: String,
    #[ts(optional)]
    version_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseJsonExportResponse")]
struct CourseJsonExportResponse {
    format: String,
    version: i32,
    course: Option<Value>,
    run: Option<Value>,
    offer: Option<Value>,
    materials: Vec<CourseJsonExportMaterialResponse>,
    #[ts(optional)]
    organisation_name: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseJsonLecturerCandidateResponse")]
struct CourseJsonLecturerCandidateResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLessonLogReceiptResponse")]
struct CourseLessonLogReceiptResponse {
    revision: i32,
    lecturer_name: String,
    scheduled_start: String,
    scheduled_end: String,
    time_zone: String,
    topic: String,
    description: String,
    signed_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLessonLogDetailResponse")]
struct CourseLessonLogDetailResponse {
    session_id: String,
    course_run_id: String,
    title: String,
    lecturer_name: String,
    scheduled_start: String,
    scheduled_end: String,
    time_zone: String,
    can_sign: bool,
    expected_revision: Option<i32>,
    signed: Option<CourseLessonLogReceiptResponse>,
    history: Vec<CourseLessonLogReceiptResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLessonLogListResponse")]
struct CourseLessonLogListResponse {
    items: Vec<CourseLessonLogDetailResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunSessionResponse")]
struct CourseLibraryRunSessionResponse {
    id: String,
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryStartOnlySessionResponse")]
struct CourseLibraryStartOnlySessionResponse {
    starts_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryClaimProfileResponse")]
struct CourseLibraryClaimProfileResponse {
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryJobClaimResponse")]
struct CourseLibraryJobClaimResponse {
    lecturer_id: String,
    profiles: Option<CourseLibraryClaimProfileResponse>,
    status: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryOwnClaimResponse")]
struct CourseLibraryOwnClaimResponse {
    lecturer_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunJobResponse")]
struct CourseLibraryRunJobResponse {
    id: String,
    title: String,
    status: String,
    company_internal: bool,
    claim_deadline: Option<String>,
    first_session: Vec<CourseLibraryStartOnlySessionResponse>,
    #[ts(optional)]
    capacity: Option<i32>,
    #[ts(optional)]
    job_claims: Option<Vec<CourseLibraryJobClaimResponse>>,
    #[ts(optional)]
    own_claim: Option<Vec<CourseLibraryOwnClaimResponse>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunTopicResponse")]
struct CourseLibraryRunTopicResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunOrganisationResponse")]
struct CourseLibraryRunOrganisationResponse {
    name: String,
    archived_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunTemplateSummaryResponse")]
struct CourseLibraryRunTemplateSummaryResponse {
    id: String,
    exam_required: bool,
    archived_at: Option<String>,
    title: String,
    description: Option<String>,
    owner_organisation_id: Option<String>,
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
    #[ts(optional = nullable)]
    syllabus: Option<String>,
    #[ts(optional = nullable)]
    prerequisites: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryRunItemResponse")]
struct CourseLibraryRunItemResponse {
    id: String,
    published: bool,
    own_lecturers_only: bool,
    archived_at: Option<String>,
    created_at: String,
    course_sessions: Vec<CourseLibraryRunSessionResponse>,
    jobs: Vec<CourseLibraryRunJobResponse>,
    topics: Vec<CourseLibraryRunTopicResponse>,
    template_id: Option<String>,
    organisation_id: Option<String>,
    time_zone: Option<String>,
    delivery_type: Option<String>,
    venue: Option<String>,
    teaching_language: Option<String>,
    creation_origin: Option<String>,
    #[ts(optional = nullable)]
    organisations: Option<CourseLibraryRunOrganisationResponse>,
    #[ts(optional = nullable)]
    course_templates: Option<CourseLibraryRunTemplateSummaryResponse>,
    #[ts(optional = nullable)]
    course_template_summary: Option<CourseLibraryRunTemplateSummaryResponse>,
    #[ts(optional = nullable)]
    readiness: Option<CourseCardReadinessItemResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryFacetLecturerResponse")]
struct CourseLibraryFacetLecturerResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryFacetCompanyResponse")]
struct CourseLibraryFacetCompanyResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryFacetsResponse")]
struct CourseLibraryFacetsResponse {
    lecturers: Vec<CourseLibraryFacetLecturerResponse>,
    companies: Vec<CourseLibraryFacetCompanyResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryExportTopicResponse")]
struct CourseLibraryExportTopicResponse {
    kind: String,
    label_de: Option<String>,
    label_en: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryExportCourseResponse")]
struct CourseLibraryExportCourseResponse {
    title: String,
    description: Option<String>,
    syllabus: Option<String>,
    prerequisites: Option<String>,
    exam_required: bool,
    topics: Vec<CourseLibraryExportTopicResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryExportSessionResponse")]
struct CourseLibraryExportSessionResponse {
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryExportRunResponse")]
struct CourseLibraryExportRunResponse {
    delivery_type: String,
    time_zone: String,
    teaching_language: Option<String>,
    sessions: Vec<CourseLibraryExportSessionResponse>,
    #[ts(optional)]
    exam_required: Option<bool>,
    #[ts(optional)]
    venue: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryExportResponse")]
struct CourseLibraryExportResponse {
    format: String,
    version: i32,
    organisation_name: String,
    course: CourseLibraryExportCourseResponse,
    #[ts(optional)]
    run: Option<CourseLibraryExportRunResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryCodeItemResponse")]
struct CourseLibraryCodeItemResponse {
    id: String,
    code: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryBlockSourceResponse")]
struct CourseLibraryBlockSourceResponse {
    id: String,
    file_name: String,
    sha256: String,
    page_count: i32,
    content_pages: Vec<i32>,
    created_on: Option<String>,
    revision_on: Option<String>,
    is_primary: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryBlockResponse")]
struct CourseLibraryBlockResponse {
    id: String,
    code: String,
    duration_days: i32,
    duration_hours: f64,
    notes: String,
    building_block_sources: Vec<CourseLibraryBlockSourceResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryReferenceResponse")]
struct CourseLibraryReferenceResponse {
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryTemplateTopicResponse")]
struct CourseLibraryTemplateTopicResponse {
    topic_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryTemplateItemResponse")]
struct CourseLibraryTemplateItemResponse {
    id: String,
    exam_required: bool,
    archived_at: Option<String>,
    course_template_topics: Vec<CourseLibraryTemplateTopicResponse>,
    title: String,
    description: Option<String>,
    syllabus: Option<String>,
    prerequisites: Option<String>,
    owner_organisation_id: Option<String>,
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLibraryLinkedItemResponse")]
struct CourseLibraryLinkedItemResponse {
    id: String,
    created_at: String,
    time_zone: String,
    course_sessions: Vec<CourseLibraryStartOnlySessionResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "CourseLibraryResponse")]
enum CourseLibraryResponse {
    Runs(Vec<CourseLibraryRunItemResponse>),
    Facets(CourseLibraryFacetsResponse),
    Export(CourseLibraryExportResponse),
    Codes(Vec<CourseLibraryCodeItemResponse>),
    Block(CourseLibraryBlockResponse),
    Reference(CourseLibraryReferenceResponse),
    Templates(Vec<CourseLibraryTemplateItemResponse>),
    Linked(Vec<CourseLibraryLinkedItemResponse>),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLtiAgsGradeResultResponse")]
struct CourseLtiAgsGradeResultResponse {
    subject_id: String,
    name: Option<String>,
    score: Option<Value>,
    grading_progress: Option<String>,
    comment: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLtiAgsGradeItemResponse")]
struct CourseLtiAgsGradeItemResponse {
    id: String,
    label: String,
    maximum: Value,
    graded: usize,
    results: Vec<CourseLtiAgsGradeResultResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLtiToolLinkResponse")]
struct CourseLtiToolLinkResponse {
    id: String,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLtiToolItemResponse")]
struct CourseLtiToolItemResponse {
    id: String,
    title: String,
    active: bool,
    version: i32,
    view_grades: bool,
    can_select: bool,
    can_withdraw: bool,
    links: Vec<CourseLtiToolLinkResponse>,
    #[ts(optional = nullable)]
    client_id: Option<String>,
    #[ts(optional = nullable)]
    login_uri: Option<String>,
    #[ts(optional = nullable)]
    redirect_uri: Option<String>,
    #[ts(optional = nullable)]
    target_uri: Option<String>,
    #[ts(optional = nullable)]
    deep_link_uri: Option<String>,
    #[ts(optional)]
    nrps_enabled: Option<bool>,
    #[ts(optional)]
    ags_enabled: Option<bool>,
    #[ts(optional = nullable)]
    tool_public_key: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseLtiToolsResponse")]
struct CourseLtiToolsResponse {
    can_manage: bool,
    can_launch: bool,
    tools: Vec<CourseLtiToolItemResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseOfferPublicationPreviewResponse")]
struct CourseOfferPublicationPreviewResponse {
    version: i64,
    audience: String,
    billable: bool,
    eligible: bool,
    ready: bool,
    #[ts(optional)]
    content_ready: Option<bool>,
    #[ts(optional)]
    fully_staffed: Option<bool>,
}

// ---------------------------------------------------------------------------
// 6. Readiness, Run Job Defaults, Series, Register, Start Planning & Submissions
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessCheckItemResponse")]
struct CourseReadinessCheckItemResponse {
    code: String,
    applicable: bool,
    complete: bool,
    blocking: bool,
    responsible: String,
    href: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessPreparedDayResponse")]
struct CourseReadinessPreparedDayResponse {
    lecturer_id: String,
    display_name: String,
    day: String,
    schedule_key: String,
    prepared: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessSettingsResponse")]
struct CourseReadinessSettingsResponse {
    version: i32,
    materials_required: bool,
    customer_required: bool,
    contact_required: bool,
    agreement_required: bool,
    instructions_required: bool,
    instructions: String,
    instruction_version: i32,
    meeting_url: String,
    preparation_deadline: Option<String>,
    sessions_confirmed: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessExamDecisionResponse")]
struct CourseReadinessExamDecisionResponse {
    state: String,
    version: i32,
    can_confirm_none: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessAccessCheckResponse")]
struct CourseReadinessAccessCheckResponse {
    id: String,
    display_name: String,
    access_key: Option<String>,
    prepared: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessOutlineDocumentResponse")]
struct CourseReadinessOutlineDocumentResponse {
    version_id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessTeachingOutlineResponse")]
struct CourseReadinessTeachingOutlineResponse {
    lecturer_id: String,
    display_name: String,
    revision: i32,
    can_upload: bool,
    document: Option<CourseReadinessOutlineDocumentResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessTaskResponse")]
struct CourseReadinessTaskResponse {
    id: String,
    title: String,
    required: bool,
    responsible_user_id: String,
    due_at: Option<String>,
    completed_at: Option<String>,
    archived_at: Option<String>,
    status: String,
    version: i32,
    responsible_name: String,
    can_complete: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessLecturerResponse")]
struct CourseReadinessLecturerResponse {
    id: String,
    display_name: String,
    acknowledged: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessResponsiblePersonResponse")]
struct CourseReadinessResponsiblePersonResponse {
    id: String,
    display_name: String,
    #[ts(optional)]
    acknowledged: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessDocumentResponse")]
struct CourseReadinessDocumentResponse {
    id: String,
    name: String,
    job_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessJobResponse")]
struct CourseReadinessJobResponse {
    id: String,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessItemResponse")]
struct CourseReadinessItemResponse {
    id: String,
    title: String,
    organisation_name: Option<String>,
    time_zone: String,
    delivery_type: String,
    venue: String,
    meeting_url: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    as_of: String,
    effective_deadline: Option<String>,
    can_manage: bool,
    can_acknowledge: bool,
    tasks: Vec<CourseReadinessTaskResponse>,
    lecturers: Vec<CourseReadinessLecturerResponse>,
    responsible_people: Vec<CourseReadinessResponsiblePersonResponse>,
    documents: Vec<CourseReadinessDocumentResponse>,
    jobs: Vec<CourseReadinessJobResponse>,
    status: String,
    percentage: usize,
    applicable_count: usize,
    completed_count: usize,
    checks: Vec<CourseReadinessCheckItemResponse>,
    #[ts(optional)]
    prepared_days: Option<Vec<CourseReadinessPreparedDayResponse>>,
    #[ts(optional)]
    company_preparation: Option<bool>,
    #[ts(optional)]
    settings: Option<CourseReadinessSettingsResponse>,
    #[ts(optional)]
    staffed: Option<bool>,
    #[ts(optional)]
    company_platform: Option<bool>,
    #[ts(optional)]
    exam_decision: Option<CourseReadinessExamDecisionResponse>,
    #[ts(optional)]
    access_checks: Option<Vec<CourseReadinessAccessCheckResponse>>,
    #[ts(optional)]
    teaching_outlines: Option<Vec<CourseReadinessTeachingOutlineResponse>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseReadinessOverviewItemResponse")]
struct CourseReadinessOverviewItemResponse {
    id: String,
    title: String,
    percentage: usize,
    applicable_count: usize,
    completed_count: usize,
    status: String,
    #[ts(type = "Array<TrainingReadinessCheck>")]
    checks: Value,
    organisation_name: Option<String>,
    time_zone: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    as_of: String,
    preparation_deadline: Option<String>,
    is_mine: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseRunJobDefaultSessionResponse")]
struct CourseRunJobDefaultSessionResponse {
    source_course_session_id: String,
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseRunJobDefaultsResponse")]
struct CourseRunJobDefaultsResponse {
    course_run_id: String,
    topic_ids: Vec<String>,
    customer_name: String,
    location: Option<String>,
    template_id: Option<String>,
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
    title: Option<String>,
    description: Option<String>,
    syllabus: Option<String>,
    prerequisites: Option<String>,
    organisation_id: Option<String>,
    delivery_type: Option<String>,
    time_zone: Option<String>,
    source_revision: String,
    sessions: Vec<CourseRunJobDefaultSessionResponse>,
    company_only_course: bool,
    has_company_lecturers: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSeriesClassItemResponse")]
struct CourseSeriesClassItemResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSeriesForRunSessionResponse")]
struct CourseSeriesForRunSessionResponse {
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSeriesForRunEntryResponse")]
struct CourseSeriesForRunEntryResponse {
    id: String,
    pattern: Value,
    sessions: Vec<CourseSeriesForRunSessionResponse>,
    editable: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSeriesForRunResponse")]
struct CourseSeriesForRunResponse {
    revision: String,
    time_zone: String,
    runs: Vec<CourseSeriesForRunEntryResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSessionRegisterRowResponse")]
struct CourseSessionRegisterRowResponse {
    status: Option<String>,
    user_id: String,
    name: String,
    arrival_at: Option<String>,
    departure_at: Option<String>,
    version: i32,
    note: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSessionRegisterHistoryResponse")]
struct CourseSessionRegisterHistoryResponse {
    id: String,
    user_id: Option<String>,
    actor_id: Option<String>,
    old_state: Option<Value>,
    new_state: Option<Value>,
    reason: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSessionRegisterEvidenceResponse")]
struct CourseSessionRegisterEvidenceResponse {
    id: String,
    resource_id: Option<String>,
    version_id: String,
    name: String,
    attached_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSessionRegisterResponse")]
struct CourseSessionRegisterResponse {
    session_id: String,
    time_zone: String,
    starts_at: String,
    ends_at: String,
    rows: Vec<CourseSessionRegisterRowResponse>,
    history: Vec<CourseSessionRegisterHistoryResponse>,
    evidence: Vec<CourseSessionRegisterEvidenceResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseStartPlanningItemResponse")]
struct CourseStartPlanningItemResponse {
    id: String,
    title: Option<String>,
    starts_at: Option<String>,
    time_zone: String,
    deadline: Option<String>,
    status: String,
    missing: Vec<String>,
    responsible: Option<String>,
    backup: Option<String>,
    version: i64,
    responsible_id: Option<String>,
    backup_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseStartPlanningStaffResponse")]
struct CourseStartPlanningStaffResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseStartPlanningResponse")]
struct CourseStartPlanningResponse {
    items: Vec<CourseStartPlanningItemResponse>,
    can_manage: bool,
    staff: Vec<CourseStartPlanningStaffResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSubmissionEntryResponse")]
struct CourseSubmissionEntryResponse {
    version_id: String,
    name: String,
    size_bytes: i64,
    submitted_at: String,
    participant: Option<String>,
    can_withdraw: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseSubmissionsResponse")]
struct CourseSubmissionsResponse {
    enabled: bool,
    can_manage: bool,
    can_upload: bool,
    entries: Vec<CourseSubmissionEntryResponse>,
    next: Option<String>,
}

// ---------------------------------------------------------------------------
// 7. Planning Budget, Text Exams, Weighted Gradebook, Withdrawal & Workspace
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTemplatePlanningBudgetResponse")]
struct CourseTemplatePlanningBudgetResponse {
    amount: f64,
    currency: String,
    #[ts(optional)]
    rate_unit: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamVersionResponse")]
struct CourseTextExamVersionResponse {
    revision: i32,
    title: String,
    published_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamDefinitionResponse")]
struct CourseTextExamDefinitionResponse {
    revision: i32,
    title: String,
    opens_at: String,
    closes_at: String,
    deadline: String,
    pass_percent: i32,
    second_reviewer_required: bool,
    published_at: Option<String>,
    questions: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamTimeAllowanceRowResponse")]
struct CourseTextExamTimeAllowanceRowResponse {
    learner_id: String,
    name: String,
    revision: i32,
    extra_minutes: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamTimeAllowancesResponse")]
struct CourseTextExamTimeAllowancesResponse {
    rows: Vec<CourseTextExamTimeAllowanceRowResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamImportDraftResponse")]
struct CourseTextExamImportDraftResponse {
    revision: i32,
    points: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamSubmissionResponse")]
struct CourseTextExamSubmissionResponse {
    learner_id: String,
    name: String,
    submitted_at: String,
    review_state: String,
    import_draft: Option<CourseTextExamImportDraftResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamAttemptResponse")]
struct CourseTextExamAttemptResponse {
    revision: i32,
    answers: Value,
    submitted_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamReviewResponse")]
struct CourseTextExamReviewResponse {
    revision: i32,
    points: Value,
    feedback: String,
    released_at: Option<String>,
    score: i64,
    max_points: i64,
    passed: bool,
    #[ts(optional)]
    can_release: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamResponse")]
struct CourseTextExamResponse {
    now: String,
    staff: bool,
    can_write: bool,
    can_author: bool,
    head_revision: Option<i32>,
    versions: Vec<CourseTextExamVersionResponse>,
    exam: Option<CourseTextExamDefinitionResponse>,
    time_allowances: Option<CourseTextExamTimeAllowancesResponse>,
    submissions: Vec<CourseTextExamSubmissionResponse>,
    has_more: bool,
    attempt: Option<CourseTextExamAttemptResponse>,
    review: Option<CourseTextExamReviewResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamGradeExportRowResponse")]
struct CourseTextExamGradeExportRowResponse {
    learner_id: String,
    name: String,
    submitted_at: String,
    grade_revision: i32,
    score: Option<i64>,
    max_points: Option<i64>,
    passed: Option<bool>,
    released_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseTextExamGradeExportResponse")]
struct CourseTextExamGradeExportResponse {
    as_of: String,
    next: Option<String>,
    rows: Vec<CourseTextExamGradeExportRowResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookPolicyResponse")]
struct CourseWeightedGradebookPolicyResponse {
    version: i32,
    threshold: i32,
    missing_required: String,
    separate_reviewer: bool,
    items: Value,
    categories: Value,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookSourceResponse")]
struct CourseWeightedGradebookSourceResponse {
    key: String,
    label: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookReviewResponse")]
struct CourseWeightedGradebookReviewResponse {
    revision: i32,
    policy_version: i32,
    prior_release: i32,
    fingerprint: String,
    reviewed_at: String,
    own_review: bool,
    reason: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookExemptionResponse")]
struct CourseWeightedGradebookExemptionResponse {
    revision: i32,
    excused: bool,
    reason: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookHistoryItemResponse")]
struct CourseWeightedGradebookHistoryItemResponse {
    revision: i32,
    released_at: String,
    result: Value,
    reason: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookResponse")]
struct CourseWeightedGradebookResponse {
    can_manage: bool,
    policy: Option<CourseWeightedGradebookPolicyResponse>,
    sources: Vec<CourseWeightedGradebookSourceResponse>,
    preview: Option<Value>,
    fingerprint: Option<String>,
    review: Option<CourseWeightedGradebookReviewResponse>,
    exemptions: BTreeMap<String, CourseWeightedGradebookExemptionResponse>,
    latest_release: i32,
    history: Vec<CourseWeightedGradebookHistoryItemResponse>,
    next_before: Option<i32>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWeightedGradebookCommandResponse")]
struct CourseWeightedGradebookCommandResponse {
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWithdrawalWindowResponse")]
struct CourseWithdrawalWindowResponse {
    deadline_at: Option<String>,
    can_withdraw: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceAccessResponse")]
struct CourseWorkspaceAccessResponse {
    manager: bool,
    teacher: bool,
    learner: bool,
    client: bool,
    staff: bool,
    lms_enabled: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceContactOptionResponse")]
struct CourseWorkspaceContactOptionResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceContactResponse")]
struct CourseWorkspaceContactResponse {
    name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceMeetingLinkResponse")]
struct CourseWorkspaceMeetingLinkResponse {
    url: Option<String>,
    version: i64,
    can_edit: bool,
    #[ts(optional)]
    company_platform: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceResourceResponse")]
struct CourseWorkspaceResourceResponse {
    id: String,
    name: String,
    version_id: String,
    version: i64,
    sha256: Option<String>,
    ownership_kind: String,
    category: String,
    audience: String,
    acknowledged: Option<bool>,
    can_remove: Option<bool>,
    #[ts(optional)]
    can_download: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceShareOptionResponse")]
struct CourseWorkspaceShareOptionResponse {
    id: String,
    name: String,
    version: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuestionResponse")]
struct CourseWorkspaceQuestionResponse {
    id: String,
    body: String,
    answer: Option<String>,
    version: i64,
    mine: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspacePreparationResponse")]
struct CourseWorkspacePreparationResponse {
    id: String,
    label: String,
    done: bool,
    client_visible: bool,
    version: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceRosterSessionResponse")]
struct CourseWorkspaceRosterSessionResponse {
    session_id: String,
    state: Option<String>,
    minutes: Option<i64>,
    version: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceRosterEntryResponse")]
struct CourseWorkspaceRosterEntryResponse {
    user_id: String,
    name: String,
    status: String,
    completion_id: Option<String>,
    sessions: Vec<CourseWorkspaceRosterSessionResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceAttendanceHistoryResponse")]
struct CourseWorkspaceAttendanceHistoryResponse {
    id: String,
    user_id: Option<String>,
    session_id: Option<String>,
    reason: Option<String>,
    old_state: Option<Value>,
    new_state: Option<Value>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuizDraftResponse")]
struct CourseWorkspaceQuizDraftResponse {
    request_id: String,
    revision: i32,
    answers: Value,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuizPoolResponse")]
struct CourseWorkspaceQuizPoolResponse {
    draw_count: i64,
    request_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuizQuestionSourceResponse")]
struct CourseWorkspaceQuizQuestionSourceResponse {
    question_id: Option<String>,
    revision: Option<i64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuizQuestionResponse")]
struct CourseWorkspaceQuizQuestionResponse {
    prompt: Value,
    options: Value,
    #[ts(optional)]
    correct: Option<Value>,
    #[ts(optional)]
    source: Option<CourseWorkspaceQuizQuestionSourceResponse>,
    #[ts(optional)]
    h5p_attribution: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceQuizResponse")]
struct CourseWorkspaceQuizResponse {
    version: i64,
    published: bool,
    pass_percent: i64,
    max_attempts: i64,
    attempts: i64,
    passed: bool,
    last_score: Option<i64>,
    draft: Option<CourseWorkspaceQuizDraftResponse>,
    pool: Option<CourseWorkspaceQuizPoolResponse>,
    questions: Vec<CourseWorkspaceQuizQuestionResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceFeedbackResponse")]
struct CourseWorkspaceFeedbackResponse {
    rating: Option<i64>,
    comment: Option<String>,
    version: Option<i64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceFeedbackSummaryResponse")]
struct CourseWorkspaceFeedbackSummaryResponse {
    count: i64,
    average: Option<f64>,
    comments: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceRepeatRequestResponse")]
struct CourseWorkspaceRepeatRequestResponse {
    id: String,
    sessions: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceCompletionResponse")]
struct CourseWorkspaceCompletionResponse {
    id: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceNotebookResponse")]
struct CourseWorkspaceNotebookResponse {
    body: String,
    version: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceExamDocumentResponse")]
struct CourseWorkspaceExamDocumentResponse {
    id: String,
    name: String,
    version_id: String,
    version: i64,
    audience: String,
    #[ts(optional)]
    can_remove: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceExamsResponse")]
struct CourseWorkspaceExamsResponse {
    required: bool,
    version: Option<i64>,
    can_edit: bool,
    documents: Vec<CourseWorkspaceExamDocumentResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceSessionResponse")]
struct CourseWorkspaceSessionResponse {
    id: String,
    starts_at: String,
    ends_at: String,
    attendance: Option<String>,
    minutes: Option<i64>,
    version: i64,
    #[ts(optional = nullable)]
    personal_register_status: Option<String>,
    can_check_in: bool,
    can_verify: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceResponse")]
struct CourseWorkspaceResponse {
    id: String,
    title: String,
    description: Option<String>,
    syllabus: Option<String>,
    time_zone: String,
    delivery_type: String,
    venue: Option<String>,
    ended: bool,
    access: CourseWorkspaceAccessResponse,
    lms_enabled: bool,
    settings_version: i64,
    #[ts(optional = nullable)]
    learner_status: Option<String>,
    #[ts(optional = nullable)]
    training_block_job_id: Option<String>,
    contact_options: Vec<CourseWorkspaceContactOptionResponse>,
    #[ts(optional = nullable)]
    selected_contact_id: Option<String>,
    contact: Option<CourseWorkspaceContactResponse>,
    #[ts(optional = nullable)]
    contact_source: Option<String>,
    meeting_link: Option<CourseWorkspaceMeetingLinkResponse>,
    resources: Vec<CourseWorkspaceResourceResponse>,
    share_options: Vec<CourseWorkspaceShareOptionResponse>,
    questions: Vec<CourseWorkspaceQuestionResponse>,
    preparation: Vec<CourseWorkspacePreparationResponse>,
    roster: Vec<CourseWorkspaceRosterEntryResponse>,
    attendance_history: Vec<CourseWorkspaceAttendanceHistoryResponse>,
    quiz: Option<CourseWorkspaceQuizResponse>,
    feedback: Option<CourseWorkspaceFeedbackResponse>,
    feedback_summary: Option<CourseWorkspaceFeedbackSummaryResponse>,
    repeat_request: Option<CourseWorkspaceRepeatRequestResponse>,
    completion: Option<CourseWorkspaceCompletionResponse>,
    notebook: CourseWorkspaceNotebookResponse,
    exams: CourseWorkspaceExamsResponse,
    sessions: Vec<CourseWorkspaceSessionResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceActionSavedResponse")]
struct CourseWorkspaceActionSavedResponse {
    id: Option<String>,
    saved: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceActionIdResponse")]
struct CourseWorkspaceActionIdResponse {
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceActionQuizResponse")]
struct CourseWorkspaceActionQuizResponse {
    id: String,
    score: i32,
    passed: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceActionVersionResponse")]
struct CourseWorkspaceActionVersionResponse {
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceActionRevisionResponse")]
struct CourseWorkspaceActionRevisionResponse {
    revision: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "CourseWorkspaceActionResponse")]
enum CourseWorkspaceActionResponse {
    Saved(CourseWorkspaceActionSavedResponse),
    Id(CourseWorkspaceActionIdResponse),
    Quiz(CourseWorkspaceActionQuizResponse),
    Version(CourseWorkspaceActionVersionResponse),
    Revision(CourseWorkspaceActionRevisionResponse),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceNavigationAccessResponse")]
struct CourseWorkspaceNavigationAccessResponse {
    manager: bool,
    teacher: bool,
    learner: bool,
    client: bool,
    staff: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceNavigationCourseResponse")]
struct CourseWorkspaceNavigationCourseResponse {
    id: String,
    title: String,
    time_zone: String,
    starts_at: Option<String>,
    organisation_name: Option<String>,
    #[ts(optional = nullable)]
    syllabus: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseWorkspaceNavigationResponse")]
struct CourseWorkspaceNavigationResponse {
    access: CourseWorkspaceNavigationAccessResponse,
    lms_enabled: bool,
    ended: bool,
    has_sessions: bool,
    exam_required: bool,
    #[ts(optional)]
    course: Option<CourseWorkspaceNavigationCourseResponse>,
}

// ---------------------------------------------------------------------------
// 8. xAPI, Exports, Dashboard, Delivery, Documents & Enquiries
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiDeliveryMonitorResponse")]
struct CourseXapiDeliveryMonitorResponse {
    through: Option<String>,
    reported_at: Option<String>,
    submitted: Option<i32>,
    retries: Option<i32>,
    failure: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiActorAccountResponse")]
struct CourseXapiActorAccountResponse {
    #[serde(rename = "homePage")]
    home_page: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiActorResponse")]
struct CourseXapiActorResponse {
    #[serde(rename = "objectType")]
    object_type: String,
    account: CourseXapiActorAccountResponse,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiVerbResponse")]
struct CourseXapiVerbResponse {
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiStatementResponse")]
struct CourseXapiStatementResponse {
    id: String,
    timestamp: String,
    actor: CourseXapiActorResponse,
    verb: CourseXapiVerbResponse,
    object: Value,
    #[ts(optional)]
    result: Option<Value>,
    #[ts(optional)]
    context: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CourseXapiStatementsResponse")]
struct CourseXapiStatementsResponse {
    profile: String,
    xapi_version: String,
    statements: Vec<CourseXapiStatementResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CreateAccountingExportResponse")]
struct CreateAccountingExportResponse {
    schema_version: String,
    id: String,
    source: String,
    created_at: String,
    sha256: String,
    invoices: Vec<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CreateMyPersonalEventSeriesResponse")]
struct CreateMyPersonalEventSeriesResponse {
    series_id: String,
    created: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DashboardNextCoursePreparationStepResponse")]
struct DashboardNextCoursePreparationStepResponse {
    code: String,
    responsible: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DashboardNextCoursePreparationResponse")]
struct DashboardNextCoursePreparationResponse {
    id: String,
    step: Option<DashboardNextCoursePreparationStepResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DashboardPreferencesResponse")]
struct DashboardPreferencesResponse {
    widget_order: Vec<String>,
    hidden_widgets: Vec<String>,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeleteChatArchiveResponse")]
struct DeleteChatArchiveResponse {
    deleted: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeletionContactChoiceItemResponse")]
struct DeletionContactChoiceItemResponse {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeletionContactChoicesResponse")]
struct DeletionContactChoicesResponse {
    items: Vec<DeletionContactChoiceItemResponse>,
    next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliveryHistorySubmissionResponse")]
struct DeliveryHistorySubmissionResponse {
    id: String,
    revision: i32,
    outcome: String,
    actual_start: Option<String>,
    actual_end: Option<String>,
    time_zone: String,
    created_at: String,
    notes: Option<String>,
    correction_reason: Option<String>,
    scheduled_start: String,
    scheduled_end: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliveryHistoryEventResponse")]
struct DeliveryHistoryEventResponse {
    id: String,
    submission_id: String,
    action: String,
    created_at: String,
    note: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliveryHistoryResponse")]
struct DeliveryHistoryResponse {
    submissions: Vec<DeliveryHistorySubmissionResponse>,
    events: Vec<DeliveryHistoryEventResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliveryPreferencesResponse")]
struct DeliveryPreferencesResponse {
    email_enabled: bool,
    quiet_start: Option<String>,
    quiet_end: Option<String>,
    time_zone: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliverySessionSubmissionResponse")]
struct DeliverySessionSubmissionResponse {
    id: String,
    revision: i32,
    outcome: String,
    actual_start: Option<String>,
    actual_end: Option<String>,
    time_zone: String,
    created_at: String,
    notes: Option<String>,
    correction_reason: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliverySessionResponse")]
struct DeliverySessionResponse {
    session_id: String,
    claim_id: String,
    job_id: String,
    course_run_id: Option<String>,
    title: String,
    lecturer_name: String,
    scheduled_start: String,
    scheduled_end: String,
    time_zone: String,
    status: String,
    version: i32,
    scheduled_minutes: f64,
    actual_minutes: f64,
    draft: Option<Value>,
    submission: Option<DeliverySessionSubmissionResponse>,
    invoice_id: Option<String>,
    can_edit: bool,
    can_review: bool,
    can_customer_confirm: bool,
    customer_confirmed: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DeliverySessionsResponse")]
struct DeliverySessionsResponse {
    items: Vec<DeliverySessionResponse>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentDiscoveryCursorResponse")]
struct DocumentDiscoveryCursorResponse {
    at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentDiscoveryItemResponse")]
struct DocumentDiscoveryItemResponse {
    id: Option<String>,
    owner_id: Option<String>,
    uploaded_by: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    room_id: Option<String>,
    job_id: Option<String>,
    original_name: Option<String>,
    mime_type: Option<String>,
    status: Option<String>,
    current_version_id: Option<String>,
    size_bytes: i64,
    created_at: String,
    deleted_at: Option<String>,
    client_id: Option<String>,
    message_only: bool,
    personal_tags: Vec<String>,
    personal_folder: String,
    personal_version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentDiscoveryResponse")]
struct DocumentDiscoveryResponse {
    has_more: bool,
    next_cursor: Option<DocumentDiscoveryCursorResponse>,
    items: Vec<DocumentDiscoveryItemResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentIndexDocumentResponse")]
struct DocumentIndexDocumentResponse {
    id: Option<String>,
    owner_id: Option<String>,
    uploaded_by: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    room_id: Option<String>,
    job_id: Option<String>,
    original_name: Option<String>,
    mime_type: Option<String>,
    status: Option<String>,
    current_version_id: Option<String>,
    size_bytes: i64,
    created_at: String,
    deleted_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentIndexVersionResponse")]
struct DocumentIndexVersionResponse {
    id: String,
    version: i32,
    status: String,
    created_at: String,
    original_name: String,
    sha256: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DocumentIndexPdfRefResponse")]
struct DocumentIndexPdfRefResponse {
    id: String,
    document_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "DocumentIndexResponse")]
enum DocumentIndexResponse {
    Documents(Vec<DocumentIndexDocumentResponse>),
    Versions(Vec<DocumentIndexVersionResponse>),
    Pdfs(Vec<DocumentIndexPdfRefResponse>),
    JobPdf(DocumentIndexPdfRefResponse),
    VersionId(String),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EditMessageWithMentionsResponse")]
struct EditMessageWithMentionsResponse {
    id: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryContextOptionResponse")]
struct EnquiryContextOptionResponse {
    id: String,
    label: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryContextResponse")]
struct EnquiryContextResponse {
    organisations: Vec<EnquiryContextOptionResponse>,
    templates: Vec<EnquiryContextOptionResponse>,
    staff: Vec<EnquiryContextOptionResponse>,
    can_convert: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryDetailHistoryItemResponse")]
struct EnquiryDetailHistoryItemResponse {
    id: String,
    action: String,
    reason: Option<String>,
    actor_name: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryDetailResponse")]
struct EnquiryDetailResponse {
    id: String,
    payload: Value,
    status: String,
    responsible_id: Option<String>,
    organisation_id: Option<String>,
    course_run_id: Option<String>,
    can_unlink_course: bool,
    version: i32,
    received_at: String,
    updated_at: String,
    history: Vec<EnquiryDetailHistoryItemResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryInboxItemResponse")]
struct EnquiryInboxItemResponse {
    id: String,
    company_name: String,
    topic: String,
    status: String,
    version: i32,
    received_at: String,
    updated_at: String,
    responsible_name: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryInboxCursorResponse")]
struct EnquiryInboxCursorResponse {
    at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EnquiryInboxResponse")]
struct EnquiryInboxResponse {
    items: Vec<EnquiryInboxItemResponse>,
    has_more: bool,
    next_cursor: Option<EnquiryInboxCursorResponse>,
}

// ---------------------------------------------------------------------------
// 9. Escalations, Audit/Chat/Calendar Exports, Finance, Forum, Mail & Imports
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "EscalateTrainingIssueResponse")]
struct EscalateTrainingIssueResponse {
    id: String,
    state: String,
    due_at: Option<String>,
    assignee: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExpenseReceiptDownloadResponse")]
struct ExpenseReceiptDownloadResponse {
    version_id: String,
    name: String,
    mime_type: String,
    size_bytes: i64,
    sha256: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportAdminAuditEventPaymentResponse")]
struct ExportAdminAuditEventPaymentResponse {
    amount: String,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportAdminAuditEventItemResponse")]
struct ExportAdminAuditEventItemResponse {
    id: String,
    actor_name: String,
    action: String,
    resource_id: Option<String>,
    created_at: String,
    #[ts(optional)]
    resource_kind: Option<String>,
    #[ts(optional)]
    changed_fields: Option<Vec<Option<String>>>,
    #[ts(optional)]
    payment: Option<ExportAdminAuditEventPaymentResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportAdminAuditEventsResponse")]
struct ExportAdminAuditEventsResponse {
    format: String,
    version: i32,
    items: Vec<ExportAdminAuditEventItemResponse>,
    from: String,
    to: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportChatArchiveRoomResponse")]
struct ExportChatArchiveRoomResponse {
    id: String,
    kind: String,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportChatArchiveReactionResponse")]
struct ExportChatArchiveReactionResponse {
    emoji: String,
    count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportChatArchiveMessageResponse")]
struct ExportChatArchiveMessageResponse {
    id: String,
    sender_name: String,
    body: String,
    created_at: String,
    edited_at: Option<String>,
    attachment: Option<Value>,
    reply_to_id: Option<String>,
    reactions: Vec<ExportChatArchiveReactionResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportChatArchiveResponse")]
struct ExportChatArchiveResponse {
    format: String,
    version: i32,
    exported_at: String,
    room: ExportChatArchiveRoomResponse,
    messages: Vec<ExportChatArchiveMessageResponse>,
    proof: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ExportMyCalendarItemResponse")]
struct ExportMyCalendarItemResponse {
    id: String,
    title: String,
    kind: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    time_zone: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "FinanceEarningsItemResponse")]
struct FinanceEarningsItemResponse {
    title: String,
    lecturer_name: String,
    customer_name: String,
    starts_at: Option<String>,
    total_amount: f64,
    currency: String,
    stage: String,
    claim_id: String,
    job_id: String,
    lecturer_id: String,
    ends_at: Option<String>,
    amount: f64,
    rate_unit: String,
    invoice_id: Option<String>,
    invoice_eligible_at: Option<String>,
    invoice_review_required: bool,
    invoice_review_reason: Option<String>,
    invoice_review_status: Option<String>,
    invoice_review_note: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "FinanceEarningsExportItemResponse")]
struct FinanceEarningsExportItemResponse {
    title: String,
    lecturer_name: String,
    customer_name: String,
    starts_at: Option<String>,
    total_amount: String,
    currency: String,
    stage: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "FinanceForecastMonthResponse")]
struct FinanceForecastMonthResponse {
    month: String,
    currency: String,
    confirmed_count: usize,
    internal_count: usize,
    unpriced_internal_count: Option<usize>,
    unknown_gross_claims: Option<usize>,
    accepted_lecturer_cost: f64,
    accepted_gross_known: Option<f64>,
    accepted_margin_known: Option<f64>,
    pipeline_cost_unknown_positions: usize,
    pipeline_lecturer_cost_known: Option<f64>,
    pipeline_gross_known: Option<f64>,
    pipeline_margin_known: Option<f64>,
    pipeline_margin_unknown_positions: Option<usize>,
    lecturer_invoice_payments: f64,
    #[ts(optional = nullable)]
    priced_lecturer_cost: Option<f64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "FinanceForecastResponse")]
struct FinanceForecastResponse {
    from: String,
    until: String,
    time_zone: String,
    gross_authorized: bool,
    pipeline_probability: f64,
    payment_basis: String,
    months: Vec<FinanceForecastMonthResponse>,
    confirmed_course_count: usize,
    confirmed_assignment_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "FinancePendingInvoiceExceptionItemResponse")]
struct FinancePendingInvoiceExceptionItemResponse {
    request_id: String,
    title: String,
    lecturer_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ForumPostItemResponse")]
struct ForumPostItemResponse {
    id: String,
    thread_id: String,
    author_id: String,
    author_name: Option<String>,
    content: Value,
    created_at: String,
    edited_at: Option<String>,
    deleted_at: Option<String>,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ForumReportItemResponse")]
struct ForumReportItemResponse {
    id: String,
    post_id: String,
    thread_id: String,
    reason: String,
    status: String,
    reporter_name: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ForumThreadResponse")]
struct ForumThreadResponse {
    id: String,
    title: String,
    category_id: String,
    category_label_de: String,
    category_label_en: String,
    owner_id: String,
    owner_name: Option<String>,
    locked: bool,
    pinned: bool,
    archived: bool,
    accepted_post_id: Option<String>,
    subscribed: bool,
    created_at: String,
    updated_at: String,
    metadata_version: i32,
    post_count: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ForumThreadSummaryItemResponse")]
struct ForumThreadSummaryItemResponse {
    id: String,
    title: String,
    category_id: String,
    category_label_de: String,
    category_label_en: String,
    owner_id: String,
    owner_name: Option<String>,
    locked: bool,
    pinned: bool,
    archived: bool,
    accepted_post_id: Option<String>,
    subscribed: bool,
    created_at: String,
    updated_at: String,
    post_count: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetMailConfigurationTestResponse")]
struct GetMailConfigurationTestResponse {
    status: String,
    error_code: Option<String>,
    created_at: String,
    finished_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetMailConfigurationSmtpResponse")]
struct GetMailConfigurationSmtpResponse {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    credentials_configured: bool,
    last_test: Option<GetMailConfigurationTestResponse>,
    sender_name: Option<String>,
    sender_email: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetMailConfigurationImapResponse")]
struct GetMailConfigurationImapResponse {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    credentials_configured: bool,
    last_test: Option<GetMailConfigurationTestResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetMailConfigurationResponse")]
struct GetMailConfigurationResponse {
    version: i32,
    smtp: GetMailConfigurationSmtpResponse,
    imap: GetMailConfigurationImapResponse,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetMyCalendarColorPreferencesResponse")]
struct GetMyCalendarColorPreferencesResponse {
    personal_event_color: String,
    assignment_event_color: String,
    customer_event_color: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GetWelcomeProgressResponse")]
struct GetWelcomeProgressResponse {
    step: String,
    status: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GlobalCalendarEventItemResponse")]
struct GlobalCalendarEventItemResponse {
    id: String,
    title: String,
    description: String,
    link_url: String,
    time_zone: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    version: i32,
    published: bool,
    archived_at: Option<String>,
    updated_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GlobalCalendarEventsCursorResponse")]
struct GlobalCalendarEventsCursorResponse {
    at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "GlobalCalendarEventsResponse")]
struct GlobalCalendarEventsResponse {
    items: Vec<GlobalCalendarEventItemResponse>,
    has_more: bool,
    next_cursor: Option<GlobalCalendarEventsCursorResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportChatArchiveResponse")]
struct ImportChatArchiveResponse {
    archive_id: Option<String>,
    applied: bool,
    duplicate: bool,
    message_count: usize,
    source: String,
    source_exported_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportCourseJsonResponse")]
struct ImportCourseJsonResponse {
    template_id: Option<String>,
    course_run_id: Option<String>,
    job_id: Option<String>,
    published: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportMyCalendarResponse")]
struct ImportMyCalendarResponse {
    created: usize,
    skipped: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportTrainingBlockEntryResponse")]
struct ImportTrainingBlockEntryResponse {
    external_id: String,
    job_id: Option<String>,
    decision: String,
    candidate_count: usize,
    review_warning: Option<String>,
    session_count: usize,
    provisional: bool,
    changed_fields: Vec<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportTrainingBlockInternalChangeResponse")]
struct ImportTrainingBlockInternalChangeResponse {
    external_id: String,
    decision: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ImportTrainingBlocksResponse")]
struct ImportTrainingBlocksResponse {
    review_token: String,
    blocks: Vec<ImportTrainingBlockEntryResponse>,
    internal_rows: usize,
    internal_changes: Vec<ImportTrainingBlockInternalChangeResponse>,
    imported: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InternalCoursePriceResponse")]
struct InternalCoursePriceResponse {
    amount: Option<f64>,
    currency: String,
    calculation: Option<Value>,
    fee: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackRoundResponse")]
struct CoursePeerFeedbackRoundResponse {
    number: i32,
    prompt: String,
    stage: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackAvailableAssignmentResponse")]
struct CoursePeerFeedbackAvailableAssignmentResponse {
    id: String,
    title: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackAttachmentRefResponse")]
struct CoursePeerFeedbackAttachmentRefResponse {
    version_id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackEntryResponse")]
struct CoursePeerFeedbackEntryResponse {
    #[ts(optional)]
    id: Option<String>,
    body: String,
    revision: i32,
    approved: bool,
    attachment: Option<CoursePeerFeedbackAttachmentRefResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackReviewResponse")]
struct CoursePeerFeedbackReviewResponse {
    id: String,
    approved: bool,
    feedback: Option<String>,
    scores: Value,
    dispute: Option<String>,
    resolution: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackAssignmentResponse")]
struct CoursePeerFeedbackAssignmentResponse {
    body: String,
    feedback: Option<String>,
    scores: Value,
    attachment: Option<CoursePeerFeedbackAttachmentRefResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackReceivedResponse")]
struct CoursePeerFeedbackReceivedResponse {
    feedback: Option<String>,
    scores: Value,
    dispute: Option<String>,
    resolution: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackResponse")]
struct CoursePeerFeedbackResponse {
    round_number: Option<i32>,
    rounds: Vec<CoursePeerFeedbackRoundResponse>,
    assignment_rubric: Option<Value>,
    scoring_rubric: Option<Value>,
    available_assignments: Vec<CoursePeerFeedbackAvailableAssignmentResponse>,
    prompt: Option<String>,
    stage: Option<String>,
    can_write: bool,
    can_moderate: bool,
    entries: Vec<CoursePeerFeedbackEntryResponse>,
    reviews: Vec<CoursePeerFeedbackReviewResponse>,
    assignment: Option<CoursePeerFeedbackAssignmentResponse>,
    received: Option<CoursePeerFeedbackReceivedResponse>,
    own_entry: Option<CoursePeerFeedbackEntryResponse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CoursePeerFeedbackAttachmentResponse")]
struct CoursePeerFeedbackAttachmentResponse {
    version_id: String,
    size_bytes: i64,
    sha256: String,
    name: String,
    mime_type: String,
}

pub(super) fn entries(cfg: &Config) -> Result<Vec<DeclEntry>, String> {
    Ok(vec![
        DeclEntry::of::<CoursePeerFeedbackRoundResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackAvailableAssignmentResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackAttachmentRefResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackEntryResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackReviewResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackAssignmentResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackReceivedResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackResponse>(cfg)?,
        DeclEntry::of::<CoursePeerFeedbackAttachmentResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerBlockRowResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerBlocksResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerDecisionItemResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackDirectoryItemResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackDirectoryResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackProfileResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackQualificationResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackReviewResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackDetailResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerFeedbackResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerRosterPersonResponse>(cfg)?,
        DeclEntry::of::<CompanyLecturerRosterResponse>(cfg)?,
        DeclEntry::of::<CompanyLmsActivationResponse>(cfg)?,
        DeclEntry::of::<CompanyMonthlySpendingItemResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantAccessResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantAssignableCourseItemResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantAssignableCoursesResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantHistoryItemResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantHistoryResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantOverviewItemResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantOverviewResponse>(cfg)?,
        DeclEntry::of::<CompanyParticipantItemResponse>(cfg)?,
        DeclEntry::of::<CompanyPremiumSettingItemResponse>(cfg)?,
        DeclEntry::of::<CompanyRejectedLecturerItemResponse>(cfg)?,
        DeclEntry::of::<ConfigureCompensationPolicyResponse>(cfg)?,
        DeclEntry::of::<ContactVisibilityPreferencesResponse>(cfg)?,
        DeclEntry::of::<ContractRecordItemResponse>(cfg)?,
        DeclEntry::of::<ContractRegistrationCandidateDetailResponse>(cfg)?,
        DeclEntry::of::<ContractRegistrationCandidateSummaryResponse>(cfg)?,
        DeclEntry::of::<ContractRegistrationCandidateResponse>(cfg)?,
        DeclEntry::of::<ControlCenterUnstaffedItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterMissingDocumentItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterCancellationItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterOverdueTaskItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterRequestItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterExpiringContractItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterExpiringQualificationItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterPreparationItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterQualityItemResponse>(cfg)?,
        DeclEntry::of::<ControlCenterResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCourseOptionResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCourseSessionPreviewResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCourseOfferPreviewResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCoursePreviewResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCourseSaveResponse>(cfg)?,
        DeclEntry::of::<CopyTrainingCourseResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentActionResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsRubricLevelResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsRubricCriterionResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsListItemResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsExtensionResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsTeamResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsAttemptReviewResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsAttemptResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsDetailResponse>(cfg)?,
        DeclEntry::of::<CourseAssignmentsResponse>(cfg)?,
        DeclEntry::of::<CourseCardReadinessItemResponse>(cfg)?,
        DeclEntry::of::<CourseCatalogueJsonApplyResponse>(cfg)?,
        DeclEntry::of::<CourseChatProtectionToggleResponse>(cfg)?,
        DeclEntry::of::<CourseChatProtectionResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutItemResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutStaffResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutFollowupTaskResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutFollowupItemResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutFollowupsCursorResponse>(cfg)?,
        DeclEntry::of::<CourseCloseoutFollowupsResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionPolicyHeadResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionPolicyFrameworkResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionPolicyAssignmentResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionPolicyResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionStatusExceptionResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionStatusAssignmentResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionStatusCompetencyResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionStatusPolicyResponse>(cfg)?,
        DeclEntry::of::<CourseCompletionStatusResponse>(cfg)?,
        DeclEntry::of::<CourseContentBodyResponse>(cfg)?,
        DeclEntry::of::<CourseContentBlockResponse>(cfg)?,
        DeclEntry::of::<CourseContentLessonResponse>(cfg)?,
        DeclEntry::of::<CourseContentModuleResponse>(cfg)?,
        DeclEntry::of::<CourseContentCurriculumResponse>(cfg)?,
        DeclEntry::of::<CourseContentVersionSummaryResponse>(cfg)?,
        DeclEntry::of::<CourseContentReviewResponse>(cfg)?,
        DeclEntry::of::<CourseContentStudioResponse>(cfg)?,
        DeclEntry::of::<CourseCreatorDraftResponse>(cfg)?,
        DeclEntry::of::<CourseEnrolmentCandidateItemResponse>(cfg)?,
        DeclEntry::of::<CourseEnrolmentItemResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationCommentItemResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationCommentsResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationTargetResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationMineResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationSummaryResponse>(cfg)?,
        DeclEntry::of::<CourseEvaluationsResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateNavResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateDraftResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateTimeAllowanceResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateRowResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateFullResponse>(cfg)?,
        DeclEntry::of::<CourseExamStateResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookPolicyResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookBestAttemptResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookPreviewResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookRecordResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookLearnerResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookExportGradeResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookExportItemResponse>(cfg)?,
        DeclEntry::of::<CourseGradebookHistoryResponse>(cfg)?,
        DeclEntry::of::<CourseJsonBatchExistingCandidateResponse>(cfg)?,
        DeclEntry::of::<CourseJsonExportMaterialResponse>(cfg)?,
        DeclEntry::of::<CourseJsonExportResponse>(cfg)?,
        DeclEntry::of::<CourseJsonLecturerCandidateResponse>(cfg)?,
        DeclEntry::of::<CourseLessonLogReceiptResponse>(cfg)?,
        DeclEntry::of::<CourseLessonLogDetailResponse>(cfg)?,
        DeclEntry::of::<CourseLessonLogListResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunSessionResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryStartOnlySessionResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryClaimProfileResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryJobClaimResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryOwnClaimResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunJobResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunTopicResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunOrganisationResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunTemplateSummaryResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryRunItemResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryFacetLecturerResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryFacetCompanyResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryFacetsResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryExportTopicResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryExportCourseResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryExportSessionResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryExportRunResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryExportResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryCodeItemResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryBlockSourceResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryBlockResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryReferenceResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryTemplateTopicResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryTemplateItemResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryLinkedItemResponse>(cfg)?,
        DeclEntry::of::<CourseLibraryResponse>(cfg)?,
        DeclEntry::of::<CourseLtiAgsGradeResultResponse>(cfg)?,
        DeclEntry::of::<CourseLtiAgsGradeItemResponse>(cfg)?,
        DeclEntry::of::<CourseLtiToolLinkResponse>(cfg)?,
        DeclEntry::of::<CourseLtiToolItemResponse>(cfg)?,
        DeclEntry::of::<CourseLtiToolsResponse>(cfg)?,
        DeclEntry::of::<CourseOfferPublicationPreviewResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessCheckItemResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessPreparedDayResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessSettingsResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessExamDecisionResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessAccessCheckResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessOutlineDocumentResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessTeachingOutlineResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessTaskResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessLecturerResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessResponsiblePersonResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessDocumentResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessJobResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessItemResponse>(cfg)?,
        DeclEntry::of::<CourseReadinessOverviewItemResponse>(cfg)?,
        DeclEntry::of::<CourseRunJobDefaultSessionResponse>(cfg)?,
        DeclEntry::of::<CourseRunJobDefaultsResponse>(cfg)?,
        DeclEntry::of::<CourseSeriesClassItemResponse>(cfg)?,
        DeclEntry::of::<CourseSeriesForRunSessionResponse>(cfg)?,
        DeclEntry::of::<CourseSeriesForRunEntryResponse>(cfg)?,
        DeclEntry::of::<CourseSeriesForRunResponse>(cfg)?,
        DeclEntry::of::<CourseSessionRegisterRowResponse>(cfg)?,
        DeclEntry::of::<CourseSessionRegisterHistoryResponse>(cfg)?,
        DeclEntry::of::<CourseSessionRegisterEvidenceResponse>(cfg)?,
        DeclEntry::of::<CourseSessionRegisterResponse>(cfg)?,
        DeclEntry::of::<CourseStartPlanningItemResponse>(cfg)?,
        DeclEntry::of::<CourseStartPlanningStaffResponse>(cfg)?,
        DeclEntry::of::<CourseStartPlanningResponse>(cfg)?,
        DeclEntry::of::<CourseSubmissionEntryResponse>(cfg)?,
        DeclEntry::of::<CourseSubmissionsResponse>(cfg)?,
        DeclEntry::of::<CourseTemplatePlanningBudgetResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamVersionResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamDefinitionResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamTimeAllowanceRowResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamTimeAllowancesResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamImportDraftResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamSubmissionResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamAttemptResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamReviewResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamGradeExportRowResponse>(cfg)?,
        DeclEntry::of::<CourseTextExamGradeExportResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookPolicyResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookSourceResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookReviewResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookExemptionResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookHistoryItemResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookResponse>(cfg)?,
        DeclEntry::of::<CourseWeightedGradebookCommandResponse>(cfg)?,
        DeclEntry::of::<CourseWithdrawalWindowResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceAccessResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceContactOptionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceContactResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceMeetingLinkResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceResourceResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceShareOptionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuestionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspacePreparationResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceRosterSessionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceRosterEntryResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceAttendanceHistoryResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuizDraftResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuizPoolResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuizQuestionSourceResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuizQuestionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceQuizResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceFeedbackResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceFeedbackSummaryResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceRepeatRequestResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceCompletionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceNotebookResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceExamDocumentResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceExamsResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceSessionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionSavedResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionIdResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionQuizResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionVersionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionRevisionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceActionResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceNavigationAccessResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceNavigationCourseResponse>(cfg)?,
        DeclEntry::of::<CourseWorkspaceNavigationResponse>(cfg)?,
        DeclEntry::of::<CourseXapiDeliveryMonitorResponse>(cfg)?,
        DeclEntry::of::<CourseXapiActorAccountResponse>(cfg)?,
        DeclEntry::of::<CourseXapiActorResponse>(cfg)?,
        DeclEntry::of::<CourseXapiVerbResponse>(cfg)?,
        DeclEntry::of::<CourseXapiStatementResponse>(cfg)?,
        DeclEntry::of::<CourseXapiStatementsResponse>(cfg)?,
        DeclEntry::of::<CreateAccountingExportResponse>(cfg)?,
        DeclEntry::of::<CreateMyPersonalEventSeriesResponse>(cfg)?,
        DeclEntry::of::<DashboardNextCoursePreparationStepResponse>(cfg)?,
        DeclEntry::of::<DashboardNextCoursePreparationResponse>(cfg)?,
        DeclEntry::of::<DashboardPreferencesResponse>(cfg)?,
        DeclEntry::of::<DeleteChatArchiveResponse>(cfg)?,
        DeclEntry::of::<DeletionContactChoiceItemResponse>(cfg)?,
        DeclEntry::of::<DeletionContactChoicesResponse>(cfg)?,
        DeclEntry::of::<DeliveryHistorySubmissionResponse>(cfg)?,
        DeclEntry::of::<DeliveryHistoryEventResponse>(cfg)?,
        DeclEntry::of::<DeliveryHistoryResponse>(cfg)?,
        DeclEntry::of::<DeliveryPreferencesResponse>(cfg)?,
        DeclEntry::of::<DeliverySessionSubmissionResponse>(cfg)?,
        DeclEntry::of::<DeliverySessionResponse>(cfg)?,
        DeclEntry::of::<DeliverySessionsResponse>(cfg)?,
        DeclEntry::of::<DocumentDiscoveryCursorResponse>(cfg)?,
        DeclEntry::of::<DocumentDiscoveryItemResponse>(cfg)?,
        DeclEntry::of::<DocumentDiscoveryResponse>(cfg)?,
        DeclEntry::of::<DocumentIndexDocumentResponse>(cfg)?,
        DeclEntry::of::<DocumentIndexVersionResponse>(cfg)?,
        DeclEntry::of::<DocumentIndexPdfRefResponse>(cfg)?,
        DeclEntry::of::<DocumentIndexResponse>(cfg)?,
        DeclEntry::of::<EditMessageWithMentionsResponse>(cfg)?,
        DeclEntry::of::<EnquiryContextOptionResponse>(cfg)?,
        DeclEntry::of::<EnquiryContextResponse>(cfg)?,
        DeclEntry::of::<EnquiryDetailHistoryItemResponse>(cfg)?,
        DeclEntry::of::<EnquiryDetailResponse>(cfg)?,
        DeclEntry::of::<EnquiryInboxItemResponse>(cfg)?,
        DeclEntry::of::<EnquiryInboxCursorResponse>(cfg)?,
        DeclEntry::of::<EnquiryInboxResponse>(cfg)?,
        DeclEntry::of::<EscalateTrainingIssueResponse>(cfg)?,
        DeclEntry::of::<ExpenseReceiptDownloadResponse>(cfg)?,
        DeclEntry::of::<ExportAdminAuditEventPaymentResponse>(cfg)?,
        DeclEntry::of::<ExportAdminAuditEventItemResponse>(cfg)?,
        DeclEntry::of::<ExportAdminAuditEventsResponse>(cfg)?,
        DeclEntry::of::<ExportChatArchiveRoomResponse>(cfg)?,
        DeclEntry::of::<ExportChatArchiveReactionResponse>(cfg)?,
        DeclEntry::of::<ExportChatArchiveMessageResponse>(cfg)?,
        DeclEntry::of::<ExportChatArchiveResponse>(cfg)?,
        DeclEntry::of::<ExportMyCalendarItemResponse>(cfg)?,
        DeclEntry::of::<FinanceEarningsItemResponse>(cfg)?,
        DeclEntry::of::<FinanceEarningsExportItemResponse>(cfg)?,
        DeclEntry::of::<FinanceForecastMonthResponse>(cfg)?,
        DeclEntry::of::<FinanceForecastResponse>(cfg)?,
        DeclEntry::of::<FinancePendingInvoiceExceptionItemResponse>(cfg)?,
        DeclEntry::of::<ForumPostItemResponse>(cfg)?,
        DeclEntry::of::<ForumReportItemResponse>(cfg)?,
        DeclEntry::of::<ForumThreadResponse>(cfg)?,
        DeclEntry::of::<ForumThreadSummaryItemResponse>(cfg)?,
        DeclEntry::of::<GetMailConfigurationTestResponse>(cfg)?,
        DeclEntry::of::<GetMailConfigurationSmtpResponse>(cfg)?,
        DeclEntry::of::<GetMailConfigurationImapResponse>(cfg)?,
        DeclEntry::of::<GetMailConfigurationResponse>(cfg)?,
        DeclEntry::of::<GetMyCalendarColorPreferencesResponse>(cfg)?,
        DeclEntry::of::<GetWelcomeProgressResponse>(cfg)?,
        DeclEntry::of::<GlobalCalendarEventItemResponse>(cfg)?,
        DeclEntry::of::<GlobalCalendarEventsCursorResponse>(cfg)?,
        DeclEntry::of::<GlobalCalendarEventsResponse>(cfg)?,
        DeclEntry::of::<ImportChatArchiveResponse>(cfg)?,
        DeclEntry::of::<ImportCourseJsonResponse>(cfg)?,
        DeclEntry::of::<ImportMyCalendarResponse>(cfg)?,
        DeclEntry::of::<ImportTrainingBlockEntryResponse>(cfg)?,
        DeclEntry::of::<ImportTrainingBlockInternalChangeResponse>(cfg)?,
        DeclEntry::of::<ImportTrainingBlocksResponse>(cfg)?,
        DeclEntry::of::<InternalCoursePriceResponse>(cfg)?,
    ])
}
