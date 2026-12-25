use super::DeclEntry;
use ts_rs::Config;

// Unit structs with explicit `#[ts(type = ...)]` keep the workspace-wide
// `dead_code = "deny"` lint clean without lint suppressions while
// emitting exact TypeScript wire contracts via `ts_rs::TS`.

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyOrganisationRecord",
    type = "{ id: string; name: string; time_zone: string }"
)]
struct AcademyOrganisationRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyMemberRecord",
    type = "{ id: string; display_name: string; active: boolean; role: 'management' | 'client' | 'lecturer' | 'participant'; confirmed: boolean; management_delegated: boolean; management_version: number; can_set_active: boolean; can_set_management: boolean }"
)]
struct AcademyMemberRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyAdministrationResponse",
    type = "{ can_write: boolean; can_create_management: boolean; organisations: Array<AcademyOrganisationRecord>; accounts: Array<AcademyMemberRecord> }"
)]
struct AcademyAdministrationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyAssignCourseInstructorResponse",
    type = "{ status: 'not_eligible' | 'idempotency_conflict' | 'already_assigned' | 'schedule_required' | 'conflict' | 'confirmed' | 'cancelled'; claim_id?: string }"
)]
struct AcademyAssignCourseInstructorResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseArchiveRunsResponse",
    type = "{ items: Array<{ id: string; published: boolean; archived_at: string | null; organisation_id: string; title: string; organisation_name: string; time_zone: string; starts_at: string | null }>; has_more: boolean }"
)]
struct AcademyCourseArchiveRunsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseDraftOptionsResponse",
    type = "{ organisations: Array<{ id: string; name: string }>; templates: Array<{ id: string; title: string; owner_organisation_id?: string }> }"
)]
struct AcademyCourseDraftOptionsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseInstructorCandidateRecord",
    type = "{ id: string; name: string; assignment_id: string | null }"
)]
struct AcademyCourseInstructorCandidateRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseMaterialActionResponse",
    type = "{ id: string }"
)]
struct AcademyCourseMaterialActionResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseParticipationReportResponse",
    type = "{ course_id: string; session_count: number; rows: Array<{ user_id: string; participant_id: string | null; name: string; enrolment: string; present: number; absent: number; excused: number; completion: 'issued' | 'revoked' | 'not_issued' }>; next_after: string | null }"
)]
struct AcademyCourseParticipationReportResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCoursePublicationResponse",
    type = "{ published: boolean; capacity: number | null }"
)]
struct AcademyCoursePublicationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCustomerSetupSettings",
    type = "{ version: 1; request_id: string; purpose: 'customer'; legal_customer_name: string; branding: { name: string; short_name: string; theme: 'light' | 'dark' | 'system'; theme_color: string; approved_assets_reference: string }; initial_administrator: { email: string; username: string | null }; target: { edition: 'customer-managed' | 'customer-self-hosted'; portal_origin: string; domain_status: 'verified-by-operator' | 'temporary-pending'; runtime_directory: string; host_reference: string; data_region: string; tls: 'acme' | 'operator-terminated' }; preferences: { locale: 'de' | 'en'; time_zone: string }; smtp_mode: 'capture' | 'provider'; backup_retention_days: number; support: { agreement_reference: string; contact_email: string }; licence: { release_commit: string; lms_package?: 'standard' | 'premium'; limits: { seat_count: number; storage_bytes: number; api_requests_per_minute: number } } }"
)]
struct AcademyCustomerSetupSettings;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCustomerSetupResponse",
    type = "{ revision: number; settings: AcademyCustomerSetupSettings | null }"
)]
struct AcademyCustomerSetupResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyDraftScheduleResponse",
    type = "{ revision: number; time_zone: string; delivery_type: string; venue: string | null; sessions: Array<{ id: string; starts_at: string; ends_at: string }> | null }"
)]
struct AcademyDraftScheduleResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyLearningActionResponse",
    type = "{ id: string | null; saved: boolean } | { id: string } | { id: string; score: number; passed: boolean } | { version: number } | { revision: number }"
)]
struct AcademyLearningActionResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyLicenceReceiptResponse",
    type = "{ state: 'active' | 'grace'; issued_at: string; starts_at: string; expires_at: string; grace_until: string; seats: { limit: number; occupied: number; available: number }; storage: { limit_bytes: number; used_bytes: number; available_bytes: number }; api_requests_per_minute: number }"
)]
struct AcademyLicenceReceiptResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyMemberRolesResponse",
    type = "{ roles: Array<{ role: string; organisation_id: string | null; organisation_name: string | null }>; revision: string; can_write: boolean; can_grant: boolean }"
)]
struct AcademyMemberRolesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyAppearanceResponse",
    type = "{ language: string; theme: string; version: number }"
)]
struct AcademyAppearanceResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyPersonalSettingsResponse",
    type = "{ display_name: string; appearance: AcademyAppearanceResponse }"
)]
struct AcademyPersonalSettingsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyPublicBrandLinksResponse",
    type = "{ installation_id: string; version: number; support_url: string | null; privacy_url: string | null; legal_url: string | null; terms_url: string | null }"
)]
struct AcademyPublicBrandLinksResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyPublicBrandingResponse",
    type = "{ installation_id: string; version: number; name: string | null; short_name: string | null; theme_color: string | null }"
)]
struct AcademyPublicBrandingResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyPublicLogoResponse",
    type = "{ installation_id: string; version: number; png_base64: string | null }"
)]
struct AcademyPublicLogoResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyCourseCapacityResultResponse",
    type = "{ published: true; capacity: number }"
)]
struct AcademyCourseCapacityResultResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyPwaIconResponse",
    type = "{ installation_id: string; version: number; custom: boolean }"
)]
struct AcademyPwaIconResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyReleaseCourseInstructorResponse",
    type = "{ status: 'cancelled'; claim_id: string }"
)]
struct AcademyReleaseCourseInstructorResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyStudentExamPdfOptionRecord",
    type = "{ id: string; name: string; version: number; created_at: string }"
)]
struct AcademyStudentExamPdfOptionRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademySupportGrantSummary",
    type = "{ id: string; grantee_id: string; grantee_email: string; granted_by: string; scope: 'installation' | 'course'; course_id: string | null; purpose: string; granted_at: string; expires_at: string; revoked_by: string | null; revoked_at: string | null; status: 'revoked' | 'expired' | 'active' }"
)]
struct AcademySupportGrantSummary;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademySupportDiagnostic",
    type = "{ scope: 'installation'; edition: string; release: string; licence: 'active' } | { scope: 'course'; course_id: string; published: boolean; session_count: number }"
)]
struct AcademySupportDiagnostic;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademySupportAccessResponse",
    type = "{ action: 'list'; installation_id: string; can_manage: boolean; can_issue: boolean; can_read: boolean; grants: Array<AcademySupportGrantSummary> } | { action: 'grant' | 'revoke'; installation_id: string; id: string } | { action: 'audit'; installation_id: string; id: string; events: Array<{ kind: 'granted' | 'revoked' | 'expired' | 'read'; actor_id: string | null; at: string }> } | { action: 'read'; installation_id: string; id: string; expires_at: string; diagnostic: AcademySupportDiagnostic }"
)]
struct AcademySupportAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcademyTimetableResponse",
    type = "{ rows: Array<{ session_id: string; course_run_id: string; course_title: string; starts_at: string; ends_at: string; time_zone: string; venue: string | null; delivery_type: string; local_day: string }>; next: { start: string; id: string } | null }"
)]
struct AcademyTimetableResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AcceptCompanyParticipantInvitationResponse",
    type = "{ status: 'accepted'; organisation_id: string; version: number }"
)]
struct AcceptCompanyParticipantInvitationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountApiTokenRecord",
    type = "{ id: string; label: string; scopes: Array<string>; created_at: string; expires_at: string; last_used_at: string | null; revoked_at: string | null }"
)]
struct AccountApiTokenRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountApiAccessResponse",
    type = "{ eligible: boolean; scopes: Array<string>; tokens: Array<AccountApiTokenRecord> }"
)]
struct AccountApiAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingAccessResponse",
    type = "{ can_export_all_lecturers: boolean; can_manage_customer_invoices: boolean; can_export_customer: boolean; can_review_company_invoice_intakes: boolean }"
)]
struct AccountingAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingSettlementCreditApplication",
    type = "{ id: string; amount: string; reverses_id: string | null; reference: string | null; created_at: string; credit_note_id: string | null; reason: string | null }"
)]
struct AccountingSettlementCreditApplication;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingSettlementPayment",
    type = "{ id: string; amount: string; reverses_id: string | null; reference: string | null; paid_at: string; currency: string; voided_at: null; void_reason: null }"
)]
struct AccountingSettlementPayment;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingSettlementRefund",
    type = "{ id: string; amount: string; reverses_id: string | null; reference: string | null; created_at: string; refunded_at: string | null }"
)]
struct AccountingSettlementRefund;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingSettlementResponse",
    type = "{ invoice_id: string; currency: string; can_manage: boolean; invoice_number?: string; invoice_pdf?: { document_id: string | null; document_version_id: string | null }; credit_applications: Array<AccountingSettlementCreditApplication> | null; payments?: Array<AccountingSettlementPayment>; refunds: Array<AccountingSettlementRefund> | null; original_total: string; credit_total: string; net_total: string; received_total: string; refunded_total: string; retained_total: string; outstanding_total: string; refund_due_total: string; status: 'refund_due' | 'refunded' | 'fully_credited' | 'settled' | 'partially_paid' | 'open' }"
)]
struct AccountingSettlementResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingCustomerClaimRecord",
    type = "{ claim_id: string; job_id: string; title: string; currency: string; accepted_charge: string; organisation_id: string; organisation_name: string }"
)]
struct AccountingCustomerClaimRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingCustomerClaimsPageResponse",
    type = "{ items: Array<{ claim_id: string; job_id: string; title: string; organisation_id: string; organisation_name: string; currency: string; accepted_charge: string; accepted_at: string }>; has_more: boolean }"
)]
struct AccountingCustomerClaimsPageResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingCustomerCreditNotesResponse",
    type = "{ has_more: boolean; items: Array<{ id: string; invoice_id: string; reference: string; issued_on: string; currency: string; amount: string; reason: string; document_id: string; document_version_id: string; document_sha256: string; created_at: string }> }"
)]
struct AccountingCustomerCreditNotesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingInvoiceRecord",
    type = "{ id: string; kind: 'customer_invoice' | 'lecturer_invoice'; number: string; issued_on: string; due_on: string; currency: string; recorded_total: string; paid_total: string; outstanding_total: string; status: string; document_id: string; document_version_id: string; document_sha256: string; organisation_id: string | null; organisation_name: string | null; accepted_charge_total: string | null; difference_reason: string | null; assignments: Array<{ claim_id: string | null; job_id: string; title: string; customer_name: string; active_invoice_item: boolean }>; payments: Array<{ id: string; amount: string; currency: string; paid_at: string; reference: string; voided_at: string | null; void_reason: string | null; reverses_id: string | null }>; credit_note_reference: null; tax: { status: 'not_recorded'; net: null; gross: null; vat_amount: null; vat_rate: null }; created_at?: string }"
)]
struct AccountingInvoiceRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingExportResponse",
    type = "{ schema_version: 'luminovia.accounting/1'; id: string; source: string; created_at: string; sha256: string; invoices: Array<AccountingInvoiceRecord> }"
)]
struct AccountingExportResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingInvoicesPageResponse",
    type = "{ items: Array<AccountingInvoiceRecord>; has_more: boolean }"
)]
struct AccountingInvoicesPageResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AccountingSettlementJournalResponse",
    type = "{ schema_version: 'luminovia.settlement-journal/1'; from: string; to: string; generated_at: string; scopes: Array<'customer' | 'lecturer'>; items: Array<{ kind: string; id: string; reverses_id: string | null; subject_id: string; effective_on: string; recorded_at: string; currency: string; amount: string; reference: string }>; totals: Array<{ kind: string; currency: string; recorded: string; reversed: string; net: string }> }"
)]
struct AccountingSettlementJournalResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AdminAnnouncementRevision",
    type = "{ id: string; announcement_id: string; revision: number; title_de: string; title_en: string; body_de: string; body_en: string; important: boolean; starts_at: string; ends_at: string; time_zone: string; audience_roles: Array<string>; created_by: string; created_at: string; published_at?: string }"
)]
struct AdminAnnouncementRevision;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AdminAnnouncementResponse",
    type = "{ id: string; version: number; archived_at: string | null; updated_at: string; draft: AdminAnnouncementRevision | null; published: AdminAnnouncementRevision | null }"
)]
struct AdminAnnouncementResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AdminAnnouncementsResponse",
    type = "{ items: Array<{ id: string; version: number; archived_at: string | null; updated_at: string; draft_revision_id: string; published_revision_id: string | null; title_de: string; title_en: string; has_draft: boolean; state: 'archived' | 'draft' | 'published' }>; has_more: boolean; next_cursor: { at: string; id: string } | null }"
)]
struct AdminAnnouncementsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AdminAuditEventsResponse",
    type = "{ items: Array<{ id: string; actor_name: string; action: string; resource_id: string | null; created_at: string; resource_kind?: string; changed_fields?: Array<string | null>; payment?: { amount: string; currency: string } }>; has_more: boolean; next_cursor: { at: string; id: string } | null; from: string; to: string; actions: Array<string>; can_clear: boolean }"
)]
struct AdminAuditEventsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AnalyticsAccessResponse",
    type = "{ personal: boolean; staff: boolean; time_zone: string | null; organisations: Array<{ id: string; name: string; time_zone: string; company: boolean }> }"
)]
struct AnalyticsAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AnalyticsCurrencyBalance",
    type = "{ past_net: number | null; future_net: number | null; past_gross: number | null; future_gross: number | null; missing_gross: number | null; known_platform_margin: number | null; lecturer_cash: number | null; customer_cash: number | null }"
)]
struct AnalyticsCurrencyBalance;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AnalyticsReportResponse",
    type = "{ time_zone: string; can_model_pipeline: boolean; months: Array<{ month: string; history: boolean; forecast: boolean; past_assignments: number; future_assignments: number; past_minutes: number; future_minutes: number; open_positions: number | null; currencies: Record<string, AnalyticsCurrencyBalance> }> }"
)]
struct AnalyticsReportResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AnnouncementResponse",
    type = "{ id: string; announcement_id: string; revision: number; title_de: string; title_en: string; body_de: string; body_en: string; important: boolean; starts_at: string; ends_at: string; time_zone: string; published_at: string; acknowledged_at: string | null }"
)]
struct AnnouncementResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AnnouncementsResponse",
    type = "{ items: Array<AnnouncementResponse>; has_more: boolean; next_cursor: { at: string; id: string } | null; as_of: string }"
)]
struct AnnouncementsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ApplyCustomerInvoiceCreditNoteResponse",
    type = "{ id: string }"
)]
struct ApplyCustomerInvoiceCreditNoteResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ApplyJobDirectEditResponse",
    type = "{ job_id: string; version: number; assignment_id: string | null; amendment_id: string | null }"
)]
struct ApplyJobDirectEditResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ApplyJsonCalendarCommandsResponse",
    type = "{ scope: 'personal' | 'availability' | 'global'; results: Array<{ action: string; id: string; version: number | null }> }"
)]
struct ApplyJsonCalendarCommandsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ArchivedPersonalMaterialRecord",
    type = "{ id: string; original_name: string; archived_at: string }"
)]
struct ArchivedPersonalMaterialRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignCompanyParticipantCoursesResponse",
    type = "{ enrolled: Array<string>; unchanged: Array<string> }"
)]
struct AssignCompanyParticipantCoursesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentCalendarMetadataRecord",
    type = "{ id: string; title: string; course_run_id: string | null; organisation_id: string | null; organisation_name: string; topics: Array<{ id: string; label_de: string; label_en: string }> }"
)]
struct AssignmentCalendarMetadataRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentCaseRowRecord",
    type = "{ id: string; claim_id: string; event_type: string; created_at: string; job_claims: { job_id: string; jobs: { title: string; time_zone: string } } } | { job_id: string; jobs: { title: string; time_zone: string } }"
)]
struct AssignmentCaseRowRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentChangeSharedSchedule",
    type = "{ state: 'applied' | 'blocked' | 'ready' | 'awaiting_consent'; required: number; accepted: number }"
)]
struct AssignmentChangeSharedSchedule;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentChangeCasesPageResponse",
    type = "{ items: Array<{ id: string; claim_id: string; status: string; created_at: string; reason: string; original: { job_id: string | null; title: string | null; time_zone: string | null }; proposed: { cancel: boolean | null }; awaiting_coordination: boolean; shared_schedule_only: boolean; shared_schedule: AssignmentChangeSharedSchedule | null; lecturer_name: string | null; review_mode?: 'management' }>; next_cursor: { at: string; id: string } | null }"
)]
struct AssignmentChangeCasesPageResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentChangeRetirementCandidate",
    type = "{ session_id: string; starts_at: string; ends_at: string; proposed_total_amount: number }"
)]
struct AssignmentChangeRetirementCandidate;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentChangeSnapshotView",
    type = "{ claim_id: string; job_id: string; course_run_id: string | null; lecturer_id: string; title: string; time_zone: string; delivery_type: string; location: string; scope: string; sessions: Array<{ starts_at: string; ends_at: string }>; cancel: boolean; amount: number | null; total_amount: number | null; currency: string | null; rate_unit: string | null; terms: string | null; job_version?: number; amendment_version?: number; claim_status?: string; readiness?: { version: number; meeting_url: string } | null; location_hidden?: boolean; retire_session_id?: string | null; direct_fee_correction?: boolean; direct_schedule_correction?: boolean }"
)]
struct AssignmentChangeSnapshotView;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentChangeDetailRecord",
    type = "{ id: string; claim_id: string; requester_id: string; lecturer_id: string; status: string; version: number; reason: string; schedule_editable: boolean; shared_schedule_only: boolean; shared_schedule: AssignmentChangeSharedSchedule | null; customer_view: boolean; requested_by_customer: boolean; commissioned: boolean; awaits_location_disclosure: boolean; original: AssignmentChangeSnapshotView; proposed: AssignmentChangeSnapshotView; can_price: boolean; awaiting_coordination: boolean; can_coordinate: boolean; shared_commercial_editable: boolean; can_edit: boolean; can_submit: boolean; can_respond: boolean; can_apply: boolean; can_withdraw: boolean; can_apply_direct_correction: boolean; can_direct_fee_correct: boolean; can_direct_schedule_correct: boolean; direct_fee_correction: boolean; direct_schedule_correction: boolean; manager_approved: boolean; lecturer_approved: boolean; applied_as_correction: boolean; retire_session_id: string | null; retired_session: { session_id: string; starts_at: string; ends_at: string } | null; events: Array<{ action: string; actor_name: string; note: string; created_at: string }>; created_at: string | null; updated_at: string | null; applied_at: string | null; review_mode?: 'management'; can_review?: boolean; can_approve?: boolean; customer_price?: JsonValue | null; retirement_candidates?: Array<AssignmentChangeRetirementCandidate>; lecturer_name?: string | null }"
)]
struct AssignmentChangeDetailRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentConfirmationResponse",
    type = "{ hash: string; data: { type: 'assignment_confirmation'; claim_id: string; status: string; accepted_at: string; confirmed_at: string; assignment_version: number; lecturer_name: string; title: string; customer_name: string; time_zone: string; delivery_type: string; physical_location: string | null; instructions: string | null; contract_version: number | null; terms_version: number; planned_minutes: number; sessions: Array<{ starts_at: string; ends_at: string; released_at: string | null }>; amount: number | null; total_amount: number | null; currency: string | null; rate_unit: string | null; terms: string | null; paid_teaching_minutes: number | null; teaching_unit_minutes: number | null; additional_compensation: Array<{ label: string; kind: string; amount: string }> | null }; render_lines?: Array<string> }"
)]
struct AssignmentConfirmationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentCustomerSettingsResponse",
    type = "{ mode: 'scheduled' | 'on_confirmation' | 'management_only'; lead_hours: number; revision: number }"
)]
struct AssignmentCustomerSettingsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentFinanceReconciliationResponse",
    type = "{ claim_id: string; currency: string; claim_status: string; agreed_lecturer: string; adjustment_lecturer: string; agreed_customer: string | null; contract_margin: string | null; cancellation_compensation: string | null; customer_invoice_id: string | null; customer_invoice_number: string | null; customer_invoice_grouped: boolean | null; customer_invoiced: string | null; customer_net_invoiced: string | null; customer_received: string | null; customer_retained: string | null; customer_outstanding: string | null; recorded_teaching_minutes: number | null; approved_timesheet_minutes: number | null; delivered_minutes: number | null; expenses: Array<{ currency: string; approved: string; paid: string; outstanding: string }>; lecturer_invoices: Array<{ id: string; number: string; state: string; amount: string }>; lecturer_invoiced: string | null; lecturer_paid: string | null; lecturer_outstanding: string | null }"
)]
struct AssignmentFinanceReconciliationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentFinanceExportResponse",
    type = "{ schema_version: 1; from: string; through: string; time_zone: string; generated_at: string; assignments: Array<{ claim_id: string; job_id: string; title: string; customer_name: string; lecturer_name: string; finance: AssignmentFinanceReconciliationResponse }> }"
)]
struct AssignmentFinanceExportResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentJobTitleRecord",
    type = "{ id: string; title: string }"
)]
struct AssignmentJobTitleRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentRemovalAppealRecord",
    type = "{ claim_id: string; job_id: string; title: string; display_name: string; removal_reason: string | null; reason: string; created_at: string; decision: boolean | null; decision_reason: string | null }"
)]
struct AssignmentRemovalAppealRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentWithdrawalCasesResponse",
    type = "{ items: Array<{ id: string; claim_id: string; job_id: string; job_title: string; lecturer_name: string; status: string; created_at: string; resolved_at: string | null; can_review: boolean }>; next_cursor: { at: string; id: string } | null }"
)]
struct AssignmentWithdrawalCasesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AssignmentWithdrawalsResponse",
    type = "{ items: Array<{ id: string; claim_id: string; job_id: string; job_title: string; lecturer_id: string; lecturer_name: string; status: string; reason: string; review_reason: string | null; created_at: string; resolved_at: string | null; can_review: boolean }>; claims: Array<{ claim_id: string; starts_at: string; can_withdraw: boolean; requires_approval: boolean }>; can_review: boolean }"
)]
struct AssignmentWithdrawalsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AttachCourseSessionEvidenceResponse",
    type = "{ id: string; resource_id: string | null; version_id: string }"
)]
struct AttachCourseSessionEvidenceResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AttentionPreferencesResponse",
    type = "{ enabled: boolean; start_time: string; end_time: string; time_zone: string; version: number }"
)]
struct AttentionPreferencesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "AttestQualificationResponse",
    type = "{ user_id: string; topic_id: string; verified: boolean; valid_until: string | null; version: number; evidence: { id: string; version_id: string; document_id: string; name: string; sha256: string; created_at: string } | null }"
)]
struct AttestQualificationResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CalendarCourseRunEventPage",
    type = "{ items: Array<{ id: string; title: string; description: string; link_url: string; time_zone: string; starts_at: string | null; ends_at: string | null; version: number; published: boolean; archived_at: string | null; updated_at: string | null }>; has_more: boolean; next_cursor: { at: string; id: string } | null }"
)]
struct CalendarCourseRunEventPage;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CalendarCourseRunsResponse",
    type = "{ items: Array<{ id: string; template_id: string; organisation_id: string | null; time_zone: string; course_sessions: Array<{ id: string; starts_at: string; ends_at: string }>; course_templates: { title: string; course_template_topics: Array<{ topics: { id: string; label_de: string; label_en: string } | null }> } | null; organisations: { name: string } | null; lecturers: Array<{ id: string; display_name: string }> }>; next_after: string | null; events?: CalendarCourseRunEventPage }"
)]
struct CalendarCourseRunsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CalendarInvitationRecipientRecord",
    type = "{ user_code: string; name: string; revision: number }"
)]
struct CalendarInvitationRecipientRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CalendarInvitationsResponse",
    type = "Array<{ user_code: string; name: string; revision: number; response: string; withdrawn: boolean }> | { items: Array<{ event_id: string; event_version: number; title: string; starts_at: string; ends_at: string; time_zone: string; revision: number; response: string }>; next_cursor: { at: string; id: string } | null }"
)]
struct CalendarInvitationsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChangeableAssignmentRecord",
    type = "{ claim_id: string; title: string; time_zone: string; lecturer_name: string; customer_view: boolean; commissioned: boolean; company_change_editable: boolean; can_price: boolean; company_source_version: number | null; customer_price: { amount: number; total_amount: number; currency: string; rate_unit: string } | null; current: AssignmentChangeSnapshotView; schedule_editable: boolean; shared_schedule_only: boolean; shared_commercial_editable: boolean; can_direct_fee_correct: boolean; can_direct_schedule_correct: boolean; retirement_candidates?: Array<AssignmentChangeRetirementCandidate> }"
)]
struct ChangeableAssignmentRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatContactRecord",
    type = "{ id: string; display_name: string; roles: Array<string> }"
)]
struct ChatContactRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatDirectoryFilterRecord",
    type = "{ room_id: string; category: 'course' | 'company' | 'lecturer' | 'staff'; facet_key: string; label: string | null }"
)]
struct ChatDirectoryFilterRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatGroupSettingsResponse",
    type = "{ title: string | null; description: string | null; version: number }"
)]
struct ChatGroupSettingsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatMessageReactionRecord",
    type = "{ emoji: string; count: number; mine: boolean }"
)]
struct ChatMessageReactionRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatMentionCandidateRecord",
    type = "{ user_id: string; display_name: string }"
)]
struct ChatMentionCandidateRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatReplyPreviewRecord",
    type = "{ id: string; sender_name: string; body: string }"
)]
struct ChatReplyPreviewRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatHistoryMessageRecord",
    type = "{ id: string; room_id: string; sender_id: string; sender_name: string; body: string; document_id: string | null; created_at: string; edited_at: string | null; deleted_at: string | null; reactions: Array<ChatMessageReactionRecord>; content_version: number; mentions: Array<ChatMentionCandidateRecord>; can_moderate: boolean; reply?: ChatReplyPreviewRecord | null }"
)]
struct ChatHistoryMessageRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatMessageRecord",
    type = "{ id: string; room_id: string; sender_id: string; sender_name: string; body: string; document_id: string | null; created_at: string; edited_at: string | null; deleted_at: string | null; reactions: Array<ChatMessageReactionRecord> }"
)]
struct ChatMessageRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatRetentionPolicyResponse",
    type = "{ hours: number | null; default_hours: number; version: number; can_edit: boolean }"
)]
struct ChatRetentionPolicyResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatRoomMemberRecord",
    type = "{ user_id: string; display_name: string; joined_at: string }"
)]
struct ChatRoomMemberRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatRoomListItemRecord",
    type = "{ id: string; kind: string; title: string; job_id: string | null; owner_id: string | null; last_message_at: string | null; muted: boolean; unread_count: number }"
)]
struct ChatRoomListItemRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatRoomWithManualUnreadRecord",
    type = "{ id: string; kind: string; title: string; job_id: string | null; owner_id: string | null; last_message_at: string | null; muted: boolean; personal_deleted: boolean; manual_unread: boolean; last_message_preview: string | null; unread_count: number }"
)]
struct ChatRoomWithManualUnreadRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ChatTopicPinnedMessageRecord",
    type = "{ id: string; sender_name: string; created_at: string; body: string }"
)]
struct ChatTopicPinnedMessageRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClaimJobResponse",
    type = "{ status: 'not_eligible' | 'idempotency_conflict' | 'unavailable' | 'filled' | 'terms_changed' | 'already_assigned' | 'prerequisite_missing' | 'conflict' | 'quote_unavailable' | 'confirmed' | 'cancelled'; claim_id?: string }"
)]
struct ClaimJobResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClassFeedbackResponse",
    type = "{ count: number; average: number | null; comments: { items: Array<{ id: string; score: number | null; comment: string; source: 'lecturer' | 'company' }>; next: string | null }; rating: { score: number; comment: string; version: number } | null; can_rate: boolean; can_comment: boolean }"
)]
struct ClassFeedbackResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClearAcademyPublicLogoResponse",
    type = "{ installation_id: string; version: number; png_base64: null }"
)]
struct ClearAcademyPublicLogoResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClearAcademyPwaIconResponse",
    type = "{ installation_id: string; version: number; custom: false }"
)]
struct ClearAcademyPwaIconResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClearAdministrationActivityResponse",
    type = "{ removed: number }"
)]
struct ClearAdministrationActivityResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClientOrganisationRecord",
    type = "{ id: string; name: string; has_framework_contract: boolean }"
)]
struct ClientOrganisationRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClientRequestBriefResponse",
    type = "{ version: number; brief: { teaching_units: number; unit_minutes: number; instructions: string; required_documents: Array<string>; documents: Array<{ version_id: string; category: string }> } | null; editable: boolean; documents: Array<{ version_id: string; category: string; name: string; sha256: string | null }>; portable_offer?: JsonValue }"
)]
struct ClientRequestBriefResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClientRequestHistoryEntryRecord",
    type = "{ id: number; event: string; snapshot: { payload: JsonValue; status: string; job_id: string | null; brief: { teaching_units: number; unit_minutes: number; instructions: string; required_documents: Array<string>; documents: Array<{ version_id: string; category: string }> } | null; brief_version: number }; created_at: string }"
)]
struct ClientRequestHistoryEntryRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClientRequestRecord",
    type = "{ id: string; organisation_id: string; organisation_name: string; status: string; job_id: string | null; assigned_lecturer_id: string | null; assigned_lecturer_name: string | null; assigned_lecturers: Array<{ id: string; display_name: string }>; created_at: string; gross_amount: number | null; gross_total_amount: number | null; title: string; description: string; delivery_type: string; location: string; time_zone: string; currency: string; rate_unit: string; sessions: Array<{ starts_at: string; ends_at: string }>; topic_ids: Array<string> }"
)]
struct ClientRequestRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "ClientSpendSummaryRecord",
    type = "{ organisation_id: string; organisation_name: string; currency: string; request_count: number; published_count: number; assigned_count: number; gross_total_amount: number; gross_assigned_amount: number; teachers: Array<{ id: string; display_name: string }> }"
)]
struct ClientSpendSummaryRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CommercialAccessResponse",
    type = "{ can_manage_contracts: boolean; can_manage_finance: boolean; can_submit_invoice: boolean }"
)]
struct CommercialAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CommercialPersonRecord",
    type = "{ id: string; display_name?: string }"
)]
struct CommercialPersonRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CommissionAccessResponse",
    type = "{ can_manage_gross: boolean; can_manage_client_memberships: boolean; can_request: boolean; policy_configured: boolean; regular_lecturer_percent?: number | null; senior_lecturer_percent?: number | null; policy_version?: number; can_manage_own_course_pricing?: true }"
)]
struct CommissionAccessResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CommissionOfferPolicyResponse",
    type = "{ regular_lecturer_percent: number | null; senior_lecturer_percent: number | null; policy_version: number; platform_percent_override?: number; platform_share_per_teaching_day?: number; platform_share_fixed_total?: number; platform_total_amount?: number | null; gross_amount?: number; gross_total_amount?: number }"
)]
struct CommissionOfferPolicyResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CommissionReportRowRecord",
    type = "{ job_id: string; claim_id: string | null; organisation_id: string | null; organisation_name: string | null; title: string; status: string; currency: string | null; gross_amount: number | null; gross_total_amount: number | null; platform_percent: number | null; platform_total_amount: number | null; lecturer_net_amount: number | null; lecturer_net_total_amount: number | null; lecturer_id: string | null; lecturer_name: string | null; accepted_at: string | null; pricing_model: 'commission' | 'legacy_net'; capacity: number }"
)]
struct CommissionReportRowRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyWebhookSubscribeResponse",
    type = "{ id: string; signing_secret: string }"
)]
struct CompanyWebhookSubscribeResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyClassDirectoryResponse",
    type = "{ classes: Array<{ id: string; name: string; meeting_url: string | null }>; contacts: Array<{ id: string; name: string; email: string; phone: string }>; contact_id: string | null; contact_source: 'company_default' | 'company_single' | 'none' | null }"
)]
struct CompanyClassDirectoryResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyCourseDraftSnapshotResponse",
    type = "{ run: { id: string; template_id: string; organisation_id: string; time_zone: string; delivery_type: string; venue: string | null; teaching_language: string | null; published: false; archived_at: string | null; creation_origin: 'company'; course_sessions: Array<{ id: string; starts_at: string; ends_at: string }> }; revision: string }"
)]
struct CompanyCourseDraftSnapshotResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyCourseWebhookRecord",
    type = "{ id: string; active: boolean; integration_label: string; destination: string; premium_events: boolean; created_at: string; deliveries: Array<{ id: string; event_id: string; event_type: string; occurred_at: string; attempts: number; state: string }>; accounting_events?: true }"
)]
struct CompanyCourseWebhookRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyEmployeeAccountsResponse",
    type = "{ items: Array<{ id: string; display_name: string; email: string | null; active: boolean; added_at: string; can_manage: boolean }>; has_more: boolean }"
)]
struct CompanyEmployeeAccountsResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyImportCourseJsonResponse",
    type = "{ template_id: string | null; course_run_id: string | null; client_request_id: string | null; job_id: null; published: false }"
)]
struct CompanyImportCourseJsonResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyIntegrationKeyRecord",
    type = "{ id: string; label: string; created_at: string; expires_at: string | null; revoked_at: string | null; version: number; last_used_at: string | null; scope: 'courses.read' | 'reports.read' | 'enrolments.write'; webhook_eligible?: boolean }"
)]
struct CompanyIntegrationKeyRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyInvoiceIntakeCandidateRecord",
    type = "{ claim_id: string; job_id: string; title: string; currency: string; accepted_charge: string }"
)]
struct CompanyInvoiceIntakeCandidateRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyInvoiceIntakeCandidatesPageResponse",
    type = "{ items: Array<CompanyInvoiceIntakeCandidateRecord>; next_cursor: { accepted_at: string; claim_id: string } | null; selected: Array<CompanyInvoiceIntakeCandidateRecord> }"
)]
struct CompanyInvoiceIntakeCandidatesPageResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyInvoiceIntakeRecord",
    type = "{ id: string; status: 'pending' | 'approved' | 'rejected'; version: number; agreements: Array<{ claim_id: string; job_id: string; title: string; accepted_charge: string }>; submitted_at: string; reviewed_at: string | null; organisation_id: string | null; organisation_name: string | null; number: string | null; issued_on: string | null; due_on: string | null; currency: string | null; total_amount: string | null; accepted_amount: string | null; difference_reason: string | null; review_reason: string | null; document_id: string | null; document_version_id: string | null; pdf_name: string | null; invoice_id: string | null }"
)]
struct CompanyInvoiceIntakeRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyInvoiceIntakesResponse",
    type = "Array<CompanyInvoiceIntakeRecord> | { items: Array<CompanyInvoiceIntakeRecord>; next_cursor: { submitted_at: string; id: string } | null }"
)]
struct CompanyInvoiceIntakesResponse;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyInvoiceReviewRecord",
    type = "{ claim_id: string; job_id: string; job_title: string; lecturer_name: string; requested_at: string; invoices: Array<{ number: string; status: string }> }"
)]
struct CompanyInvoiceReviewRecord;

