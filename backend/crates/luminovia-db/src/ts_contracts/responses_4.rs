use super::DeclEntry;
use crate::invoice_repository::jobs::views::Filters as JobViewFilters;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::{Config, TS};

pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "review_assignment_withdrawal",
        "ReviewAssignmentWithdrawalResponse",
    ),
    (
        "review_company_invoice_intake",
        "ReviewCompanyInvoiceIntakeResponse",
    ),
    ("review_delivery", "ReviewDeliveryResponse"),
    ("review_organisation_contract", "null"),
    ("reviewable_courses", "Array<ReviewableCoursesItemResponse>"),
    ("revise_course_series", "ReviseCourseSeriesResponse"),
    ("revoke_account_api_token", "RevokeAccountApiTokenResponse"),
    (
        "save_academy_public_branding",
        "SaveAcademyPublicBrandingResponse",
    ),
    ("save_academy_white_label", "SaveAcademyWhiteLabelResponse"),
    ("save_account_profile", "SaveAccountProfileResponse"),
    (
        "save_attention_preferences",
        "SaveAttentionPreferencesResponse",
    ),
    (
        "save_calendar_subscription",
        "SaveCalendarSubscriptionResponse",
    ),
    (
        "save_company_dispatch_class",
        "SaveCompanyDispatchClassResponse",
    ),
    (
        "save_company_dispatch_settings",
        "SaveCompanyDispatchClassResponse",
    ),
    (
        "save_contact_visibility_preferences",
        "SaveContactVisibilityPreferencesResponse",
    ),
    ("save_course_evaluation", "SaveCourseEvaluationResponse"),
    ("save_course_exam_grades", "boolean"),
    ("save_course_exam_schedule", "boolean"),
    ("save_course_run", "string"),
    (
        "save_course_session_attendance",
        "SaveCourseSessionAttendanceResponse",
    ),
    ("save_course_template", "string"),
    (
        "save_dashboard_preferences",
        "SaveDashboardPreferencesResponse",
    ),
    ("save_delivery_draft", "ReviewDeliveryResponse"),
    (
        "save_delivery_preferences",
        "SaveDeliveryPreferencesResponse",
    ),
    (
        "save_document_organisation",
        "SaveDocumentOrganisationResponse",
    ),
    ("save_internal_course_prices", "number"),
    ("save_job_briefing", "SaveJobBriefingResponse"),
    (
        "save_job_matching_requirements",
        "SaveJobMatchingRequirementsResponse",
    ),
    ("save_job_view", "SaveJobViewResponse"),
    ("save_learning_program", "string"),
    (
        "save_lecturer_compensation",
        "SaveLecturerCompensationResponse",
    ),
    (
        "save_lecturer_matching_preferences",
        "SaveLecturerMatchingPreferencesResponse",
    ),
    ("save_mail_configuration", "SaveMailConfigurationResponse"),
    ("save_managed_profile", "SaveManagedProfileResponse"),
    (
        "save_managed_profile_details",
        "SaveManagedProfileDetailsResponse",
    ),
    (
        "save_my_calendar_color_preferences",
        "SaveMyCalendarColorPreferencesResponse",
    ),
    (
        "save_notification_channel_preferences",
        "SaveNotificationChannelPreferencesResponse",
    ),
    (
        "save_notification_preferences",
        "SaveNotificationPreferencesResponse | null",
    ),
    ("save_own_expertise", "null"),
    ("save_person_rating", "SavePersonRatingResponse"),
    ("save_profile_display_name", "string"),
    (
        "save_profile_topic_preferences",
        "SaveProfileTopicPreferencesResponse",
    ),
    (
        "save_qualification_evidence",
        "SaveQualificationEvidenceResponse",
    ),
    (
        "save_teaching_preparation",
        "SaveTeachingPreparationResponse",
    ),
    ("save_timesheet", "SaveTimesheetResponse"),
    (
        "save_training_delivery",
        "TrainingDeliveryViewResponse | null",
    ),
    (
        "save_training_operational_preset",
        "SaveTrainingOperationalPresetResponse",
    ),
    ("save_training_venue", "string"),
    ("save_ui_preferences", "SaveUiPreferencesResponse"),
    ("save_welcome_progress", "SaveWelcomeProgressResponse"),
    ("save_wiki_page", "SaveWikiPageResponse"),
    ("saved_job_views", "Array<SaveJobViewResponse>"),
    (
        "session_directory",
        "Array<string> | SessionDirectoryProfileResponse | null | Array<SessionDirectoryExpertiseResponse> | Array<SessionDirectoryTopicResponse>",
    ),
    ("set_account_api_access", "SetAccountApiAccessResponse"),
    ("set_account_roles", "SetAccountRolesResponse"),
    ("set_account_roles_checked", "SetAccountRolesResponse"),
    (
        "set_chat_retention_policy",
        "SetChatRetentionPolicyResponse",
    ),
    ("set_company_lecturer", "null"),
    (
        "set_company_lecturer_block",
        "SetCompanyLecturerBlockResponse",
    ),
    (
        "set_company_lms_activation",
        "SetCompanyLmsActivationResponse",
    ),
    (
        "set_company_participant_reference",
        "SetCompanyParticipantReferenceResponse",
    ),
    ("set_company_premium", "SetCompanyPremiumResponse"),
    ("set_contract_status", "null"),
    (
        "set_course_chat_protection",
        "SetCourseChatProtectionResponse",
    ),
    (
        "set_course_closeout_followup_state",
        "WorkRelatedTaskDetail",
    ),
    (
        "set_course_company_platform",
        "SetCourseCompanyPlatformResponse",
    ),
    ("set_course_exam_extra_time", "number"),
    ("set_course_exam_required", "SetCourseExamRequiredResponse"),
    (
        "set_course_meeting_link",
        "SetCourseCompanyPlatformResponse",
    ),
    ("set_favourite", "boolean"),
    ("set_job_commission", "null"),
    ("set_job_commission_daily", "null"),
    ("set_job_commission_fixed_total", "null"),
    ("set_job_waitlist", "SetJobWaitlistResponse"),
    ("set_learning_program_path_exception", "number"),
    ("set_learning_program_prerequisite", "null"),
    ("set_platform_lms_enabled", "SetPlatformLmsEnabledResponse"),
    ("set_profile_avatar", "SetProfileAvatarResponse | null"),
    ("set_training_escalation_state", "WorkRelatedTaskDetail"),
    ("share_course_exam_pdf", "string"),
    (
        "shared_availability",
        "Array<SharedAvailabilityItemResponse>",
    ),
    ("sign_course_lesson_log", "SignCourseLessonLogResponse"),
    (
        "staff_lecturer_finance_accounts",
        "Array<StaffLecturerFinanceAccountsItemResponse>",
    ),
    (
        "staff_lecturer_finance_assignments",
        "StaffLecturerFinanceAssignmentsResponse",
    ),
    (
        "staff_lecturer_finance_report",
        "StaffLecturerFinanceReportResponse",
    ),
    ("start_course_quiz_pool", "StartCourseQuizPoolResponse"),
    ("start_learning_program_course", "null"),
    ("submit_company_assignment_change", "never"),
    ("submit_company_invoice_intake", "never"),
    ("submit_course_exam", "string"),
    ("submit_course_review", "string"),
    ("submit_delivery", "ReviewDeliveryResponse"),
    (
        "substitution_candidates",
        "Array<SubstitutionCandidatesItemResponse>",
    ),
    ("support_context", "SupportContextResponse"),
    ("support_inbox", "SupportInboxResponse"),
    ("support_ticket", "SupportTicketResponse"),
    ("support_tickets", "SupportInboxResponse"),
    ("taxonomy_catalogue", "Array<TaxonomyCatalogueItemResponse>"),
    ("teaching_day", "TeachingDayResponse"),
    ("timesheet_history", "Array<TimesheetHistoryItemResponse>"),
    ("timesheets", "TimesheetsResponse"),
    (
        "topic_invitation_inbox",
        "Array<TopicInvitationInboxItemResponse>",
    ),
    (
        "topic_invitation_sent",
        "Array<TopicInvitationSentItemResponse>",
    ),
    (
        "training_assignment_compensation",
        "TrainingAssignmentCompensationResponse | null",
    ),
    (
        "training_block_review",
        "TrainingBlockReviewResponse | null",
    ),
    (
        "training_commercial_presets",
        "Array<TrainingCommercialPresetsItemResponse> | TrainingCommercialPresetsItemResponse",
    ),
    ("training_control_center", "TrainingControlCenterResponse"),
    (
        "training_delivery_view",
        "TrainingDeliveryViewResponse | null",
    ),
    (
        "training_offer_compensation",
        "TrainingOfferCompensationResponse | null",
    ),
    (
        "training_offer_creator_draft_action",
        "TrainingOfferCreatorDraftActionResponse",
    ),
    (
        "training_offer_creator_drafts",
        "Array<TrainingOfferCreatorDraftActionResponse>",
    ),
    (
        "training_offer_delivery",
        "TrainingOfferDeliveryResponse | null",
    ),
    (
        "training_operational_presets",
        "Array<SaveTrainingOperationalPresetResponse>",
    ),
    (
        "training_venue_directory",
        "Array<TrainingVenueDirectoryItemResponse>",
    ),
    ("ui_preferences", "SaveUiPreferencesResponse"),
    ("unified_search", "UnifiedSearchResponse"),
    ("wiki_attachments", "Array<WikiAttachmentsItemResponse>"),
    (
        "wiki_course_template_choices",
        "Array<WikiCourseTemplateChoicesItemResponse>",
    ),
    (
        "wiki_course_templates",
        "Array<WikiCourseTemplatesItemResponse>",
    ),
    ("wiki_page", "WikiPageResponse"),
    ("wiki_page_history", "Array<WikiPageHistoryItemResponse>"),
    ("wiki_pages_list", "Array<WikiPagesListItemResponse>"),
    ("work_task_history", "Array<WorkTaskHistoryItemResponse>"),
];