#[derive(ts_rs::TS)]
#[ts(
    rename = "CompanyJobForDeletionRecord",
    type = "{ id: string; title: string; organisation_id: string; organisation_name: string; can_delete: true }"
)]
struct CompanyJobForDeletionRecord;

pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "academy_administration",
        "AcademyAdministrationResponse | null",
    ),
    (
        "academy_assign_course_instructor",
        "AcademyAssignCourseInstructorResponse",
    ),
    (
        "academy_course_archive_runs",
        "AcademyCourseArchiveRunsResponse",
    ),
    (
        "academy_course_draft_options",
        "AcademyCourseDraftOptionsResponse | null",
    ),
    (
        "academy_course_instructor_candidates",
        "Array<AcademyCourseInstructorCandidateRecord>",
    ),
    (
        "academy_course_material_action",
        "AcademyCourseMaterialActionResponse",
    ),
    (
        "academy_course_participation_report",
        "AcademyCourseParticipationReportResponse",
    ),
    (
        "academy_course_publication",
        "AcademyCoursePublicationResponse | null",
    ),
    ("academy_create_organisation", "AcademyOrganisationRecord"),
    ("academy_customer_setup", "AcademyCustomerSetupResponse"),
    (
        "academy_draft_schedule",
        "AcademyDraftScheduleResponse | null",
    ),
    ("academy_learning_action", "AcademyLearningActionResponse"),
    ("academy_licence_receipt", "AcademyLicenceReceiptResponse"),
    ("academy_member_roles", "AcademyMemberRolesResponse"),
    (
        "academy_personal_settings",
        "AcademyPersonalSettingsResponse",
    ),
    (
        "academy_public_brand_links",
        "AcademyPublicBrandLinksResponse | null",
    ),
    (
        "academy_public_branding",
        "AcademyPublicBrandingResponse | null",
    ),
    ("academy_public_logo", "AcademyPublicLogoResponse | null"),
    (
        "academy_publish_course",
        "AcademyCourseCapacityResultResponse",
    ),
    ("academy_pwa_icon", "AcademyPwaIconResponse | null"),
    (
        "academy_release_course_instructor",
        "AcademyReleaseCourseInstructorResponse",
    ),
    ("academy_save_appearance", "AcademyAppearanceResponse"),
    (
        "academy_save_draft_schedule",
        "AcademyDraftScheduleResponse | null",
    ),
    (
        "academy_set_course_capacity",
        "AcademyCourseCapacityResultResponse",
    ),
    ("academy_set_management", "AcademyMemberRecord"),
    ("academy_set_member_active", "AcademyMemberRecord"),
    ("academy_set_member_role", "AcademyMemberRolesResponse"),
    (
        "academy_student_exam_pdf_options",
        "Array<AcademyStudentExamPdfOptionRecord>",
    ),
    ("academy_support_access", "AcademySupportAccessResponse"),
    ("academy_timetable", "AcademyTimetableResponse"),
    (
        "accept_company_participant_invitation",
        "AcceptCompanyParticipantInvitationResponse",
    ),
    ("account_api_access", "AccountApiAccessResponse"),
    ("accounting_access", "AccountingAccessResponse"),
    (
        "accounting_company_settlement",
        "AccountingSettlementResponse",
    ),
    (
        "accounting_customer_claims",
        "Array<AccountingCustomerClaimRecord>",
    ),
    (
        "accounting_customer_claims_page",
        "AccountingCustomerClaimsPageResponse",
    ),
    (
        "accounting_customer_credit_notes",
        "AccountingCustomerCreditNotesResponse",
    ),
    (
        "accounting_customer_settlement",
        "AccountingSettlementResponse",
    ),
    ("accounting_export", "AccountingExportResponse"),
    (
        "accounting_invoice_search",
        "AccountingInvoicesPageResponse",
    ),
    ("accounting_invoices", "AccountingInvoicesPageResponse"),
    (
        "accounting_settlement_journal",
        "AccountingSettlementJournalResponse",
    ),
    (
        "accounting_settlement_with_expenses",
        "AccountingSettlementJournalResponse",
    ),
    ("acknowledge_announcement", "string"),
    ("acknowledge_contract", "string"),
    ("add_company_class_note", "string"),
    ("admin_announcement", "AdminAnnouncementResponse"),
    ("admin_announcements", "AdminAnnouncementsResponse"),
    ("admin_audit_events", "AdminAuditEventsResponse"),
    ("analytics_access", "AnalyticsAccessResponse"),
    ("analytics_report", "AnalyticsReportResponse"),
    ("announcement", "AnnouncementResponse"),
    ("announcements", "AnnouncementsResponse"),
    (
        "apply_customer_invoice_credit_note",
        "ApplyCustomerInvoiceCreditNoteResponse",
    ),
    ("apply_job_direct_edit", "ApplyJobDirectEditResponse"),
    (
        "apply_json_calendar_commands",
        "ApplyJsonCalendarCommandsResponse",
    ),
    (
        "archived_personal_materials",
        "Array<ArchivedPersonalMaterialRecord>",
    ),
    (
        "assign_company_participant_courses",
        "AssignCompanyParticipantCoursesResponse",
    ),
    (
        "assignment_calendar_metadata",
        "Array<AssignmentCalendarMetadataRecord>",
    ),
    ("assignment_case_rows", "Array<AssignmentCaseRowRecord>"),
    (
        "assignment_change_cases_page",
        "AssignmentChangeCasesPageResponse",
    ),
    ("assignment_changes", "Array<AssignmentChangeDetailRecord>"),
    (
        "assignment_changes_for_view",
        "Array<AssignmentChangeDetailRecord>",
    ),
    ("assignment_confirmation", "AssignmentConfirmationResponse"),
    (
        "assignment_customer_settings",
        "AssignmentCustomerSettingsResponse",
    ),
    (
        "assignment_finance_export",
        "AssignmentFinanceExportResponse",
    ),
    (
        "assignment_finance_reconciliation",
        "AssignmentFinanceReconciliationResponse",
    ),
    ("assignment_job_titles", "Array<AssignmentJobTitleRecord>"),
    (
        "assignment_removal_appeals",
        "Array<AssignmentRemovalAppealRecord>",
    ),
    (
        "assignment_withdrawal_cases",
        "AssignmentWithdrawalCasesResponse",
    ),
    ("assignment_withdrawals", "AssignmentWithdrawalsResponse"),
    (
        "attach_course_session_evidence",
        "AttachCourseSessionEvidenceResponse",
    ),
    ("attention_preferences", "AttentionPreferencesResponse"),
    ("attest_qualification", "AttestQualificationResponse"),
    ("calendar_course_runs", "CalendarCourseRunsResponse"),
    (
        "calendar_invitation_recipients",
        "Array<CalendarInvitationRecipientRecord>",
    ),
    ("calendar_invitations", "CalendarInvitationsResponse"),
    ("cancel_job_assignment", "string"),
    ("cancel_own_course_enrolment", "null"),
    (
        "changeable_assignments",
        "Array<ChangeableAssignmentRecord>",
    ),
    (
        "changeable_assignments_for_link",
        "Array<ChangeableAssignmentRecord>",
    ),
    ("chat_contacts", "Array<ChatContactRecord>"),
    ("chat_directory_filters", "Array<ChatDirectoryFilterRecord>"),
    ("chat_group_settings", "ChatGroupSettingsResponse"),
    (
        "chat_history_context",
        "Array<ChatHistoryMessageRecord> | null",
    ),
    ("chat_history_page", "Array<ChatHistoryMessageRecord>"),
    (
        "chat_mention_candidates",
        "Array<ChatMentionCandidateRecord>",
    ),
    ("chat_messages", "Array<ChatMessageRecord>"),
    (
        "chat_messages_with_mentions",
        "Array<ChatHistoryMessageRecord>",
    ),
    (
        "chat_reply_previews",
        "Record<string, ChatReplyPreviewRecord | null>",
    ),
    ("chat_retention_policy", "ChatRetentionPolicyResponse"),
    ("chat_room_members", "Array<ChatRoomMemberRecord>"),
    ("chat_rooms_list", "Array<ChatRoomListItemRecord>"),
    (
        "chat_rooms_with_manual_unread",
        "Array<ChatRoomWithManualUnreadRecord>",
    ),
    (
        "chat_topic_pinned_messages",
        "Array<ChatTopicPinnedMessageRecord>",
    ),
    ("claim_job", "ClaimJobResponse"),
    ("claim_replacement", "ClaimJobResponse"),
    ("class_feedback", "ClassFeedbackResponse"),
    (
        "clear_academy_public_logo",
        "ClearAcademyPublicLogoResponse | null",
    ),
    (
        "clear_academy_pwa_icon",
        "ClearAcademyPwaIconResponse | null",
    ),
    (
        "clear_administration_activity",
        "ClearAdministrationActivityResponse",
    ),
    ("client_organisations", "Array<ClientOrganisationRecord>"),
    ("client_request_brief", "ClientRequestBriefResponse"),
    (
        "client_request_history",
        "Array<ClientRequestHistoryEntryRecord>",
    ),
    ("client_requests", "Array<ClientRequestRecord>"),
    ("client_spend_summary", "Array<ClientSpendSummaryRecord>"),
    ("commercial_access", "CommercialAccessResponse"),
    ("commercial_people", "Array<CommercialPersonRecord>"),
    ("commission_access", "CommissionAccessResponse"),
    (
        "commission_offer_policy",
        "CommissionOfferPolicyResponse | null",
    ),
    ("commission_report", "Array<CommissionReportRowRecord>"),
    (
        "commission_report_snapshot",
        "Array<CommissionReportRowRecord>",
    ),
    (
        "company_accounting_webhook_subscribe",
        "CompanyWebhookSubscribeResponse",
    ),
    ("company_class_directory", "CompanyClassDirectoryResponse"),
    (
        "company_course_draft_snapshot",
        "CompanyCourseDraftSnapshotResponse",
    ),
    (
        "company_course_webhook_list",
        "Array<CompanyCourseWebhookRecord>",
    ),
    (
        "company_course_webhook_subscribe",
        "CompanyWebhookSubscribeResponse",
    ),
    (
        "company_employee_accounts",
        "CompanyEmployeeAccountsResponse",
    ),
    (
        "company_import_course_json",
        "CompanyImportCourseJsonResponse",
    ),
    (
        "company_import_course_json_batch_item",
        "CompanyImportCourseJsonResponse",
    ),
    (
        "company_integration_keys",
        "Array<CompanyIntegrationKeyRecord>",
    ),
    (
        "company_invoice_intake_candidates",
        "Array<CompanyInvoiceIntakeCandidateRecord>",
    ),
    (
        "company_invoice_intake_candidates_page",
        "CompanyInvoiceIntakeCandidatesPageResponse",
    ),
    ("company_invoice_intakes", "CompanyInvoiceIntakesResponse"),
    (
        "company_invoice_reviews",
        "Array<CompanyInvoiceReviewRecord>",
    ),
    (
        "company_jobs_for_deletion",
        "Array<CompanyJobForDeletionRecord>",
    ),
];

pub(super) fn entries(cfg: &Config) -> Result<Vec<DeclEntry>, String> {
    Ok(vec![
        DeclEntry::of::<AcademyOrganisationRecord>(cfg)?,
        DeclEntry::of::<AcademyMemberRecord>(cfg)?,
        DeclEntry::of::<AcademyAdministrationResponse>(cfg)?,
        DeclEntry::of::<AcademyAssignCourseInstructorResponse>(cfg)?,
        DeclEntry::of::<AcademyCourseArchiveRunsResponse>(cfg)?,
        DeclEntry::of::<AcademyCourseDraftOptionsResponse>(cfg)?,
        DeclEntry::of::<AcademyCourseInstructorCandidateRecord>(cfg)?,
        DeclEntry::of::<AcademyCourseMaterialActionResponse>(cfg)?,
        DeclEntry::of::<AcademyCourseParticipationReportResponse>(cfg)?,
        DeclEntry::of::<AcademyCoursePublicationResponse>(cfg)?,
        DeclEntry::of::<AcademyCustomerSetupSettings>(cfg)?,
        DeclEntry::of::<AcademyCustomerSetupResponse>(cfg)?,
        DeclEntry::of::<AcademyDraftScheduleResponse>(cfg)?,
        DeclEntry::of::<AcademyLearningActionResponse>(cfg)?,
        DeclEntry::of::<AcademyLicenceReceiptResponse>(cfg)?,
        DeclEntry::of::<AcademyMemberRolesResponse>(cfg)?,
        DeclEntry::of::<AcademyAppearanceResponse>(cfg)?,
        DeclEntry::of::<AcademyPersonalSettingsResponse>(cfg)?,
        DeclEntry::of::<AcademyPublicBrandLinksResponse>(cfg)?,
        DeclEntry::of::<AcademyPublicBrandingResponse>(cfg)?,
        DeclEntry::of::<AcademyPublicLogoResponse>(cfg)?,
        DeclEntry::of::<AcademyCourseCapacityResultResponse>(cfg)?,
        DeclEntry::of::<AcademyPwaIconResponse>(cfg)?,
        DeclEntry::of::<AcademyReleaseCourseInstructorResponse>(cfg)?,
        DeclEntry::of::<AcademyStudentExamPdfOptionRecord>(cfg)?,
        DeclEntry::of::<AcademySupportGrantSummary>(cfg)?,
        DeclEntry::of::<AcademySupportDiagnostic>(cfg)?,
        DeclEntry::of::<AcademySupportAccessResponse>(cfg)?,
        DeclEntry::of::<AcademyTimetableResponse>(cfg)?,
        DeclEntry::of::<AcceptCompanyParticipantInvitationResponse>(cfg)?,
        DeclEntry::of::<AccountApiTokenRecord>(cfg)?,
        DeclEntry::of::<AccountApiAccessResponse>(cfg)?,
        DeclEntry::of::<AccountingAccessResponse>(cfg)?,
        DeclEntry::of::<AccountingSettlementCreditApplication>(cfg)?,
        DeclEntry::of::<AccountingSettlementPayment>(cfg)?,
        DeclEntry::of::<AccountingSettlementRefund>(cfg)?,
        DeclEntry::of::<AccountingSettlementResponse>(cfg)?,
        DeclEntry::of::<AccountingCustomerClaimRecord>(cfg)?,
        DeclEntry::of::<AccountingCustomerClaimsPageResponse>(cfg)?,
        DeclEntry::of::<AccountingCustomerCreditNotesResponse>(cfg)?,
        DeclEntry::of::<AccountingInvoiceRecord>(cfg)?,
        DeclEntry::of::<AccountingExportResponse>(cfg)?,
        DeclEntry::of::<AccountingInvoicesPageResponse>(cfg)?,
        DeclEntry::of::<AccountingSettlementJournalResponse>(cfg)?,
        DeclEntry::of::<AdminAnnouncementRevision>(cfg)?,
        DeclEntry::of::<AdminAnnouncementResponse>(cfg)?,
        DeclEntry::of::<AdminAnnouncementsResponse>(cfg)?,
        DeclEntry::of::<AdminAuditEventsResponse>(cfg)?,
        DeclEntry::of::<AnalyticsAccessResponse>(cfg)?,
        DeclEntry::of::<AnalyticsCurrencyBalance>(cfg)?,
        DeclEntry::of::<AnalyticsReportResponse>(cfg)?,
        DeclEntry::of::<AnnouncementResponse>(cfg)?,
        DeclEntry::of::<AnnouncementsResponse>(cfg)?,
        DeclEntry::of::<ApplyCustomerInvoiceCreditNoteResponse>(cfg)?,
        DeclEntry::of::<ApplyJobDirectEditResponse>(cfg)?,
        DeclEntry::of::<ApplyJsonCalendarCommandsResponse>(cfg)?,
        DeclEntry::of::<ArchivedPersonalMaterialRecord>(cfg)?,
        DeclEntry::of::<AssignCompanyParticipantCoursesResponse>(cfg)?,
        DeclEntry::of::<AssignmentCalendarMetadataRecord>(cfg)?,
        DeclEntry::of::<AssignmentCaseRowRecord>(cfg)?,
        DeclEntry::of::<AssignmentChangeSharedSchedule>(cfg)?,
        DeclEntry::of::<AssignmentChangeCasesPageResponse>(cfg)?,
        DeclEntry::of::<AssignmentChangeRetirementCandidate>(cfg)?,
        DeclEntry::of::<AssignmentChangeSnapshotView>(cfg)?,
        DeclEntry::of::<AssignmentChangeDetailRecord>(cfg)?,
        DeclEntry::of::<AssignmentConfirmationResponse>(cfg)?,
        DeclEntry::of::<AssignmentCustomerSettingsResponse>(cfg)?,
        DeclEntry::of::<AssignmentFinanceReconciliationResponse>(cfg)?,
        DeclEntry::of::<AssignmentFinanceExportResponse>(cfg)?,
        DeclEntry::of::<AssignmentJobTitleRecord>(cfg)?,
        DeclEntry::of::<AssignmentRemovalAppealRecord>(cfg)?,
        DeclEntry::of::<AssignmentWithdrawalCasesResponse>(cfg)?,
        DeclEntry::of::<AssignmentWithdrawalsResponse>(cfg)?,
        DeclEntry::of::<AttachCourseSessionEvidenceResponse>(cfg)?,
        DeclEntry::of::<AttentionPreferencesResponse>(cfg)?,
        DeclEntry::of::<AttestQualificationResponse>(cfg)?,
        DeclEntry::of::<CalendarCourseRunEventPage>(cfg)?,
        DeclEntry::of::<CalendarCourseRunsResponse>(cfg)?,
        DeclEntry::of::<CalendarInvitationRecipientRecord>(cfg)?,
        DeclEntry::of::<CalendarInvitationsResponse>(cfg)?,
        DeclEntry::of::<ChangeableAssignmentRecord>(cfg)?,
        DeclEntry::of::<ChatContactRecord>(cfg)?,
        DeclEntry::of::<ChatDirectoryFilterRecord>(cfg)?,
        DeclEntry::of::<ChatGroupSettingsResponse>(cfg)?,
        DeclEntry::of::<ChatMessageReactionRecord>(cfg)?,
        DeclEntry::of::<ChatMentionCandidateRecord>(cfg)?,
        DeclEntry::of::<ChatReplyPreviewRecord>(cfg)?,
        DeclEntry::of::<ChatHistoryMessageRecord>(cfg)?,
        DeclEntry::of::<ChatMessageRecord>(cfg)?,
        DeclEntry::of::<ChatRetentionPolicyResponse>(cfg)?,
        DeclEntry::of::<ChatRoomMemberRecord>(cfg)?,
        DeclEntry::of::<ChatRoomListItemRecord>(cfg)?,
        DeclEntry::of::<ChatRoomWithManualUnreadRecord>(cfg)?,
        DeclEntry::of::<ChatTopicPinnedMessageRecord>(cfg)?,
        DeclEntry::of::<ClaimJobResponse>(cfg)?,
        DeclEntry::of::<ClassFeedbackResponse>(cfg)?,
        DeclEntry::of::<ClearAcademyPublicLogoResponse>(cfg)?,
        DeclEntry::of::<ClearAcademyPwaIconResponse>(cfg)?,
        DeclEntry::of::<ClearAdministrationActivityResponse>(cfg)?,
        DeclEntry::of::<ClientOrganisationRecord>(cfg)?,
        DeclEntry::of::<ClientRequestBriefResponse>(cfg)?,
        DeclEntry::of::<ClientRequestHistoryEntryRecord>(cfg)?,
        DeclEntry::of::<ClientRequestRecord>(cfg)?,
        DeclEntry::of::<ClientSpendSummaryRecord>(cfg)?,
        DeclEntry::of::<CommercialAccessResponse>(cfg)?,
        DeclEntry::of::<CommercialPersonRecord>(cfg)?,
        DeclEntry::of::<CommissionAccessResponse>(cfg)?,
        DeclEntry::of::<CommissionOfferPolicyResponse>(cfg)?,
        DeclEntry::of::<CommissionReportRowRecord>(cfg)?,
        DeclEntry::of::<CompanyWebhookSubscribeResponse>(cfg)?,
        DeclEntry::of::<CompanyClassDirectoryResponse>(cfg)?,
        DeclEntry::of::<CompanyCourseDraftSnapshotResponse>(cfg)?,
        DeclEntry::of::<CompanyCourseWebhookRecord>(cfg)?,
        DeclEntry::of::<CompanyEmployeeAccountsResponse>(cfg)?,
        DeclEntry::of::<CompanyImportCourseJsonResponse>(cfg)?,
        DeclEntry::of::<CompanyIntegrationKeyRecord>(cfg)?,
        DeclEntry::of::<CompanyInvoiceIntakeCandidateRecord>(cfg)?,
        DeclEntry::of::<CompanyInvoiceIntakeCandidatesPageResponse>(cfg)?,
        DeclEntry::of::<CompanyInvoiceIntakeRecord>(cfg)?,
        DeclEntry::of::<CompanyInvoiceIntakesResponse>(cfg)?,
        DeclEntry::of::<CompanyInvoiceReviewRecord>(cfg)?,
        DeclEntry::of::<CompanyJobForDeletionRecord>(cfg)?,
    ])
}