#[derive(Serialize, TS)]
#[ts(rename = "ReviewAssignmentWithdrawalResponse")]
struct ReviewAssignmentWithdrawalResponse {
    id: String,
    status: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewCompanyInvoiceIntakeAgreementResponse")]
struct ReviewCompanyInvoiceIntakeAgreementResponse {
    claim_id: String,
    job_id: String,
    title: String,
    accepted_charge: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewCompanyInvoiceIntakeResponse")]
struct ReviewCompanyInvoiceIntakeResponse {
    id: String,
    status: String,
    version: i32,
    agreements: Vec<ReviewCompanyInvoiceIntakeAgreementResponse>,
    submitted_at: String,
    reviewed_at: Option<String>,
    organisation_id: Option<String>,
    organisation_name: Option<String>,
    number: Option<String>,
    issued_on: Option<String>,
    due_on: Option<String>,
    currency: Option<String>,
    total_amount: Option<String>,
    accepted_amount: Option<String>,
    difference_reason: Option<String>,
    review_reason: Option<String>,
    document_id: Option<String>,
    document_version_id: Option<String>,
    pdf_name: Option<String>,
    invoice_id: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewDeliveryDraftResponse")]
struct ReviewDeliveryDraftResponse {
    outcome: String,
    actual_start: Option<String>,
    actual_end: Option<String>,
    time_zone: String,
    notes: String,
    correction_reason: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewDeliverySubmissionResponse")]
struct ReviewDeliverySubmissionResponse {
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

#[derive(Serialize, TS)]
#[ts(rename = "ReviewDeliveryResponse")]
struct ReviewDeliveryResponse {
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
    draft: Option<ReviewDeliveryDraftResponse>,
    submission: Option<ReviewDeliverySubmissionResponse>,
    invoice_id: Option<String>,
    can_edit: bool,
    can_review: bool,
    can_customer_confirm: bool,
    customer_confirmed: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewableCoursesReviewResponse")]
struct ReviewableCoursesReviewResponse {
    id: String,
    rating: i32,
    comment: String,
    version: i32,
    hidden: bool,
    moderation_reason: String,
    deleted: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviewableCoursesItemResponse")]
struct ReviewableCoursesItemResponse {
    course_run_id: String,
    title: String,
    lecturer_id: String,
    lecturer_name: String,
    ends_at: String,
    review: Option<ReviewableCoursesReviewResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviseCourseSeriesConflictResponse")]
struct ReviseCourseSeriesConflictResponse {
    run_no: i64,
    session_no: i64,
    reason: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "ReviseCourseSeriesResponse")]
struct ReviseCourseSeriesResponse {
    run_ids: Vec<String>,
    conflicts: Vec<ReviseCourseSeriesConflictResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "RevokeAccountApiTokenResponse")]
struct RevokeAccountApiTokenResponse {
    id: String,
    label: String,
    scopes: Vec<String>,
    created_at: String,
    expires_at: String,
    last_used_at: Option<String>,
    revoked_at: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveAcademyPublicBrandingResponse")]
struct SaveAcademyPublicBrandingResponse {
    installation_id: String,
    version: i32,
    name: Option<String>,
    short_name: Option<String>,
    theme_color: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveAcademyWhiteLabelLinksResponse")]
struct SaveAcademyWhiteLabelLinksResponse {
    installation_id: String,
    version: i32,
    support_url: Option<String>,
    privacy_url: Option<String>,
    legal_url: Option<String>,
    terms_url: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveAcademyWhiteLabelResponse")]
struct SaveAcademyWhiteLabelResponse {
    branding: SaveAcademyPublicBrandingResponse,
    links: SaveAcademyWhiteLabelLinksResponse,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveAccountProfileResponse")]
struct SaveAccountProfileResponse {
    profile: BTreeMap<String, Value>,
    roles: Vec<String>,
    permissions: Vec<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveAttentionPreferencesResponse")]
struct SaveAttentionPreferencesResponse {
    enabled: bool,
    start_time: String,
    end_time: String,
    time_zone: String,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCalendarSubscriptionResponse")]
struct SaveCalendarSubscriptionResponse {
    id: String,
    label: String,
    include_private: bool,
    version: i32,
    expires_at: String,
    revoked_at: Option<String>,
    created_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCompanyDispatchClassItemResponse")]
struct SaveCompanyDispatchClassItemResponse {
    id: String,
    name: String,
    meeting_url: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCompanyDispatchClassContactResponse")]
struct SaveCompanyDispatchClassContactResponse {
    id: String,
    name: String,
    email: String,
    phone: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCompanyDispatchClassResponse")]
struct SaveCompanyDispatchClassResponse {
    classes: Vec<SaveCompanyDispatchClassItemResponse>,
    contacts: Vec<SaveCompanyDispatchClassContactResponse>,
    contact_id: Option<String>,
    contact_source: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveContactVisibilityPreferencesResponse")]
struct SaveContactVisibilityPreferencesResponse {
    email_address: Option<String>,
    phone_number: Option<String>,
    can_share: bool,
    phone_visible: bool,
    email_visible: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCourseEvaluationResponse")]
struct SaveCourseEvaluationResponse {
    rater_role: String,
    subject_kind: String,
    subject_id: String,
    label: String,
    score: i32,
    comment: String,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveCourseSessionAttendanceResponse")]
struct SaveCourseSessionAttendanceResponse {
    status: String,
    version: i32,
    minutes: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveDashboardPreferencesResponse")]
struct SaveDashboardPreferencesResponse {
    widget_order: Vec<String>,
    hidden_widgets: Vec<String>,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveDeliveryPreferencesResponse")]
struct SaveDeliveryPreferencesResponse {
    email_enabled: bool,
    quiet_start: Option<String>,
    quiet_end: Option<String>,
    time_zone: String,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveDocumentOrganisationResponse")]
struct SaveDocumentOrganisationResponse {
    version: i32,
    tags: Vec<String>,
    folder: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveJobBriefingFallbackContactResponse")]
struct SaveJobBriefingFallbackContactResponse {
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveJobBriefingResponse")]
struct SaveJobBriefingResponse {
    version: i32,
    contact_visibility: String,
    has_contact: bool,
    contact_visible: bool,
    can_manage: bool,
    can_edit: bool,
    fallback_contact: Option<SaveJobBriefingFallbackContactResponse>,
    reference_url: String,
    reference_label: String,
    reference_description: String,
    contact_name: String,
    contact_email: String,
    contact_phone: String,
    contact_description: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveJobMatchingRequirementsResponse")]
struct SaveJobMatchingRequirementsResponse {
    version: i32,
    can_edit: bool,
    can_admin_override: bool,
    qualification_topics: Vec<String>,
    teaching_languages: Vec<String>,
    document_evidence_required: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveJobViewResponse")]
struct SaveJobViewResponse {
    id: String,
    name: String,
    filters: JobViewFilters,
    version: i32,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveLecturerCompensationResponse")]
struct SaveLecturerCompensationResponse {
    mode: String,
    percent: String,
    daily_rate: String,
    currency: String,
    version: i32,
    is_customized: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveLecturerMatchingPreferencesResponse")]
struct SaveLecturerMatchingPreferencesResponse {
    version: i32,
    delivery_formats: Vec<String>,
    teaching_languages: Vec<String>,
    teaching_days: Vec<i32>,
    teaching_start: Option<String>,
    teaching_end: Option<String>,
    urgent_cover: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveMailConfigurationTestResponse")]
struct SaveMailConfigurationTestResponse {
    status: String,
    error_code: Option<String>,
    created_at: String,
    finished_at: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveMailConfigurationSmtpResponse")]
struct SaveMailConfigurationSmtpResponse {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    credentials_configured: bool,
    last_test: Option<SaveMailConfigurationTestResponse>,
    sender_name: Option<String>,
    sender_email: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveMailConfigurationImapResponse")]
struct SaveMailConfigurationImapResponse {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    credentials_configured: bool,
    last_test: Option<SaveMailConfigurationTestResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveMailConfigurationResponse")]
struct SaveMailConfigurationResponse {
    version: i32,
    smtp: SaveMailConfigurationSmtpResponse,
    imap: SaveMailConfigurationImapResponse,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveManagedProfileResponse")]
struct SaveManagedProfileResponse {
    display_name: String,
    locale: String,
    time_zone: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveManagedProfileDetailsResponse")]
struct SaveManagedProfileDetailsResponse {
    id: String,
    display_name: String,
    bio_de: Option<String>,
    bio_en: Option<String>,
    phone: Option<String>,
    time_zone: String,
    locale: String,
    country: String,
    teaching_experience: String,
    languages: Vec<String>,
    labels: Vec<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveMyCalendarColorPreferencesResponse")]
struct SaveMyCalendarColorPreferencesResponse {
    personal_event_color: String,
    assignment_event_color: String,
    customer_event_color: String,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveNotificationChannelPreferencesResponse")]
struct SaveNotificationChannelPreferencesResponse {
    version: i32,
    channels: BTreeMap<String, BTreeMap<String, bool>>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveNotificationPreferencesResponse")]
struct SaveNotificationPreferencesResponse {
    version: i32,
    chat: bool,
    forum: bool,
    job_updates: bool,
    reminders: bool,
    events: bool,
    invoices: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SavePersonRatingResponse")]
struct SavePersonRatingResponse {
    stars: i32,
    comment: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveProfileTopicPreferencesResponse")]
struct SaveProfileTopicPreferencesResponse {
    can_share: bool,
    visible: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveQualificationEvidenceItemResponse")]
struct SaveQualificationEvidenceItemResponse {
    id: String,
    version_id: String,
    document_id: String,
    name: String,
    sha256: String,
    created_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveQualificationEvidenceResponse")]
struct SaveQualificationEvidenceResponse {
    user_id: String,
    topic_id: String,
    verified: bool,
    valid_until: Option<String>,
    version: i32,
    evidence: Option<SaveQualificationEvidenceItemResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveTeachingPreparationResponse")]
struct SaveTeachingPreparationResponse {
    materials_ready: bool,
    location_ready: bool,
    contact_ready: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveTimesheetResponse")]
struct SaveTimesheetResponse {
    id: String,
    session_id: String,
    lecturer_id: String,
    starts_at: String,
    ends_at: String,
    break_minutes: i32,
    note: String,
    state: String,
    version: i32,
    reviewed_by: Option<String>,
    reviewed_at: Option<String>,
    review_note: String,
    created_at: String,
    updated_at: String,
    claim_id: String,
    job_id: String,
    title: String,
    lecturer_name: String,
    time_zone: String,
    minutes: i64,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveTrainingOperationalPresetResponse")]
struct SaveTrainingOperationalPresetResponse {
    id: String,
    name: String,
    config: Value,
    revision: i32,
    archived_at: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveUiPreferencesResponse")]
struct SaveUiPreferencesResponse {
    language: String,
    theme: String,
    sidebar_collapsed: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveWelcomeProgressResponse")]
struct SaveWelcomeProgressResponse {
    step: String,
    status: String,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SaveWikiPageResponse")]
struct SaveWikiPageResponse {
    page_id: String,
    version: i32,
    published_version: Option<i32>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SessionDirectoryProfileResponse")]
struct SessionDirectoryProfileResponse {
    id: String,
    display_name: String,
    active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    luminovia_user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    bio_de: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    bio_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    time_zone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    locale: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SessionDirectoryExpertiseResponse")]
struct SessionDirectoryExpertiseResponse {
    user_id: String,
    topic_id: String,
    verified: bool,
    valid_until: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SessionDirectoryTopicResponse")]
struct SessionDirectoryTopicResponse {
    id: String,
    label_de: String,
    label_en: String,
    archived_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    description_de: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    description_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    aliases: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    version: Option<i32>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetAccountApiAccessResponse")]
struct SetAccountApiAccessResponse {
    eligible: bool,
    scopes: Vec<String>,
    tokens: Vec<RevokeAccountApiTokenResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetAccountRolesResponse")]
struct SetAccountRolesResponse {
    id: String,
    roles: Vec<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetChatRetentionPolicyResponse")]
struct SetChatRetentionPolicyResponse {
    hours: Option<i32>,
    default_hours: i32,
    version: i32,
    can_edit: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCompanyLecturerBlockResponse")]
struct SetCompanyLecturerBlockResponse {
    lecturer_id: String,
    display_name: String,
    blocked: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCompanyLmsActivationResponse")]
struct SetCompanyLmsActivationResponse {
    entitled: bool,
    active: bool,
    delegated: bool,
    version: i32,
    can_delegate: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCompanyParticipantReferenceResponse")]
struct SetCompanyParticipantReferenceResponse {
    company_reference: Option<String>,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCompanyPremiumResponse")]
struct SetCompanyPremiumResponse {
    status: String,
    enabled: bool,
    version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    organisation_created: Option<bool>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCourseChatProtectionScopeResponse")]
struct SetCourseChatProtectionScopeResponse {
    enabled: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCourseChatProtectionResponse")]
struct SetCourseChatProtectionResponse {
    global: Option<SetCourseChatProtectionScopeResponse>,
    company: Option<SetCourseChatProtectionScopeResponse>,
    global_enforced: bool,
    can_write: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCourseCompanyPlatformResponse")]
struct SetCourseCompanyPlatformResponse {
    url: Option<String>,
    version: i32,
    can_edit: bool,
    company_platform: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetCourseExamRequiredResponse")]
struct SetCourseExamRequiredResponse {
    required: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetJobWaitlistResponse")]
struct SetJobWaitlistResponse {
    job_id: String,
    title: String,
    joined: bool,
    available: bool,
    can_join: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetPlatformLmsEnabledResponse")]
struct SetPlatformLmsEnabledResponse {
    enabled: bool,
    version: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SetProfileAvatarResponse")]
struct SetProfileAvatarResponse {
    version_id: String,
    updated_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SharedAvailabilityItemResponse")]
struct SharedAvailabilityItemResponse {
    id: String,
    user_id: String,
    kind: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    display_name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SignCourseLessonLogResponse")]
struct SignCourseLessonLogResponse {
    revision: i32,
    lecturer_name: String,
    scheduled_start: String,
    scheduled_end: String,
    time_zone: String,
    topic: String,
    description: String,
    signed_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceAccountsItemResponse")]
struct StaffLecturerFinanceAccountsItemResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceCurrencyResponse")]
struct StaffLecturerFinanceCurrencyResponse {
    currency: String,
    confirmed_fee: String,
    gross: Option<String>,
    platform: Option<String>,
    missing_gross: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    invoiced: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    outstanding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    paid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    invoice_count: Option<i64>,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceAssignmentsItemResponse")]
struct StaffLecturerFinanceAssignmentsItemResponse {
    claim_id: String,
    job_id: Option<String>,
    title: String,
    starts_at: String,
    ends_at: String,
    state: String,
    sessions: i64,
    teaching_minutes: f64,
    currency: String,
    confirmed_fee: String,
    gross: Option<String>,
    platform: Option<String>,
    company_internal: bool,
    fee_in_period: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceAssignmentsSummaryResponse")]
struct StaffLecturerFinanceAssignmentsSummaryResponse {
    assignments: i64,
    completed: i64,
    upcoming: i64,
    in_progress: i64,
    currencies: Vec<StaffLecturerFinanceCurrencyResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceAssignmentsCursorResponse")]
struct StaffLecturerFinanceAssignmentsCursorResponse {
    at: String,
    claim_id: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceAssignmentsResponse")]
struct StaffLecturerFinanceAssignmentsResponse {
    items: Vec<StaffLecturerFinanceAssignmentsItemResponse>,
    can_gross: bool,
    summary: Option<StaffLecturerFinanceAssignmentsSummaryResponse>,
    next_cursor: Option<StaffLecturerFinanceAssignmentsCursorResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceReportMonthResponse")]
struct StaffLecturerFinanceReportMonthResponse {
    month: String,
    assignments: i64,
    sessions: i64,
    teaching_minutes: f64,
    currencies: Vec<StaffLecturerFinanceCurrencyResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceReportTotalsResponse")]
struct StaffLecturerFinanceReportTotalsResponse {
    assignments: i64,
    sessions: i64,
    teaching_minutes: f64,
    currencies: Vec<StaffLecturerFinanceCurrencyResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "StaffLecturerFinanceReportResponse")]
struct StaffLecturerFinanceReportResponse {
    lecturer: StaffLecturerFinanceAccountsItemResponse,
    time_zone: String,
    can_gross: bool,
    months: Vec<StaffLecturerFinanceReportMonthResponse>,
    totals: StaffLecturerFinanceReportTotalsResponse,
}

#[derive(Serialize, TS)]
#[ts(rename = "StartCourseQuizPoolResponse")]
struct StartCourseQuizPoolResponse {
    request_id: String,
    attempt_number: i32,
}

#[derive(Serialize, TS)]
#[ts(rename = "SubstitutionCandidatesItemResponse")]
struct SubstitutionCandidatesItemResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportContextStaffResponse")]
struct SupportContextStaffResponse {
    id: String,
    name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportContextChoiceResponse")]
struct SupportContextChoiceResponse {
    id: String,
    label: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportContextReportItemResponse")]
struct SupportContextReportItemResponse {
    category: String,
    total: i64,
    outstanding: i64,
    resolution_hours: Option<f64>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportContextResponse")]
struct SupportContextResponse {
    can_manage: bool,
    staff: Vec<SupportContextStaffResponse>,
    courses: Vec<SupportContextChoiceResponse>,
    claims: Vec<SupportContextChoiceResponse>,
    organisations: Vec<SupportContextChoiceResponse>,
    report: Vec<SupportContextReportItemResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportInboxItemResponse")]
struct SupportInboxItemResponse {
    id: String,
    title: String,
    category: String,
    status: String,
    priority: String,
    version: i32,
    created_at: String,
    updated_at: String,
    requester_name: Option<String>,
    assigned_name: Option<String>,
    mine: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportInboxCursorResponse")]
struct SupportInboxCursorResponse {
    at: String,
    id: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportInboxResponse")]
struct SupportInboxResponse {
    items: Vec<SupportInboxItemResponse>,
    has_more: bool,
    next_cursor: Option<SupportInboxCursorResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportTicketMessageResponse")]
struct SupportTicketMessageResponse {
    id: String,
    created_at: String,
    author_name: Option<String>,
    body: Option<String>,
    internal: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportTicketEventResponse")]
struct SupportTicketEventResponse {
    id: String,
    created_at: String,
    actor_name: Option<String>,
    action: Option<String>,
    reason: Option<String>,
    previous_status: Option<String>,
    new_status: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportTicketAttachmentResponse")]
struct SupportTicketAttachmentResponse {
    id: String,
    created_at: String,
    document_id: Option<String>,
    version_id: Option<String>,
    name: Option<String>,
    internal: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "SupportTicketResponse")]
struct SupportTicketResponse {
    id: String,
    title: String,
    category: String,
    status: String,
    priority: String,
    version: i32,
    created_at: String,
    updated_at: String,
    requester_name: Option<String>,
    assigned_name: Option<String>,
    mine: bool,
    description: Option<String>,
    assigned_to: Option<String>,
    course_run_id: Option<String>,
    claim_id: Option<String>,
    organisation_id: Option<String>,
    resolved_at: Option<String>,
    closed_at: Option<String>,
    can_manage: bool,
    can_reopen: bool,
    messages: Vec<SupportTicketMessageResponse>,
    events: Vec<SupportTicketEventResponse>,
    attachments: Vec<SupportTicketAttachmentResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TaxonomyCatalogueCourseResponse")]
struct TaxonomyCatalogueCourseResponse {
    id: String,
    title: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TaxonomyCatalogueItemResponse")]
struct TaxonomyCatalogueItemResponse {
    id: String,
    label_de: String,
    label_en: String,
    kind: String,
    parent_id: Option<String>,
    aliases: Vec<String>,
    archived_at: Option<String>,
    version: i32,
    description_de: String,
    description_en: String,
    related_courses: Vec<TaxonomyCatalogueCourseResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDayContactResponse")]
struct TeachingDayContactResponse {
    name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDaySharedPrepResponse")]
struct TeachingDaySharedPrepResponse {
    done: i64,
    total: i64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDayResourceResponse")]
struct TeachingDayResourceResponse {
    id: String,
    name: String,
    version_id: String,
    sha256: String,
    category: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDayDocumentResponse")]
struct TeachingDayDocumentResponse {
    id: String,
    name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDaySessionResponse")]
struct TeachingDaySessionResponse {
    id: String,
    claim_id: String,
    job_id: String,
    title: String,
    time_zone: String,
    delivery_type: String,
    starts_at: String,
    ends_at: String,
    customer_name: Option<String>,
    location: Option<String>,
    course_run_id: Option<String>,
    course_materials_available: bool,
    preparation: SaveTeachingPreparationResponse,
    course_contact: Option<TeachingDayContactResponse>,
    shared_preparation: Option<TeachingDaySharedPrepResponse>,
    course_resources: Vec<TeachingDayResourceResponse>,
    course_resource_count: i64,
    documents: Vec<TeachingDayDocumentResponse>,
    document_count: i64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TeachingDayResponse")]
struct TeachingDayResponse {
    day: String,
    time_zone: String,
    sessions: Vec<TeachingDaySessionResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TimesheetHistoryStateResponse")]
struct TimesheetHistoryStateResponse {
    id: String,
    session_id: String,
    lecturer_id: String,
    starts_at: String,
    ends_at: String,
    break_minutes: i32,
    note: String,
    state: String,
    version: i32,
    reviewed_by: Option<String>,
    reviewed_at: Option<String>,
    review_note: String,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TimesheetHistoryItemResponse")]
struct TimesheetHistoryItemResponse {
    id: String,
    timesheet_id: String,
    actor_id: Option<String>,
    action: String,
    before_state: Option<TimesheetHistoryStateResponse>,
    after_state: SaveTimesheetResponse,
    created_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TimesheetsSessionResponse")]
struct TimesheetsSessionResponse {
    id: String,
    claim_id: String,
    job_id: String,
    title: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    editable: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "TimesheetsResponse")]
struct TimesheetsResponse {
    time_zone: String,
    can_review: bool,
    items: Vec<SaveTimesheetResponse>,
    sessions: Vec<TimesheetsSessionResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TopicInvitationInboxItemResponse")]
struct TopicInvitationInboxItemResponse {
    id: String,
    room_id: String,
    title: String,
    inviter_name: String,
    created_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TopicInvitationSentItemResponse")]
struct TopicInvitationSentItemResponse {
    id: String,
    invitee_id: String,
    invitee_name: String,
    created_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingAssignmentCompensationLineResponse")]
struct TrainingAssignmentCompensationLineResponse {
    kind: String,
    label: String,
    basis: String,
    units: f64,
    amount: f64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingAssignmentCompensationResponse")]
struct TrainingAssignmentCompensationResponse {
    currency: String,
    base_amount: f64,
    total_amount: f64,
    components: Vec<TrainingAssignmentCompensationLineResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingBlockReviewSessionResponse")]
struct TrainingBlockReviewSessionResponse {
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingBlockReviewParticipantResponse")]
struct TrainingBlockReviewParticipantResponse {
    lecturer_id: String,
    name: String,
    response: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingBlockReviewResponse")]
struct TrainingBlockReviewResponse {
    job_id: String,
    code: Option<String>,
    department: Option<String>,
    status: String,
    provisional: bool,
    title: Option<String>,
    description: Option<String>,
    terms: Option<String>,
    currency: Option<String>,
    rate_unit: Option<String>,
    delivery_type: Option<String>,
    location: Option<String>,
    version: i32,
    response: String,
    scheduled_minutes: f64,
    sessions: Vec<TrainingBlockReviewSessionResponse>,
    eligibility: String,
    management: bool,
    contact: String,
    course_assistance: Option<Value>,
    document_status: String,
    documents: Vec<Value>,
    lecturer_fee_cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    external_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    source_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    module_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    provisional_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    customer_fee_cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    target_margin_cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    lecturer_budget_cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    standard_fee_cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    code_reviewed_unknown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    review_flags: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    source_notes: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    publication_ready: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    responses: Option<Vec<TrainingBlockReviewParticipantResponse>>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingCommercialPresetsItemResponse")]
struct TrainingCommercialPresetsItemResponse {
    id: String,
    name: String,
    currency: String,
    revision: i32,
    rate_unit: Option<String>,
    base_rate: Option<String>,
    configuration: Value,
    updated_at: String,
    archived_at: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterEscalationResponse")]
struct TrainingControlCenterEscalationResponse {
    id: String,
    state: String,
    due_at: Option<String>,
    assignee: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterIssueResponse")]
struct TrainingControlCenterIssueResponse {
    run_id: String,
    title: String,
    starts_at: String,
    code: String,
    fingerprint: String,
    acknowledged: bool,
    escalation: Option<TrainingControlCenterEscalationResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterOperationsResponse")]
struct TrainingControlCenterOperationsResponse {
    upcoming: i64,
    active: i64,
    unstaffed: i64,
    partly_staffed: i64,
    assigned_minutes: f64,
    unassigned_minutes: f64,
    issues: Vec<TrainingControlCenterIssueResponse>,
    attention: i64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterWeekResponse")]
struct TrainingControlCenterWeekResponse {
    week: String,
    people: i64,
    free_minutes: f64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterAbsenceResponse")]
struct TrainingControlCenterAbsenceResponse {
    id: String,
    name: String,
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterCapacityResponse")]
struct TrainingControlCenterCapacityResponse {
    weeks: Vec<TrainingControlCenterWeekResponse>,
    absences: Vec<TrainingControlCenterAbsenceResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterCurrencyResponse")]
struct TrainingControlCenterCurrencyResponse {
    currency: String,
    invoiced: f64,
    received: f64,
    outstanding: f64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterOverdueResponse")]
struct TrainingControlCenterOverdueResponse {
    id: String,
    number: String,
    organisation: String,
    currency: String,
    due_on: String,
    outstanding_total: f64,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterReceivablesResponse")]
struct TrainingControlCenterReceivablesResponse {
    currencies: Vec<TrainingControlCenterCurrencyResponse>,
    overdue: Vec<TrainingControlCenterOverdueResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterOrganisationResponse")]
struct TrainingControlCenterOrganisationResponse {
    id: String,
    name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterTopicResponse")]
struct TrainingControlCenterTopicResponse {
    id: String,
    label_de: String,
    label_en: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterFiltersResponse")]
struct TrainingControlCenterFiltersResponse {
    organisations: Vec<TrainingControlCenterOrganisationResponse>,
    topics: Vec<TrainingControlCenterTopicResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingControlCenterResponse")]
struct TrainingControlCenterResponse {
    time_zone: String,
    operations: Option<TrainingControlCenterOperationsResponse>,
    capacity: Option<TrainingControlCenterCapacityResponse>,
    receivables: Option<TrainingControlCenterReceivablesResponse>,
    filters: TrainingControlCenterFiltersResponse,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingDeliveryViewEffectiveResponse")]
struct TrainingDeliveryViewEffectiveResponse {
    mode: String,
    venue: Value,
    meeting_platform: Option<Value>,
    meeting_url: Option<Value>,
    meeting_id: Option<Value>,
    meeting_access: Option<Value>,
    teaching_instructions: Option<Value>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingDeliveryViewSessionResponse")]
struct TrainingDeliveryViewSessionResponse {
    id: String,
    starts_at: String,
    ends_at: String,
    effective: Option<TrainingDeliveryViewEffectiveResponse>,
    #[serde(rename = "override")]
    override_config: Option<Value>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingDeliveryViewResponse")]
struct TrainingDeliveryViewResponse {
    organisation_id: Option<String>,
    revision: i32,
    mode: String,
    can_edit: bool,
    can_admin_override: bool,
    overrides_enabled: bool,
    defaults: Option<Value>,
    sessions: Vec<TrainingDeliveryViewSessionResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferCompensationAcceptedResponse")]
struct TrainingOfferCompensationAcceptedResponse {
    claim_id: String,
    snapshot: Value,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferCompensationSessionResponse")]
struct TrainingOfferCompensationSessionResponse {
    id: String,
    starts_at: String,
    ends_at: String,
    physical: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferCompensationResponse")]
struct TrainingOfferCompensationResponse {
    job_id: String,
    organisation_id: String,
    currency: String,
    terms_version: i32,
    editable: bool,
    base_rate: String,
    rate_unit: String,
    plan: Value,
    preview: Option<Value>,
    accepted: Vec<TrainingOfferCompensationAcceptedResponse>,
    sessions: Vec<TrainingOfferCompensationSessionResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferCreatorDraftActionResponse")]
struct TrainingOfferCreatorDraftActionResponse {
    id: String,
    revision: i32,
    updated_at: String,
    state: String,
    job_id: Option<String>,
    title: String,
    payload: Option<Value>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferDeliveryLocationResponse")]
struct TrainingOfferDeliveryLocationResponse {
    city: Option<String>,
    country: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingOfferDeliveryResponse")]
struct TrainingOfferDeliveryResponse {
    mode: Option<String>,
    locations: Vec<TrainingOfferDeliveryLocationResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "TrainingVenueDirectoryItemResponse")]
struct TrainingVenueDirectoryItemResponse {
    id: String,
    details: Value,
    revision: i32,
    is_default: bool,
    archived_at: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "UnifiedSearchItemResponse")]
struct UnifiedSearchItemResponse {
    id: String,
    kind: String,
    title: String,
    detail: String,
    url: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "UnifiedSearchCursorResponse")]
struct UnifiedSearchCursorResponse {
    kind: String,
    title: String,
    id: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "UnifiedSearchResponse")]
struct UnifiedSearchResponse {
    items: Vec<UnifiedSearchItemResponse>,
    has_more: bool,
    next_cursor: Option<UnifiedSearchCursorResponse>,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiAttachmentsItemResponse")]
struct WikiAttachmentsItemResponse {
    id: String,
    version_id: String,
    name: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiCourseTemplateChoicesItemResponse")]
struct WikiCourseTemplateChoicesItemResponse {
    id: String,
    title: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiCourseTemplatesItemResponse")]
struct WikiCourseTemplatesItemResponse {
    template_id: String,
    title: String,
    archived: bool,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiPageResponse")]
struct WikiPageResponse {
    status: String,
    version: i32,
    published_version: Option<i32>,
    has_draft: bool,
    updated_at: String,
    id: Option<String>,
    title: Option<String>,
    locale: Option<String>,
    category_id: Option<String>,
    category_label_de: Option<String>,
    category_label_en: Option<String>,
    owner_id: Option<String>,
    owner_name: Option<String>,
    content: Value,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiPageHistoryItemResponse")]
struct WikiPageHistoryItemResponse {
    version: i32,
    title: String,
    locale: String,
    editor_name: Option<String>,
    created_at: String,
    published: bool,
    content: Value,
}

#[derive(Serialize, TS)]
#[ts(rename = "WikiPagesListItemResponse")]
struct WikiPagesListItemResponse {
    status: String,
    version: i32,
    published_version: Option<i32>,
    has_draft: bool,
    updated_at: String,
    id: Option<String>,
    title: Option<String>,
    locale: Option<String>,
    category_id: Option<String>,
    category_label_de: Option<String>,
    category_label_en: Option<String>,
    owner_id: Option<String>,
    owner_name: Option<String>,
}

#[derive(Serialize, TS)]
#[ts(rename = "WorkTaskHistoryItemResponse")]
struct WorkTaskHistoryItemResponse {
    id: String,
    at: String,
    before: Value,
    after: Value,
}

pub(super) fn entries(cfg: &Config) -> Result<Vec<DeclEntry>, String> {
    Ok(vec![
        DeclEntry::of::<ReviewAssignmentWithdrawalResponse>(cfg)?,
        DeclEntry::of::<ReviewCompanyInvoiceIntakeAgreementResponse>(cfg)?,
        DeclEntry::of::<ReviewCompanyInvoiceIntakeResponse>(cfg)?,
        DeclEntry::of::<ReviewDeliveryDraftResponse>(cfg)?,
        DeclEntry::of::<ReviewDeliverySubmissionResponse>(cfg)?,
        DeclEntry::of::<ReviewDeliveryResponse>(cfg)?,
        DeclEntry::of::<ReviewableCoursesReviewResponse>(cfg)?,
        DeclEntry::of::<ReviewableCoursesItemResponse>(cfg)?,
        DeclEntry::of::<ReviseCourseSeriesConflictResponse>(cfg)?,
        DeclEntry::of::<ReviseCourseSeriesResponse>(cfg)?,
        DeclEntry::of::<RevokeAccountApiTokenResponse>(cfg)?,
        DeclEntry::of::<SaveAcademyPublicBrandingResponse>(cfg)?,
        DeclEntry::of::<SaveAcademyWhiteLabelLinksResponse>(cfg)?,
        DeclEntry::of::<SaveAcademyWhiteLabelResponse>(cfg)?,
        DeclEntry::of::<SaveAccountProfileResponse>(cfg)?,
        DeclEntry::of::<SaveAttentionPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveCalendarSubscriptionResponse>(cfg)?,
        DeclEntry::of::<SaveCompanyDispatchClassItemResponse>(cfg)?,
        DeclEntry::of::<SaveCompanyDispatchClassContactResponse>(cfg)?,
        DeclEntry::of::<SaveCompanyDispatchClassResponse>(cfg)?,
        DeclEntry::of::<SaveContactVisibilityPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveCourseEvaluationResponse>(cfg)?,
        DeclEntry::of::<SaveCourseSessionAttendanceResponse>(cfg)?,
        DeclEntry::of::<SaveDashboardPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveDeliveryPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveDocumentOrganisationResponse>(cfg)?,
        DeclEntry::of::<SaveJobBriefingFallbackContactResponse>(cfg)?,
        DeclEntry::of::<SaveJobBriefingResponse>(cfg)?,
        DeclEntry::of::<SaveJobMatchingRequirementsResponse>(cfg)?,
        DeclEntry::of::<SaveJobViewResponse>(cfg)?,
        DeclEntry::of::<SaveLecturerCompensationResponse>(cfg)?,
        DeclEntry::of::<SaveLecturerMatchingPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveMailConfigurationTestResponse>(cfg)?,
        DeclEntry::of::<SaveMailConfigurationSmtpResponse>(cfg)?,
        DeclEntry::of::<SaveMailConfigurationImapResponse>(cfg)?,
        DeclEntry::of::<SaveMailConfigurationResponse>(cfg)?,
        DeclEntry::of::<SaveManagedProfileResponse>(cfg)?,
        DeclEntry::of::<SaveManagedProfileDetailsResponse>(cfg)?,
        DeclEntry::of::<SaveMyCalendarColorPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveNotificationChannelPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveNotificationPreferencesResponse>(cfg)?,
        DeclEntry::of::<SavePersonRatingResponse>(cfg)?,
        DeclEntry::of::<SaveProfileTopicPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveQualificationEvidenceItemResponse>(cfg)?,
        DeclEntry::of::<SaveQualificationEvidenceResponse>(cfg)?,
        DeclEntry::of::<SaveTeachingPreparationResponse>(cfg)?,
        DeclEntry::of::<SaveTimesheetResponse>(cfg)?,
        DeclEntry::of::<SaveTrainingOperationalPresetResponse>(cfg)?,
        DeclEntry::of::<SaveUiPreferencesResponse>(cfg)?,
        DeclEntry::of::<SaveWelcomeProgressResponse>(cfg)?,
        DeclEntry::of::<SaveWikiPageResponse>(cfg)?,
        DeclEntry::of::<SessionDirectoryProfileResponse>(cfg)?,
        DeclEntry::of::<SessionDirectoryExpertiseResponse>(cfg)?,
        DeclEntry::of::<SessionDirectoryTopicResponse>(cfg)?,
        DeclEntry::of::<SetAccountApiAccessResponse>(cfg)?,
        DeclEntry::of::<SetAccountRolesResponse>(cfg)?,
        DeclEntry::of::<SetChatRetentionPolicyResponse>(cfg)?,
        DeclEntry::of::<SetCompanyLecturerBlockResponse>(cfg)?,
        DeclEntry::of::<SetCompanyLmsActivationResponse>(cfg)?,
        DeclEntry::of::<SetCompanyParticipantReferenceResponse>(cfg)?,
        DeclEntry::of::<SetCompanyPremiumResponse>(cfg)?,
        DeclEntry::of::<SetCourseChatProtectionScopeResponse>(cfg)?,
        DeclEntry::of::<SetCourseChatProtectionResponse>(cfg)?,
        DeclEntry::of::<SetCourseCompanyPlatformResponse>(cfg)?,
        DeclEntry::of::<SetCourseExamRequiredResponse>(cfg)?,
        DeclEntry::of::<SetJobWaitlistResponse>(cfg)?,
        DeclEntry::of::<SetPlatformLmsEnabledResponse>(cfg)?,
        DeclEntry::of::<SetProfileAvatarResponse>(cfg)?,
        DeclEntry::of::<SharedAvailabilityItemResponse>(cfg)?,
        DeclEntry::of::<SignCourseLessonLogResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceAccountsItemResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceCurrencyResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceAssignmentsItemResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceAssignmentsSummaryResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceAssignmentsCursorResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceAssignmentsResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceReportMonthResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceReportTotalsResponse>(cfg)?,
        DeclEntry::of::<StaffLecturerFinanceReportResponse>(cfg)?,
        DeclEntry::of::<StartCourseQuizPoolResponse>(cfg)?,
        DeclEntry::of::<SubstitutionCandidatesItemResponse>(cfg)?,
        DeclEntry::of::<SupportContextStaffResponse>(cfg)?,
        DeclEntry::of::<SupportContextChoiceResponse>(cfg)?,
        DeclEntry::of::<SupportContextReportItemResponse>(cfg)?,
        DeclEntry::of::<SupportContextResponse>(cfg)?,
        DeclEntry::of::<SupportInboxItemResponse>(cfg)?,
        DeclEntry::of::<SupportInboxCursorResponse>(cfg)?,
        DeclEntry::of::<SupportInboxResponse>(cfg)?,
        DeclEntry::of::<SupportTicketMessageResponse>(cfg)?,
        DeclEntry::of::<SupportTicketEventResponse>(cfg)?,
        DeclEntry::of::<SupportTicketAttachmentResponse>(cfg)?,
        DeclEntry::of::<SupportTicketResponse>(cfg)?,
        DeclEntry::of::<TaxonomyCatalogueCourseResponse>(cfg)?,
        DeclEntry::of::<TaxonomyCatalogueItemResponse>(cfg)?,
        DeclEntry::of::<TeachingDayContactResponse>(cfg)?,
        DeclEntry::of::<TeachingDaySharedPrepResponse>(cfg)?,
        DeclEntry::of::<TeachingDayResourceResponse>(cfg)?,
        DeclEntry::of::<TeachingDayDocumentResponse>(cfg)?,
        DeclEntry::of::<TeachingDaySessionResponse>(cfg)?,
        DeclEntry::of::<TeachingDayResponse>(cfg)?,
        DeclEntry::of::<TimesheetHistoryStateResponse>(cfg)?,
        DeclEntry::of::<TimesheetHistoryItemResponse>(cfg)?,
        DeclEntry::of::<TimesheetsSessionResponse>(cfg)?,
        DeclEntry::of::<TimesheetsResponse>(cfg)?,
        DeclEntry::of::<TopicInvitationInboxItemResponse>(cfg)?,
        DeclEntry::of::<TopicInvitationSentItemResponse>(cfg)?,
        DeclEntry::of::<TrainingAssignmentCompensationLineResponse>(cfg)?,
        DeclEntry::of::<TrainingAssignmentCompensationResponse>(cfg)?,
        DeclEntry::of::<TrainingBlockReviewSessionResponse>(cfg)?,
        DeclEntry::of::<TrainingBlockReviewParticipantResponse>(cfg)?,
        DeclEntry::of::<TrainingBlockReviewResponse>(cfg)?,
        DeclEntry::of::<TrainingCommercialPresetsItemResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterEscalationResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterIssueResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterOperationsResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterWeekResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterAbsenceResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterCapacityResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterCurrencyResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterOverdueResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterReceivablesResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterOrganisationResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterTopicResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterFiltersResponse>(cfg)?,
        DeclEntry::of::<TrainingControlCenterResponse>(cfg)?,
        DeclEntry::of::<TrainingDeliveryViewEffectiveResponse>(cfg)?,
        DeclEntry::of::<TrainingDeliveryViewSessionResponse>(cfg)?,
        DeclEntry::of::<TrainingDeliveryViewResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferCompensationAcceptedResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferCompensationSessionResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferCompensationResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferCreatorDraftActionResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferDeliveryLocationResponse>(cfg)?,
        DeclEntry::of::<TrainingOfferDeliveryResponse>(cfg)?,
        DeclEntry::of::<TrainingVenueDirectoryItemResponse>(cfg)?,
        DeclEntry::of::<UnifiedSearchItemResponse>(cfg)?,
        DeclEntry::of::<UnifiedSearchCursorResponse>(cfg)?,
        DeclEntry::of::<UnifiedSearchResponse>(cfg)?,
        DeclEntry::of::<WikiAttachmentsItemResponse>(cfg)?,
        DeclEntry::of::<WikiCourseTemplateChoicesItemResponse>(cfg)?,
        DeclEntry::of::<WikiCourseTemplatesItemResponse>(cfg)?,
        DeclEntry::of::<WikiPageResponse>(cfg)?,
        DeclEntry::of::<WikiPageHistoryItemResponse>(cfg)?,
        DeclEntry::of::<WikiPagesListItemResponse>(cfg)?,
        DeclEntry::of::<WorkTaskHistoryItemResponse>(cfg)?,
    ])
}
