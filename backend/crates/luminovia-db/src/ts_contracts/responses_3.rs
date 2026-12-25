use super::DeclEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::Config;

// ---------------------------------------------------------------------------
// 1. Invoices, Accounting & Customer Claims
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceBrowserInputsEntry")]
struct InvoiceBrowserInputsEntry {
    id: String,
    amount: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceBrowserInputsProfile")]
struct InvoiceBrowserInputsProfile {
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceBrowserInputsItem")]
struct InvoiceBrowserInputsItem {
    id: String,
    user_id: String,
    issued_on: String,
    currency: String,
    status: String,
    labels: Vec<String>,
    total_amount: String,
    entries: Vec<InvoiceBrowserInputsEntry>,
    #[ts(optional)]
    number: Option<String>,
    #[ts(optional)]
    due_on: Option<String>,
    #[ts(optional)]
    profile: Option<InvoiceBrowserInputsProfile>,
    #[ts(optional)]
    note: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesContractOption")]
struct InvoiceSeriesContractOption {
    id: String,
    version: i32,
    kind: String,
    effective_from: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceExceptionActive")]
struct InvoiceExceptionActive {
    id: String,
    amount: f64,
    due_on: String,
    contract_version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceExceptionOptionsResponse")]
struct InvoiceExceptionOptionsResponse {
    contracts: Vec<InvoiceSeriesContractOption>,
    maximum_amount: f64,
    currency: String,
    active: Option<InvoiceExceptionActive>,
    can_approve: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceRecordItem")]
struct InvoiceRecordItem {
    id: String,
    user_id: String,
    user_name: String,
    number: String,
    issued_on: String,
    due_on: String,
    currency: String,
    total_amount: f64,
    paid_amount: f64,
    status: String,
    document_id: String,
    document_version_id: String,
    claim_ids: Vec<String>,
    created_at: String,
    note: String,
    paid_at: Option<String>,
    labels: Vec<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceHistoryNextCursor")]
struct InvoiceHistoryNextCursor {
    rank: u8,
    due: String,
    created_at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceHistoryResponse")]
struct InvoiceHistoryResponse {
    items: Vec<InvoiceRecordItem>,
    next_cursor: Option<InvoiceHistoryNextCursor>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceHistoryOverviewTotal")]
struct InvoiceHistoryOverviewTotal {
    currency: String,
    invoiced: String,
    paid: String,
    outstanding: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceHistoryOverviewMonth")]
struct InvoiceHistoryOverviewMonth {
    currency: String,
    invoiced: String,
    paid: String,
    outstanding: String,
    month: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceHistoryOverviewResponse")]
struct InvoiceHistoryOverviewResponse {
    labels: Vec<String>,
    totals: Vec<InvoiceHistoryOverviewTotal>,
    months: Vec<InvoiceHistoryOverviewMonth>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoicePaymentsItem")]
struct InvoicePaymentsItem {
    id: String,
    amount: f64,
    currency: String,
    paid_at: String,
    reference: String,
    recorded_by_name: String,
    created_at: String,
    voided_at: Option<String>,
    void_reason: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceReviewCasesItem")]
struct InvoiceReviewCasesItem {
    id: String,
    claim_id: String,
    job_id: String,
    title: String,
    lecturer_id: String,
    lecturer_name: String,
    reason: String,
    requested_at: String,
    scheduled_end: Option<String>,
    accepted_total: f64,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesCreditItem")]
struct InvoiceSeriesCreditItem {
    payment_id: String,
    invoice_id: String,
    invoice_number: String,
    amount: f64,
    paid_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesRepaymentItem")]
struct InvoiceSeriesRepaymentItem {
    id: String,
    amount: f64,
    received_on: String,
    reference: String,
    recorded_at: Option<String>,
    voided_at: Option<String>,
    void_note: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesCorrectionOptions")]
struct InvoiceSeriesCorrectionOptions {
    claim_id: String,
    currency: String,
    ceiling: f64,
    credited: f64,
    contracts: Vec<InvoiceSeriesContractOption>,
    can_propose: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesCorrectionEntry")]
struct InvoiceSeriesCorrectionEntry {
    id: String,
    claim_id: String,
    title: String,
    currency: String,
    contract_version: i32,
    reviewed_total: f64,
    credited: f64,
    balance: f64,
    repaid: f64,
    outstanding: f64,
    due_on: String,
    note: String,
    proposed_at: Option<String>,
    responded_at: Option<String>,
    dispute_note: Option<String>,
    withdrawn_at: Option<String>,
    withdrawal_note: Option<String>,
    state: String,
    credits: Vec<InvoiceSeriesCreditItem>,
    repayments: Vec<InvoiceSeriesRepaymentItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesCorrectionsResponse")]
struct InvoiceSeriesCorrectionsResponse {
    options: Option<InvoiceSeriesCorrectionOptions>,
    entries: Vec<InvoiceSeriesCorrectionEntry>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesRecordItem")]
struct InvoiceSeriesRecordItem {
    id: String,
    claim_id: String,
    title: String,
    currency: String,
    kind: String,
    contract_version: i32,
    gross_amount: f64,
    credit_amount: f64,
    amount: f64,
    due_on: String,
    approved_at: Option<String>,
    note: String,
    state: String,
    invoice_id: Option<String>,
    invoice_number: Option<String>,
    credits: Vec<InvoiceSeriesCreditItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "InvoiceSeriesOptionsResponse")]
struct InvoiceSeriesOptionsResponse {
    claim_id: String,
    currency: String,
    ceiling: f64,
    credited: f64,
    contracts: Vec<InvoiceSeriesContractOption>,
    can_interim: bool,
    can_final: bool,
    approvals: Vec<InvoiceSeriesRecordItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "CustomerInvoiceMutationResponse")]
struct CustomerInvoiceMutationResponse {
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyInvoiceExceptionsItem")]
struct MyInvoiceExceptionsItem {
    id: String,
    claim_id: String,
    title: String,
    contract_version: i32,
    amount: f64,
    currency: String,
    due_on: String,
    approved_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyInvoiceReviewCandidatesItem")]
struct MyInvoiceReviewCandidatesItem {
    claim_id: String,
    job_id: String,
    title: String,
    claim_status: String,
    reason: String,
    review_status: Option<String>,
    resolution_note: Option<String>,
    requested_at: Option<String>,
    scheduled_end: Option<String>,
}

// ---------------------------------------------------------------------------
// 2. Tokens & Integration Keys
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "IssueAccountApiTokenMetadata")]
struct IssueAccountApiTokenMetadata {
    id: String,
    label: String,
    scopes: Vec<String>,
    created_at: String,
    expires_at: String,
    last_used_at: Option<String>,
    revoked_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "IssueAccountApiTokenResponse")]
struct IssueAccountApiTokenResponse {
    token: IssueAccountApiTokenMetadata,
    credential: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "IssueCompanyIntegrationKeyResponse")]
struct IssueCompanyIntegrationKeyResponse {
    id: String,
    version: i32,
    credential: String,
}

// ---------------------------------------------------------------------------
// 3. Jobs, Discovery, Dispatch, Matching & Substitutions
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBoardItem")]
struct JobBoardItem {
    id: String,
    title: String,
    status: String,
    version: i32,
    capacity: i32,
    confirmed_count: usize,
    can_transition: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBoardPageLecturer")]
struct JobBoardPageLecturer {
    id: String,
    display_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBoardPageItem")]
struct JobBoardPageItem {
    id: String,
    title: String,
    status: String,
    version: i32,
    capacity: i32,
    confirmed_count: usize,
    can_transition: bool,
    created_at: String,
    course_run_id: Option<String>,
    assigned_lecturers: Vec<JobBoardPageLecturer>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBoardPageResponse")]
struct JobBoardPageResponse {
    items: Vec<JobBoardPageItem>,
    has_more: bool,
    next_before_at: Option<String>,
    next_before_id: Option<String>,
    lecturers: Vec<JobBoardPageLecturer>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDispatchContact")]
struct JobDispatchContact {
    name: String,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBriefingResponse")]
struct JobBriefingResponse {
    version: i32,
    contact_visibility: String,
    has_contact: bool,
    contact_visible: bool,
    can_manage: bool,
    can_edit: bool,
    fallback_contact: Option<JobDispatchContact>,
    reference_url: String,
    reference_label: String,
    reference_description: String,
    contact_name: String,
    contact_email: String,
    contact_phone: String,
    contact_description: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobBuildingBlockReferenceResponse")]
struct JobBuildingBlockReferenceResponse {
    template_id: String,
    building_block_id: String,
    source_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobCommissionReportItem")]
struct JobCommissionReportItem {
    job_id: String,
    claim_id: Option<String>,
    organisation_id: Option<String>,
    organisation_name: Option<String>,
    title: String,
    status: String,
    currency: Option<String>,
    gross_amount: Option<f64>,
    gross_total_amount: Option<f64>,
    platform_percent: Option<f64>,
    platform_total_amount: Option<f64>,
    lecturer_net_amount: Option<f64>,
    lecturer_net_total_amount: Option<f64>,
    lecturer_id: Option<String>,
    lecturer_name: Option<String>,
    accepted_at: Option<String>,
    pricing_model: String,
    capacity: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDeliveryLocation")]
struct JobDeliveryLocation {
    city: Option<String>,
    country: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDeliverySummary")]
struct JobDeliverySummary {
    mode: Option<String>,
    locations: Vec<JobDeliveryLocation>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobSessionWindow")]
struct JobSessionWindow {
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobRenderedSession")]
struct JobRenderedSession {
    id: String,
    job_id: String,
    starts_at: String,
    ends_at: String,
    #[ts(optional = nullable)]
    course_session_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobRequirementTopic")]
struct JobRequirementTopic {
    topic_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDetailResponse")]
struct JobDetailResponse {
    id: String,
    title: String,
    description: String,
    customer_name: String,
    location: String,
    delivery_type: String,
    time_zone: String,
    status: String,
    currency: String,
    total_amount: Option<f64>,
    #[ts(optional)]
    dispatch_only: Option<bool>,
    #[ts(optional)]
    customer_hidden: Option<bool>,
    #[ts(optional)]
    company_internal: Option<bool>,
    #[ts(optional = nullable)]
    delivery_summary: Option<JobDeliverySummary>,
    #[ts(optional = nullable)]
    urgent_reopened_at: Option<String>,
    #[ts(optional = nullable)]
    customer_reveal_at: Option<String>,
    #[ts(optional = nullable)]
    course_run_id: Option<String>,
    amount: Option<f64>,
    rate_unit: String,
    terms: String,
    terms_version: i32,
    requires_contract: bool,
    claim_deadline: Option<String>,
    capacity: i32,
    capacity_basis: String,
    created_at: String,
    job_sessions: Vec<JobRenderedSession>,
    job_requirements: Vec<JobRequirementTopic>,
    confirmed_count: i32,
    open_positions: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDiscoveryItem")]
struct JobDiscoveryItem {
    id: String,
    title: String,
    description: String,
    customer_name: String,
    location: String,
    delivery_type: String,
    time_zone: String,
    status: String,
    currency: String,
    total_amount: Option<f64>,
    #[ts(optional)]
    dispatch_only: Option<bool>,
    #[ts(optional)]
    customer_hidden: Option<bool>,
    #[ts(optional)]
    company_internal: Option<bool>,
    #[ts(optional = nullable)]
    delivery_summary: Option<JobDeliverySummary>,
    #[ts(optional = nullable)]
    urgent_reopened_at: Option<String>,
    #[ts(optional = nullable)]
    customer_reveal_at: Option<String>,
    #[ts(optional = nullable)]
    course_run_id: Option<String>,
    #[ts(optional = nullable)]
    first_starts_at: Option<String>,
    #[ts(optional)]
    session_count: Option<usize>,
    #[ts(optional = nullable)]
    amount: Option<f64>,
    #[ts(optional)]
    rate_unit: Option<String>,
    #[ts(optional)]
    terms: Option<String>,
    #[ts(optional)]
    terms_version: Option<i32>,
    #[ts(optional)]
    requires_contract: Option<bool>,
    #[ts(optional = nullable)]
    claim_deadline: Option<String>,
    #[ts(optional)]
    capacity: Option<i32>,
    #[ts(optional)]
    capacity_basis: Option<String>,
    #[ts(optional)]
    created_at: Option<String>,
    #[ts(optional)]
    job_sessions: Option<Vec<JobRenderedSession>>,
    #[ts(optional)]
    job_requirements: Option<Vec<JobRequirementTopic>>,
    #[ts(optional)]
    confirmed_count: Option<i32>,
    #[ts(optional)]
    open_positions: Option<i32>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDiscoveryNextCursor")]
struct JobDiscoveryNextCursor {
    id: String,
    number: String,
    text: String,
    urgent: bool,
    fingerprint: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDiscoveryEchoFilters")]
struct JobDiscoveryEchoFilters {
    q: String,
    customer: String,
    topic_ids: Vec<String>,
    delivery: String,
    status: String,
    from: String,
    to: String,
    zone: String,
    currency: String,
    unit: String,
    min_total: Option<f64>,
    max_total: Option<f64>,
    min_rate: Option<f64>,
    max_rate: Option<f64>,
    min_hours: Option<f64>,
    max_hours: Option<f64>,
    available_only: bool,
    include_history: bool,
    sort: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDiscoveryResponse")]
struct JobDiscoveryResponse {
    items: Vec<JobDiscoveryItem>,
    next_cursor: Option<JobDiscoveryNextCursor>,
    has_more: bool,
    as_of: String,
    filters: JobDiscoveryEchoFilters,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDashboardAcceptedFee")]
struct JobDashboardAcceptedFee {
    total_amount: f64,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDashboardNextAssignmentJob")]
struct JobDashboardNextAssignmentJob {
    id: String,
    #[ts(optional = nullable)]
    course_run_id: Option<String>,
    title: String,
    company_internal: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDashboardNextAssignment")]
struct JobDashboardNextAssignment {
    id: String,
    starts_at: String,
    ends_at: String,
    accepted_fee: Option<JobDashboardAcceptedFee>,
    job: JobDashboardNextAssignmentJob,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDashboardManagement")]
struct JobDashboardManagement {
    drafts: i64,
    expired: i64,
    upcoming: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDashboardResponse")]
struct JobDashboardResponse {
    open_count: usize,
    assignment_count: usize,
    next_session_count: usize,
    next_assignments: Vec<JobDashboardNextAssignment>,
    matching: bool,
    suggestions: Vec<JobDetailResponse>,
    management: Option<JobDashboardManagement>,
    as_of: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDirectEditCompensationCap")]
struct JobDirectEditCompensationCap {
    amount: Option<f64>,
    total_amount: Option<f64>,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDirectEditFields")]
struct JobDirectEditFields {
    sessions: Vec<JobSessionWindow>,
    topic_ids: Vec<String>,
    requires_contract: bool,
    claim_deadline: Option<String>,
    amount: Option<f64>,
    total_amount: Option<f64>,
    gross_amount: Option<f64>,
    gross_total_amount: Option<f64>,
    #[ts(optional = nullable)]
    platform_share_per_teaching_day: Option<f64>,
    title: String,
    description: String,
    location: String,
    time_zone: String,
    delivery_type: String,
    status: String,
    terms: String,
    currency: String,
    rate_unit: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDirectEditSnapshotResponse")]
struct JobDirectEditSnapshotResponse {
    job_id: String,
    version: i32,
    assignment_id: Option<String>,
    can_edit_compensation: bool,
    compensation_cap: Option<JobDirectEditCompensationCap>,
    can_edit_gross: bool,
    fields: JobDirectEditFields,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDispatchClassOption")]
struct JobDispatchClassOption {
    id: String,
    name: String,
    meeting_url: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobDispatchOptionsResponse")]
struct JobDispatchOptionsResponse {
    classes: Vec<JobDispatchClassOption>,
    contact: Option<JobDispatchContact>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobLifecycleSession")]
struct JobLifecycleSession {
    starts_at: String,
    ends_at: String,
    released_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobLifecycleEvent")]
struct JobLifecycleEvent {
    #[serde(rename = "type")]
    r#type: String,
    created_at: String,
    reason: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobLifecycleClaim")]
struct JobLifecycleClaim {
    id: String,
    lecturer_id: String,
    lecturer_name: String,
    status: String,
    created_at: String,
    can_cancel: bool,
    sessions: Vec<JobLifecycleSession>,
    events: Vec<JobLifecycleEvent>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobLifecycleResponse")]
struct JobLifecycleResponse {
    class_id: Option<String>,
    class_name: Option<String>,
    meeting_url: Option<String>,
    dispatch_contact: Option<JobDispatchContact>,
    can_edit_dispatch: bool,
    version: i32,
    capacity: i32,
    capacity_basis: String,
    confirmed_count: i32,
    open_positions: i32,
    can_set_capacity: bool,
    gross_budget: Option<f64>,
    max_net_budget: Option<f64>,
    can_manage: bool,
    can_edit_metadata: bool,
    replaceable_claim_ids: Vec<String>,
    organisation_id: Option<String>,
    can_reassign_company: bool,
    can_edit: bool,
    can_assign_unpublished: bool,
    can_edit_course_details: bool,
    can_edit_schedule: bool,
    can_duplicate: bool,
    claims: Vec<JobLifecycleClaim>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobMatchingRequirementsResponse")]
struct JobMatchingRequirementsResponse {
    version: i32,
    can_edit: bool,
    can_admin_override: bool,
    qualification_topics: Vec<String>,
    teaching_languages: Vec<String>,
    document_evidence_required: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobOfferItem")]
struct JobOfferItem {
    id: String,
    title: String,
    description: String,
    customer_name: String,
    location: String,
    delivery_type: String,
    time_zone: String,
    status: String,
    currency: String,
    amount: Option<f64>,
    total_amount: Option<f64>,
    #[ts(optional)]
    dispatch_only: Option<bool>,
    #[ts(optional)]
    company_internal: Option<bool>,
    #[ts(optional = nullable)]
    urgent_reopened_at: Option<String>,
    rate_unit: String,
    terms: String,
    terms_version: i32,
    requires_contract: bool,
    claim_deadline: Option<String>,
    capacity: i32,
    capacity_basis: String,
    created_at: String,
    job_sessions: Vec<JobRenderedSession>,
    job_requirements: Vec<JobRequirementTopic>,
    lifecycle_version: i32,
    #[ts(optional = nullable)]
    course_run_id: Option<String>,
    #[ts(optional = nullable)]
    created_by: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPickerItem")]
struct JobPickerItem {
    id: String,
    title: String,
    customer_name: String,
    course_run_id: Option<String>,
    time_zone: String,
    starts_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPickerNextCursor")]
struct JobPickerNextCursor {
    id: String,
    at: String,
    fingerprint: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPickerResponse")]
struct JobPickerResponse {
    items: Vec<JobPickerItem>,
    selected: Option<JobPickerItem>,
    next_cursor: Option<JobPickerNextCursor>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPublicationInvitee")]
struct JobPublicationInvitee {
    id: String,
    name: String,
    status: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPublicationPlanResponse")]
struct JobPublicationPlanResponse {
    version: i32,
    time_zone: String,
    can_schedule: bool,
    state: Option<String>,
    audience: Option<String>,
    opens_at: Option<String>,
    selection_ends_at: Option<String>,
    invitees: Vec<JobPublicationInvitee>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobPublicationCandidatesItem")]
struct JobPublicationCandidatesItem {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobRelatedNavigationRoom")]
struct JobRelatedNavigationRoom {
    id: String,
    kind: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobRelatedNavigationResponse")]
struct JobRelatedNavigationResponse {
    course_id: String,
    rooms: Vec<JobRelatedNavigationRoom>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobCandidateQuote")]
struct JobCandidateQuote {
    amount: f64,
    total_amount: f64,
    currency: String,
    rate_unit: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobReplacementCandidatesItem")]
struct JobReplacementCandidatesItem {
    id: String,
    name: String,
    eligibility: String,
    terms_version: i32,
    quote: Option<JobCandidateQuote>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManualAssignmentCandidatesItem")]
struct ManualAssignmentCandidatesItem {
    id: String,
    name: String,
    eligibility: String,
    terms_version: i32,
    quote: Option<JobCandidateQuote>,
    match_reasons: Vec<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobSourceMetadataResponse")]
struct JobSourceMetadataResponse {
    file_name: String,
    sha256: String,
    max_bytes: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobSubstitutionQuote")]
struct JobSubstitutionQuote {
    #[ts(optional)]
    title: Option<String>,
    #[ts(optional)]
    customer_name: Option<String>,
    #[ts(optional)]
    location: Option<String>,
    #[ts(optional)]
    time_zone: Option<String>,
    #[ts(optional)]
    delivery_type: Option<String>,
    #[ts(optional = nullable)]
    amount: Option<f64>,
    #[ts(optional = nullable)]
    total_amount: Option<f64>,
    #[ts(optional = nullable)]
    currency: Option<String>,
    #[ts(optional = nullable)]
    rate_unit: Option<String>,
    #[ts(optional = nullable)]
    terms: Option<String>,
    #[ts(optional = nullable)]
    terms_version: Option<i32>,
    #[ts(optional)]
    requires_contract: Option<bool>,
    #[ts(optional)]
    sessions: Option<Vec<JobSessionWindow>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobSubstitutionItem")]
struct JobSubstitutionItem {
    id: String,
    job_id: String,
    original_claim_id: String,
    target_user_id: String,
    target_name: String,
    proposer_name: String,
    reason: String,
    quote: JobSubstitutionQuote,
    quote_hash: Option<String>,
    status: String,
    created_at: String,
    expires_at: String,
    accepted_claim_id: Option<String>,
    can_accept: bool,
    can_withdraw: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "JobWaitlistResponse")]
struct JobWaitlistResponse {
    job_id: String,
    title: String,
    joined: bool,
    available: bool,
    can_join: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyJobWaitlistItem")]
struct MyJobWaitlistItem {
    job_id: String,
    title: String,
    joined: bool,
    available: bool,
    can_join: bool,
    joined_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManualAssignJobResponse")]
struct ManualAssignJobResponse {
    status: String,
    #[ts(optional)]
    claim_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyAssignmentFeesItem")]
struct MyAssignmentFeesItem {
    job_id: String,
    total_amount: f64,
    currency: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyJobAllocationSession")]
struct MyJobAllocationSession {
    id: String,
    claim_id: String,
    released_at: Option<String>,
    starts_at: String,
    ends_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyJobAllocationResponse")]
struct MyJobAllocationResponse {
    id: String,
    job_id: String,
    lecturer_id: String,
    status: String,
    created_at: String,
    terms_version: i32,
    amount: f64,
    total_amount: f64,
    currency: String,
    terms: String,
    rate_unit: String,
    assignment_sessions: Vec<MyJobAllocationSession>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnLecturerMatchingPreferencesResponse")]
struct OwnLecturerMatchingPreferencesResponse {
    version: i32,
    delivery_formats: Vec<String>,
    teaching_languages: Vec<String>,
    teaching_days: Vec<i16>,
    teaching_start: Option<String>,
    teaching_end: Option<String>,
    urgent_cover: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "RecommendedJobsItem")]
struct RecommendedJobsItem {
    id: String,
    title: String,
    customer: String,
    starts_at: String,
    time_zone: String,
    topic_matches: usize,
    favourite_topic: bool,
    favourite_customer: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReplacementAssignmentsItem")]
struct ReplacementAssignmentsItem {
    claim_id: String,
    job_id: String,
    title: String,
    lecturer: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReplacementMarketplaceQuote")]
struct ReplacementMarketplaceQuote {
    amount: f64,
    total_amount: f64,
    currency: String,
    rate_unit: String,
    terms: Option<String>,
    terms_version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReplacementMarketplaceItem")]
struct ReplacementMarketplaceItem {
    id: String,
    title: String,
    job_id: String,
    time_zone: String,
    status: String,
    mode: String,
    emergency: bool,
    version: i32,
    created_at: String,
    can_cancel: bool,
    can_claim: bool,
    quote: Option<ReplacementMarketplaceQuote>,
    reason: Option<String>,
    sessions: Vec<JobSessionWindow>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReportAssignmentSickDayResponse")]
struct ReportAssignmentSickDayResponse {
    job_id: String,
    released_sessions: i32,
    teaching_date: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "RequestAssignmentWithdrawalResponse")]
struct RequestAssignmentWithdrawalResponse {
    id: String,
    status: String,
}

// ---------------------------------------------------------------------------
// 4. Knowledge, Learning Analytics & Learning Programs
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "KnowledgeAccessResponse")]
struct KnowledgeAccessResponse {
    can_author: bool,
    can_publish_wiki: bool,
    can_moderate_forum: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "KnowledgeCategoriesItem")]
struct KnowledgeCategoriesItem {
    id: String,
    kind: String,
    slug: String,
    label_de: String,
    label_en: String,
    archived: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsOrganisation")]
struct LearningAnalyticsOrganisation {
    id: String,
    name: String,
    company: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsAccessResponse")]
struct LearningAnalyticsAccessResponse {
    personal: bool,
    staff: bool,
    time_zone: Option<String>,
    organisations: Vec<LearningAnalyticsOrganisation>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsTotals")]
struct LearningAnalyticsTotals {
    courses: usize,
    upcoming: usize,
    participants: usize,
    sessions: usize,
    minutes: f64,
    enrolments: usize,
    completions: usize,
    certificates: usize,
    present: usize,
    absent: usize,
    excused: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsMonth")]
struct LearningAnalyticsMonth {
    month: String,
    finished: usize,
    upcoming: usize,
    enrolments: usize,
    completions: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsCourse")]
struct LearningAnalyticsCourse {
    id: String,
    title: String,
    organisation: String,
    class_name: Option<String>,
    status: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    cohort_date: String,
    sessions: usize,
    minutes: f64,
    enrolments: usize,
    completions: usize,
    certificates: usize,
    present: usize,
    absent: usize,
    excused: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsAssessmentCourse")]
struct LearningAnalyticsAssessmentCourse {
    course_id: String,
    quiz_learners: Option<usize>,
    quiz_attempts: Option<usize>,
    quiz_passes: Option<usize>,
    quiz_best_average: Option<f64>,
    published_grades: Option<usize>,
    published_grade_average: Option<f64>,
    submission_learners: Option<usize>,
    submission_attempts: Option<usize>,
    released_reviews: Option<usize>,
    competency_learners: Option<usize>,
    competency_decisions: Option<usize>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsAssessment")]
struct LearningAnalyticsAssessment {
    metric_version: i32,
    minimum_learner_count: usize,
    courses: Vec<LearningAnalyticsAssessmentCourse>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningAnalyticsReportResponse")]
struct LearningAnalyticsReportResponse {
    time_zone: String,
    totals: LearningAnalyticsTotals,
    months: Vec<LearningAnalyticsMonth>,
    courses: Vec<LearningAnalyticsCourse>,
    #[ts(optional)]
    assessment: Option<LearningAnalyticsAssessment>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramClassProgressItem")]
struct LearningProgramClassProgressItem {
    class_id: String,
    class_name: String,
    participants: u64,
    participants_completed: u64,
    module_slots: u64,
    modules_completed: u64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramGradeItem")]
struct LearningProgramGradeItem {
    position: i32,
    title: String,
    course_id: String,
    revision: i32,
    released_at: String,
    policy_version: i32,
    percent: Option<f64>,
    passed: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramGradeReportResponse")]
struct LearningProgramGradeReportResponse {
    grade_count: usize,
    mean_percent: Option<f64>,
    grades: Vec<LearningProgramGradeItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramCohortGradesRow")]
struct LearningProgramCohortGradesRow {
    participant_id: String,
    name: String,
    report: LearningProgramGradeReportResponse,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramCohortGradesResponse")]
struct LearningProgramCohortGradesResponse {
    more: bool,
    rows: Vec<LearningProgramCohortGradesRow>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsSummary")]
struct LearningProgramsSummary {
    id: String,
    title: String,
    organisation_name: String,
    archived: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsNamedOption")]
struct LearningProgramsNamedOption {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsCourseOption")]
struct LearningProgramsCourseOption {
    id: String,
    title: String,
    starts_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsCandidateOption")]
struct LearningProgramsCandidateOption {
    id: String,
    name: String,
    reference: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramStep")]
struct LearningProgramStep {
    course_id: Option<String>,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramPathRule")]
struct LearningProgramPathRule {
    mode: String,
    positions: Vec<i32>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramPrerequisiteException")]
struct LearningProgramPrerequisiteException {
    revision: i32,
    active: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramPrerequisiteItem")]
struct LearningProgramPrerequisiteItem {
    position: i32,
    title: String,
    completed: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramStepPrerequisites")]
struct LearningProgramStepPrerequisites {
    mode: String,
    items: Vec<LearningProgramPrerequisiteItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramProgressStep")]
struct LearningProgramProgressStep {
    course_id: String,
    title: String,
    state: String,
    receipt_id: Option<String>,
    prerequisite_exception: Option<LearningProgramPrerequisiteException>,
    can_open: bool,
    #[ts(optional)]
    completion_credited: Option<bool>,
    #[ts(optional)]
    prerequisites: Option<LearningProgramStepPrerequisites>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramProgress")]
struct LearningProgramProgress {
    completed: usize,
    total: usize,
    completed_at: Option<String>,
    steps: Vec<LearningProgramProgressStep>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramPlacement")]
struct LearningProgramPlacement {
    class_id: Option<String>,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramRosterItem")]
struct LearningProgramRosterItem {
    id: String,
    name: String,
    active: bool,
    placement: Option<LearningProgramPlacement>,
    progress: LearningProgramProgress,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsDetail")]
struct LearningProgramsDetail {
    id: String,
    organisation_id: String,
    title: String,
    description: String,
    sequential: bool,
    version: i32,
    archived: bool,
    manage: bool,
    can_manage_path_exceptions: bool,
    can_read_grades: bool,
    can_write: bool,
    can_edit: bool,
    steps: Option<Vec<LearningProgramStep>>,
    path_rules: Option<BTreeMap<String, LearningProgramPathRule>>,
    curriculum: Option<BTreeMap<String, Value>>,
    progress: Option<LearningProgramProgress>,
    learner_name: Option<String>,
    organisation_name: String,
    classes: Option<Vec<LearningProgramsNamedOption>>,
    roster: Option<Vec<LearningProgramRosterItem>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LearningProgramsResponse")]
struct LearningProgramsResponse {
    programs: Vec<LearningProgramsSummary>,
    organisations: Vec<LearningProgramsNamedOption>,
    courses: Vec<LearningProgramsCourseOption>,
    candidates: Vec<LearningProgramsCandidateOption>,
    detail: Option<LearningProgramsDetail>,
    writable: bool,
}

// ---------------------------------------------------------------------------
// 5. Lecturer Compensation, Expenses & Reviews
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerCompensationResponse")]
struct LecturerCompensationResponse {
    mode: String,
    percent: f64,
    daily_rate: f64,
    currency: String,
    version: i32,
    is_customized: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseActionResponse")]
struct LecturerExpenseActionResponse {
    id: String,
    revision: i32,
    state: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseInvoicesItem")]
struct LecturerExpenseInvoicesItem {
    id: String,
    number: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseOptionSession")]
struct LecturerExpenseOptionSession {
    id: String,
    starts_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseOptionsItem")]
struct LecturerExpenseOptionsItem {
    claim_id: String,
    title: String,
    sessions: Vec<LecturerExpenseOptionSession>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseReportItem")]
struct LecturerExpenseReportItem {
    id: String,
    claim_id: String,
    lecturer_id: String,
    lecturer_name: Option<String>,
    customer_id: Option<String>,
    customer_name: Option<String>,
    course_id: Option<String>,
    session_id: Option<String>,
    session_starts_at: Option<String>,
    state: String,
    revision: i32,
    category: String,
    spent_on: String,
    description: String,
    currency: String,
    requested_amount: String,
    approved_amount: Option<String>,
    receipt_version_id: String,
    receipt_name: String,
    review_note: String,
    invoice_id: Option<String>,
    invoice_number: Option<String>,
    invoice_state: Option<String>,
    paid_on: Option<String>,
    payment_reference: Option<String>,
    title: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseReportTotal")]
struct LecturerExpenseReportTotal {
    currency: String,
    submitted: String,
    approved: String,
    paid: String,
    outstanding: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerExpenseReportResponse")]
struct LecturerExpenseReportResponse {
    items: Vec<LecturerExpenseReportItem>,
    totals: Vec<LecturerExpenseReportTotal>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LecturerReviewsItem")]
struct LecturerReviewsItem {
    id: Option<String>,
    course_run_id: Option<String>,
    course_title: Option<String>,
    rating: i32,
    comment: Option<String>,
    version: i32,
    created_at: Option<String>,
    updated_at: Option<String>,
    mine: bool,
    reviewer_label: String,
    reviewer_id: Option<String>,
    hidden: bool,
    moderation_reason: String,
}

// ---------------------------------------------------------------------------
// 6. Chat Archives, Training Blocks, LTI & Mail
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ChatArchiveSummaryItem")]
struct ChatArchiveSummaryItem {
    id: String,
    source: String,
    source_exported_at: String,
    imported_at: String,
    message_count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ListChatArchivesResponse")]
struct ListChatArchivesResponse {
    items: Vec<ChatArchiveSummaryItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReadChatArchiveReaction")]
struct ReadChatArchiveReaction {
    emoji: String,
    count: u64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReadChatArchiveAttachment")]
struct ReadChatArchiveAttachment {
    name: String,
    mime_type: String,
    size_bytes: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReadChatArchiveMessage")]
struct ReadChatArchiveMessage {
    id: String,
    sender_name: String,
    body: String,
    created_at: String,
    edited_at: Option<String>,
    reply_to_id: Option<String>,
    reactions: Vec<ReadChatArchiveReaction>,
    attachment: Option<ReadChatArchiveAttachment>,
    position: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReadChatArchiveResponse")]
struct ReadChatArchiveResponse {
    archive: ChatArchiveSummaryItem,
    messages: Vec<ReadChatArchiveMessage>,
    next_before_position: Option<i32>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ListTrainingBlockImportsItem")]
struct ListTrainingBlockImportsItem {
    job_id: String,
    code: Option<String>,
    department: Option<String>,
    status: String,
    provisional: bool,
    external_id: String,
    title: String,
    session_count: usize,
    scheduled_minutes: f64,
    starts_at: Option<String>,
    ends_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ListTrainingBlockOffersItem")]
struct ListTrainingBlockOffersItem {
    job_id: String,
    code: Option<String>,
    department: Option<String>,
    status: String,
    provisional: bool,
    session_count: usize,
    scheduled_minutes: f64,
    starts_at: Option<String>,
    ends_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewTrainingBlockImportBlock")]
struct PreviewTrainingBlockImportBlock {
    external_id: String,
    job_id: Option<String>,
    decision: String,
    candidate_count: usize,
    review_warning: Option<String>,
    session_count: usize,
    provisional: Value,
    changed_fields: Vec<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewTrainingBlockImportScheduleChange")]
struct PreviewTrainingBlockImportScheduleChange {
    external_id: String,
    decision: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewTrainingBlockImportResponse")]
struct PreviewTrainingBlockImportResponse {
    review_token: String,
    blocks: Vec<PreviewTrainingBlockImportBlock>,
    internal_rows: usize,
    internal_changes: Vec<PreviewTrainingBlockImportScheduleChange>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LtiDeepLinkReviewLineItem")]
struct LtiDeepLinkReviewLineItem {
    label: Option<String>,
    maximum: f64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "LtiDeepLinkReviewResponse")]
struct LtiDeepLinkReviewResponse {
    run_id: String,
    #[ts(optional = nullable)]
    title: Option<String>,
    #[ts(optional = nullable)]
    target_uri: Option<String>,
    #[ts(optional)]
    published: Option<bool>,
    #[ts(optional)]
    line_item: Option<LtiDeepLinkReviewLineItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MailDeliveryFailuresItem")]
struct MailDeliveryFailuresItem {
    id: String,
    kind: String,
    status: String,
    recipient: Option<String>,
    created_at: String,
    failed_at: String,
    error_code: Option<String>,
    retry_allowed: bool,
}

// ---------------------------------------------------------------------------
// 7. Management Commands, Profiles, People & Qualifications
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManageAnnouncementRevision")]
struct ManageAnnouncementRevision {
    id: String,
    announcement_id: String,
    revision: i32,
    title_de: String,
    title_en: String,
    body_de: String,
    body_en: String,
    important: bool,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    audience_roles: Vec<String>,
    created_by: String,
    created_at: String,
    #[ts(optional)]
    published_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManageAnnouncementResponse")]
struct ManageAnnouncementResponse {
    id: String,
    version: i32,
    archived_at: Option<String>,
    updated_at: String,
    draft: Option<ManageAnnouncementRevision>,
    published: Option<ManageAnnouncementRevision>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManageGlobalEventResponse")]
struct ManageGlobalEventResponse {
    id: String,
    title: String,
    description: String,
    link_url: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    time_zone: String,
    version: i32,
    published: bool,
    archived_at: Option<String>,
    updated_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManageTimesheetResponse")]
struct ManageTimesheetResponse {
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

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManagedProfileResponse")]
struct ManagedProfileResponse {
    display_name: String,
    locale: String,
    time_zone: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ManagedProfileDetailsResponse")]
struct ManagedProfileDetailsResponse {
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

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnProfileDetailsResponse")]
struct OwnProfileDetailsResponse {
    country: String,
    teaching_experience: String,
    languages: Vec<String>,
    labels: Vec<String>,
    teaching_minutes: Option<i64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonProfileTopic")]
struct PersonProfileTopic {
    id: String,
    label_de: Option<String>,
    label_en: Option<String>,
    kind: String,
    verified: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonProfileCv")]
struct PersonProfileCv {
    id: String,
    current_version_id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonProfileCertificate")]
struct PersonProfileCertificate {
    id: String,
    current_version_id: String,
    name: String,
    status: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonProfileResponse")]
struct PersonProfileResponse {
    country: String,
    teaching_experience: String,
    languages: Vec<String>,
    labels: Vec<String>,
    teaching_minutes: Option<i64>,
    id: Option<String>,
    luminovia_user_id: Option<String>,
    display_name: Option<String>,
    bio_de: Option<String>,
    bio_en: Option<String>,
    time_zone: Option<String>,
    can_moderate: bool,
    topics: Vec<PersonProfileTopic>,
    cv: Option<PersonProfileCv>,
    certificates: Vec<PersonProfileCertificate>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PeopleDirectoryReadiness")]
struct PeopleDirectoryReadiness {
    confirmed_after_invite: Option<bool>,
    setup: bool,
    booking: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PeopleDirectoryItem")]
struct PeopleDirectoryItem {
    id: String,
    luminovia_user_id: Option<String>,
    display_name: String,
    bio_de: Option<String>,
    bio_en: Option<String>,
    time_zone: Option<String>,
    country: String,
    languages: Vec<String>,
    labels: Vec<String>,
    topics: Vec<PersonProfileTopic>,
    rating_average: f64,
    review_count: i64,
    #[ts(optional)]
    readiness: Option<PeopleDirectoryReadiness>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonRatingReceivedItem")]
struct PersonRatingReceivedItem {
    id: String,
    stars: i32,
    comment: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonRatingResponse")]
struct PersonRatingResponse {
    stars: Option<i32>,
    comment: String,
    #[ts(optional)]
    received: Option<Vec<PersonRatingReceivedItem>>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ProfileAvatarResponse")]
struct ProfileAvatarResponse {
    version_id: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ProfileTopicPreferencesResponse")]
struct ProfileTopicPreferencesResponse {
    can_share: bool,
    visible: bool,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "QualificationPageCursor")]
struct QualificationPageCursor {
    at: String,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationCertificateItem")]
struct OwnQualificationCertificateItem {
    version_id: String,
    document_id: String,
    name: String,
    sha256: String,
    version: i32,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationCertificatesResponse")]
struct OwnQualificationCertificatesResponse {
    items: Vec<OwnQualificationCertificateItem>,
    next_cursor: Option<QualificationPageCursor>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "QualificationHistoryItem")]
struct QualificationHistoryItem {
    id: String,
    action: String,
    version: i32,
    evidence_id: Option<String>,
    verified: Option<bool>,
    valid_until: Option<String>,
    basis: Option<String>,
    actor_name: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "QualificationHistoryResponse")]
struct QualificationHistoryResponse {
    items: Vec<QualificationHistoryItem>,
    next_cursor: Option<QualificationPageCursor>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "QualificationReviewEvidence")]
struct QualificationReviewEvidence {
    id: String,
    version_id: String,
    document_id: String,
    name: String,
    sha256: String,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "QualificationReviewResponse")]
struct QualificationReviewResponse {
    user_id: String,
    topic_id: String,
    verified: bool,
    valid_until: Option<String>,
    version: i32,
    evidence: Option<QualificationReviewEvidence>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportSelfDeclared")]
struct OwnQualificationPassportSelfDeclared {
    country: Option<String>,
    languages: Option<Vec<String>>,
    teaching_experience: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportEvidence")]
struct OwnQualificationPassportEvidence {
    name: String,
    version: i64,
    sha256: String,
    bound_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportAttestation")]
struct OwnQualificationPassportAttestation {
    at: String,
    basis: Option<String>,
    verified: Option<bool>,
    valid_until: Option<String>,
    evidence_sha256: Option<String>,
    evidence_withdrawn: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportEntry")]
struct OwnQualificationPassportEntry {
    topic_id: String,
    label_de: Option<String>,
    label_en: Option<String>,
    archived: bool,
    status: String,
    verified: bool,
    valid_until: Option<String>,
    record_version: i64,
    current_evidence_status: String,
    current_evidence: Option<OwnQualificationPassportEvidence>,
    attestation: Option<OwnQualificationPassportAttestation>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportData")]
struct OwnQualificationPassportData {
    #[serde(rename = "type")]
    r#type: String,
    schema_version: u32,
    locale: String,
    issued_at: String,
    display_name: Option<String>,
    time_zone: Option<String>,
    self_declared: OwnQualificationPassportSelfDeclared,
    qualifications: Vec<OwnQualificationPassportEntry>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OwnQualificationPassportResponse")]
struct OwnQualificationPassportResponse {
    issued_at: String,
    hash: String,
    data: OwnQualificationPassportData,
    #[ts(optional)]
    render_lines: Option<Vec<String>>,
}

// ---------------------------------------------------------------------------
// 8. Personal Calendar, Workspaces, Favourites, Push & Notifications
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyAvailabilityItem")]
struct MyAvailabilityItem {
    id: String,
    user_id: String,
    kind: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    notes: String,
    share_with_management: bool,
    version: i32,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCalendarSubscriptionsItem")]
struct MyCalendarSubscriptionsItem {
    id: String,
    label: String,
    include_private: bool,
    version: i32,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonalCalendarWindowPersonalItem")]
struct PersonalCalendarWindowPersonalItem {
    id: String,
    starts_at: String,
    ends_at: String,
    title: String,
    user_id: String,
    description: String,
    meeting_url: String,
    time_zone: String,
    recurrence_series_id: Option<String>,
    edit_version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonalCalendarWindowJobClaims")]
struct PersonalCalendarWindowJobClaims {
    job_id: String,
    title: String,
    course_run_id: Option<String>,
    organisation_id: Option<String>,
    organisation_name: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonalCalendarWindowAssignmentItem")]
struct PersonalCalendarWindowAssignmentItem {
    id: String,
    starts_at: String,
    ends_at: String,
    job_claims: PersonalCalendarWindowJobClaims,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[serde(untagged)]
#[ts(rename = "PersonalCalendarWindowItem")]
enum PersonalCalendarWindowItem {
    Personal(PersonalCalendarWindowPersonalItem),
    Assignment(PersonalCalendarWindowAssignmentItem),
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonalCalendarWindowResponse")]
struct PersonalCalendarWindowResponse {
    items: Vec<PersonalCalendarWindowItem>,
    has_more: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCourseWorkspacesFullItem")]
struct MyCourseWorkspacesFullItem {
    id: String,
    title: String,
    time_zone: String,
    organisation_name: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    instructor_names: Vec<String>,
    session_count: usize,
    elapsed_session_count: usize,
    lms_enabled: bool,
    description: String,
    syllabus: String,
    venue: String,
    delivery_type: String,
    next_start_at: Option<String>,
    participant: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCourseWorkspacesCardItem")]
struct MyCourseWorkspacesCardItem {
    id: String,
    title: String,
    time_zone: String,
    organisation_name: String,
    starts_at: Option<String>,
    ends_at: Option<String>,
    instructor_names: Vec<String>,
    session_count: usize,
    elapsed_session_count: usize,
    lms_enabled: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCourseWorkspacesCursor")]
struct MyCourseWorkspacesCursor {
    at: Option<String>,
    id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCourseWorkspacesPageResponse")]
struct MyCourseWorkspacesPageResponse {
    items: Vec<MyCourseWorkspacesCardItem>,
    next_cursor: Option<MyCourseWorkspacesCursor>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyFavouritesItem")]
struct MyFavouritesItem {
    kind: String,
    id: String,
    label: String,
    created_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyFavouritesOrganisation")]
struct MyFavouritesOrganisation {
    id: String,
    label: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyFavouritesResponse")]
struct MyFavouritesResponse {
    items: Vec<MyFavouritesItem>,
    organisations: Vec<MyFavouritesOrganisation>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyPushDevicesItem")]
struct MyPushDevicesItem {
    id: String,
    label: String,
    device_token: String,
    created_at: String,
    expires_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyPushDevicesResponse")]
struct MyPushDevicesResponse {
    enabled: bool,
    public_key: Option<String>,
    devices: Vec<MyPushDevicesItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationChannelPreferencesEmail")]
struct NotificationChannelPreferencesEmail {
    chat: bool,
    forum: bool,
    job_updates: bool,
    assignments: bool,
    courses: bool,
    events: bool,
    invoices: bool,
    reminders: bool,
    announcements: bool,
    other: bool,
    company_orders: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationChannelPreferencesPush")]
struct NotificationChannelPreferencesPush {
    chat: bool,
    forum: bool,
    job_updates: bool,
    assignments: bool,
    courses: bool,
    events: bool,
    invoices: bool,
    reminders: bool,
    announcements: bool,
    other: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationChannelPreferencesChannels")]
struct NotificationChannelPreferencesChannels {
    email: NotificationChannelPreferencesEmail,
    push: NotificationChannelPreferencesPush,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationChannelPreferencesResponse")]
struct NotificationChannelPreferencesResponse {
    version: i32,
    channels: NotificationChannelPreferencesChannels,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationInboxItem")]
struct NotificationInboxItem {
    id: String,
    kind: String,
    read_at: Option<String>,
    created_at: String,
    href: Option<String>,
    title: String,
    #[ts(optional)]
    assignment_removed: Option<bool>,
    #[ts(optional)]
    removal_reason: Option<String>,
    #[ts(optional)]
    appeal_claim_id: Option<String>,
    #[ts(optional)]
    appeal_status: Option<String>,
    #[ts(optional)]
    appeal_decision_reason: Option<String>,
    #[ts(optional)]
    assignment_replaced: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationInboxResponse")]
struct NotificationInboxResponse {
    items: Vec<NotificationInboxItem>,
    unread_count: u64,
    as_of: String,
    quiet_active: bool,
    #[ts(optional)]
    attention_count: Option<u64>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "NotificationPreferencesResponse")]
struct NotificationPreferencesResponse {
    version: i32,
    chat: bool,
    forum: bool,
    job_updates: bool,
    reminders: bool,
    events: bool,
    invoices: bool,
}

// ---------------------------------------------------------------------------
// 9. Organisations, Participants, Contracts & Platform Operations
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "MyCompanyParticipantInvitationsItem")]
struct MyCompanyParticipantInvitationsItem {
    organisation_id: String,
    organisation_name: String,
    version: i32,
    source: String,
    expires_at: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "RemoveCompanyParticipantResponse")]
struct RemoveCompanyParticipantResponse {
    status: String,
    organisation_id: String,
    user_id: String,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "RequestCompanyParticipantLinkResponse")]
struct RequestCompanyParticipantLinkResponse {
    status: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationContractDownloadResponse")]
struct OrganisationContractDownloadResponse {
    document_id: String,
    version_id: String,
    sha256: String,
    file_name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationContractsItem")]
struct OrganisationContractsItem {
    id: String,
    file_name: String,
    created_at: String,
    approved: bool,
    valid_until: Option<String>,
    active: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationContractsResponse")]
struct OrganisationContractsResponse {
    items: Vec<OrganisationContractsItem>,
    has_more: bool,
    can_review: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationDirectoryCompanyItem")]
struct OrganisationDirectoryCompanyItem {
    id: String,
    name: String,
    #[ts(optional = nullable)]
    country: Option<String>,
    #[ts(optional = nullable)]
    time_zone: Option<String>,
    #[ts(optional = nullable)]
    industry: Option<String>,
    #[ts(optional = nullable)]
    city: Option<String>,
    #[ts(optional)]
    tags: Option<Vec<String>>,
    #[ts(optional = nullable)]
    archived_at: Option<String>,
    #[ts(optional)]
    contact_count: Option<i64>,
    #[ts(optional)]
    active_course_count: Option<i64>,
    #[ts(optional)]
    active_order_count: Option<i64>,
    #[ts(optional)]
    active_contract_count: Option<i64>,
    #[ts(optional)]
    member_count: Option<i64>,
    #[ts(optional)]
    primary_contact_email: Option<String>,
    #[ts(optional)]
    primary_contact_name: Option<String>,
    #[ts(optional)]
    lms_enabled: Option<bool>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationDirectoryContactItem")]
struct OrganisationDirectoryContactItem {
    id: Option<String>,
    organisation_id: Option<String>,
    name: Option<String>,
    position: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
    archived_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationDirectoryMembershipItem")]
struct OrganisationDirectoryMembershipItem {
    organisation_id: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "OrganisationDirectoryIntakeItem")]
struct OrganisationDirectoryIntakeItem {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlanCourseSeriesConflict")]
struct PlanCourseSeriesConflict {
    run_no: usize,
    session_no: usize,
    reason: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlanCourseSeriesResponse")]
struct PlanCourseSeriesResponse {
    run_ids: Vec<String>,
    conflicts: Vec<PlanCourseSeriesConflict>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformJsonPlanResultItem")]
struct PlatformJsonPlanResultItem {
    key: String,
    kind: String,
    action: String,
    #[ts(optional)]
    id: Option<String>,
    #[ts(optional = nullable)]
    revision: Option<Value>,
    #[ts(optional)]
    values: Option<Value>,
    #[ts(optional)]
    editable: Option<Value>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformJsonPlanResponse")]
struct PlatformJsonPlanResponse {
    format: String,
    version: i32,
    applied: bool,
    results: Vec<PlatformJsonPlanResultItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformJsonTargetsItem")]
struct PlatformJsonTargetsItem {
    id: String,
    label: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformJsonTargetsResponse")]
struct PlatformJsonTargetsResponse {
    items: Vec<PlatformJsonTargetsItem>,
    next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformLmsSettingsResponse")]
struct PlatformLmsSettingsResponse {
    enabled: bool,
    version: i32,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewInstallation")]
struct PlatformSystemOverviewInstallation {
    edition: String,
    installed_release: Option<String>,
    licensed_release: Option<String>,
    lms_enabled: bool,
    server_time: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewStorageKind")]
struct PlatformSystemOverviewStorageKind {
    kind: String,
    document_count: i64,
    total_bytes: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewStorageStatus")]
struct PlatformSystemOverviewStorageStatus {
    status: String,
    document_count: i64,
    total_bytes: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewStorage")]
struct PlatformSystemOverviewStorage {
    total_documents: i64,
    total_bytes: i64,
    active_documents: i64,
    archived_documents: i64,
    clean_documents: i64,
    pending_documents: i64,
    version_count: i64,
    version_bytes: i64,
    by_kind: Vec<PlatformSystemOverviewStorageKind>,
    by_status: Vec<PlatformSystemOverviewStorageStatus>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewEntities")]
struct PlatformSystemOverviewEntities {
    profiles: i64,
    lecturers: i64,
    organisations: i64,
    course_templates: i64,
    course_runs: i64,
    jobs_published: i64,
    jobs_filled: i64,
    support_tickets_open: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewMailQueue")]
struct PlatformSystemOverviewMailQueue {
    pending: i64,
    failed: i64,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewAudit")]
struct PlatformSystemOverviewAudit {
    events_total: i64,
    latest_event_at: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewRuntimeGuidance")]
struct PlatformSystemOverviewRuntimeGuidance {
    health_live_path: String,
    health_ready_path: String,
    updater_unit: String,
    backup_mode: String,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PlatformSystemOverviewResponse")]
struct PlatformSystemOverviewResponse {
    installation: PlatformSystemOverviewInstallation,
    storage: PlatformSystemOverviewStorage,
    entities: PlatformSystemOverviewEntities,
    mail_queue: PlatformSystemOverviewMailQueue,
    audit: PlatformSystemOverviewAudit,
    runtime_guidance: PlatformSystemOverviewRuntimeGuidance,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewCourseDeletionBlocker")]
struct PreviewCourseDeletionBlocker {
    code: String,
    kind: String,
    count: usize,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewCourseDeletionReferenceLinks")]
struct PreviewCourseDeletionReferenceLinks {
    support_ticket_ids: Vec<String>,
    enquiry_id: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PreviewCourseDeletionsItem")]
struct PreviewCourseDeletionsItem {
    plan_id: String,
    kind: String,
    id: String,
    label: String,
    counts: BTreeMap<String, u64>,
    blockers: Vec<PreviewCourseDeletionBlocker>,
    can_confirm: bool,
    expires_at: String,
    #[ts(optional)]
    course_reference_links: Option<PreviewCourseDeletionReferenceLinks>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PublishedCourseExamResultsItem")]
struct PublishedCourseExamResultsItem {
    run_id: String,
    course: String,
    title: String,
    score: i32,
    published_at: String,
    passed: bool,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PublishedCourseExamResultsResponse")]
struct PublishedCourseExamResultsResponse {
    average: Option<f64>,
    results: Vec<PublishedCourseExamResultsItem>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ReassignOrganisationContactResponse")]
struct ReassignOrganisationContactResponse {
    course_count: u64,
    company_default_count: u64,
}

// ---------------------------------------------------------------------------
// Route -> Response Type Map (126 routes)
// ---------------------------------------------------------------------------

pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "invoice_browser_inputs",
        "Array<InvoiceBrowserInputsItem> | null",
    ),
    (
        "invoice_exception_options",
        "InvoiceExceptionOptionsResponse",
    ),
    ("invoice_history", "InvoiceHistoryResponse"),
    ("invoice_history_overview", "InvoiceHistoryOverviewResponse"),
    ("invoice_payments", "Array<InvoicePaymentsItem>"),
    ("invoice_record", "Array<InvoiceRecordItem>"),
    ("invoice_records", "Array<InvoiceRecordItem>"),
    ("invoice_review_cases", "Array<InvoiceReviewCasesItem>"),
    (
        "invoice_series_corrections",
        "InvoiceSeriesCorrectionsResponse",
    ),
    ("invoice_series_options", "InvoiceSeriesOptionsResponse"),
    ("invoice_series_records", "Array<InvoiceSeriesRecordItem>"),
    ("issue_account_api_token", "IssueAccountApiTokenResponse"),
    (
        "issue_company_integration_key",
        "IssueCompanyIntegrationKeyResponse",
    ),
    (
        "issue_scoped_company_integration_key",
        "IssueCompanyIntegrationKeyResponse",
    ),
    ("job_board", "Array<JobBoardItem>"),
    ("job_board_page", "JobBoardPageResponse"),
    ("job_briefing", "JobBriefingResponse"),
    (
        "job_building_block_reference",
        "JobBuildingBlockReferenceResponse | null",
    ),
    ("job_commission_report", "Array<JobCommissionReportItem>"),
    ("job_dashboard", "JobDashboardResponse"),
    ("job_detail", "JobDetailResponse"),
    ("job_direct_edit_snapshot", "JobDirectEditSnapshotResponse"),
    ("job_discovery", "JobDiscoveryResponse"),
    ("job_dispatch_options", "JobDispatchOptionsResponse"),
    ("job_lifecycle", "JobLifecycleResponse"),
    (
        "job_matching_requirements",
        "JobMatchingRequirementsResponse",
    ),
    ("job_offers", "Array<JobOfferItem>"),
    ("job_picker", "JobPickerResponse"),
    ("job_publication_action", "JobPublicationPlanResponse"),
    (
        "job_publication_candidates",
        "Array<JobPublicationCandidatesItem>",
    ),
    ("job_publication_plan", "JobPublicationPlanResponse"),
    ("job_related_navigation", "JobRelatedNavigationResponse"),
    (
        "job_replacement_candidates",
        "Array<JobReplacementCandidatesItem>",
    ),
    ("job_source_metadata", "JobSourceMetadataResponse"),
    ("job_substitutions", "Array<JobSubstitutionItem>"),
    ("job_waitlist", "JobWaitlistResponse"),
    ("knowledge_access", "KnowledgeAccessResponse"),
    ("knowledge_categories", "Array<KnowledgeCategoriesItem>"),
    (
        "learning_analytics_access",
        "LearningAnalyticsAccessResponse",
    ),
    (
        "learning_analytics_report",
        "LearningAnalyticsReportResponse",
    ),
    (
        "learning_program_class_progress",
        "Array<LearningProgramClassProgressItem>",
    ),
    (
        "learning_program_cohort_grades",
        "LearningProgramCohortGradesResponse",
    ),
    (
        "learning_program_grade_report",
        "LearningProgramGradeReportResponse",
    ),
    ("learning_programs", "LearningProgramsResponse"),
    ("lecturer_compensation", "LecturerCompensationResponse"),
    ("lecturer_expense_action", "LecturerExpenseActionResponse"),
    (
        "lecturer_expense_invoices",
        "Array<LecturerExpenseInvoicesItem>",
    ),
    (
        "lecturer_expense_options",
        "Array<LecturerExpenseOptionsItem>",
    ),
    ("lecturer_expense_report", "LecturerExpenseReportResponse"),
    ("lecturer_reviews", "Array<LecturerReviewsItem>"),
    ("list_chat_archives", "ListChatArchivesResponse"),
    (
        "list_training_block_imports",
        "Array<ListTrainingBlockImportsItem>",
    ),
    (
        "list_training_block_offers",
        "Array<ListTrainingBlockOffersItem>",
    ),
    ("lti_deep_link_review", "LtiDeepLinkReviewResponse"),
    ("mail_delivery_failures", "Array<MailDeliveryFailuresItem>"),
    ("manage_announcement", "ManageAnnouncementResponse"),
    ("manage_course_enrolment", "null"),
    ("manage_global_event", "ManageGlobalEventResponse"),
    ("manage_job_offer", "string"),
    ("manage_timesheet", "ManageTimesheetResponse"),
    ("managed_profile", "ManagedProfileResponse"),
    ("managed_profile_details", "ManagedProfileDetailsResponse"),
    ("manual_assign_job", "ManualAssignJobResponse"),
    (
        "manual_assign_job_with_exception",
        "ManualAssignJobResponse",
    ),
    (
        "manual_assignment_candidates",
        "Array<ManualAssignmentCandidatesItem>",
    ),
    ("mark_course_day_prepared", "string"),
    ("moderate_course_review", "null"),
    ("my_assignment_fees", "Array<MyAssignmentFeesItem>"),
    ("my_availability", "Array<MyAvailabilityItem>"),
    (
        "my_calendar_subscriptions",
        "Array<MyCalendarSubscriptionsItem>",
    ),
    (
        "my_company_participant_invitations",
        "Array<MyCompanyParticipantInvitationsItem>",
    ),
    (
        "my_course_workspaces",
        "Array<MyCourseWorkspacesFullItem> | MyCourseWorkspacesPageResponse",
    ),
    ("my_favourites", "MyFavouritesResponse"),
    ("my_invoice_exceptions", "Array<MyInvoiceExceptionsItem>"),
    (
        "my_invoice_review_candidates",
        "Array<MyInvoiceReviewCandidatesItem>",
    ),
    ("my_job_allocation", "MyJobAllocationResponse | null"),
    ("my_job_waitlist", "Array<MyJobWaitlistItem>"),
    ("my_push_devices", "MyPushDevicesResponse"),
    (
        "notification_channel_preferences",
        "NotificationChannelPreferencesResponse",
    ),
    ("notification_inbox", "NotificationInboxResponse"),
    (
        "notification_preferences",
        "NotificationPreferencesResponse | null",
    ),
    (
        "organisation_contract_download",
        "OrganisationContractDownloadResponse | null",
    ),
    ("organisation_contracts", "OrganisationContractsResponse"),
    (
        "organisation_directory",
        "Array<OrganisationDirectoryCompanyItem> | Array<OrganisationDirectoryContactItem> | Array<OrganisationDirectoryMembershipItem> | Array<OrganisationDirectoryIntakeItem> | string | null",
    ),
    (
        "own_lecturer_matching_preferences",
        "OwnLecturerMatchingPreferencesResponse",
    ),
    ("own_profile_details", "OwnProfileDetailsResponse"),
    (
        "own_qualification_certificates",
        "OwnQualificationCertificatesResponse",
    ),
    (
        "own_qualification_passport",
        "OwnQualificationPassportResponse",
    ),
    ("people_directory", "Array<PeopleDirectoryItem>"),
    ("person_profile", "PersonProfileResponse"),
    ("person_rating", "PersonRatingResponse | null"),
    ("personal_calendar_window", "PersonalCalendarWindowResponse"),
    ("plan_course_series", "PlanCourseSeriesResponse"),
    ("platform_json_plan", "PlatformJsonPlanResponse"),
    ("platform_json_targets", "PlatformJsonTargetsResponse"),
    ("platform_lms_settings", "PlatformLmsSettingsResponse"),
    ("platform_system_overview", "PlatformSystemOverviewResponse"),
    (
        "preview_course_deletions",
        "Array<PreviewCourseDeletionsItem | null>",
    ),
    (
        "preview_training_block_import",
        "PreviewTrainingBlockImportResponse",
    ),
    ("profile_avatar", "ProfileAvatarResponse | null"),
    (
        "profile_topic_preferences",
        "ProfileTopicPreferencesResponse",
    ),
    (
        "published_course_exam_results",
        "PublishedCourseExamResultsResponse",
    ),
    ("qualification_history", "QualificationHistoryResponse"),
    ("qualification_review", "QualificationReviewResponse"),
    ("read_chat_archive", "ReadChatArchiveResponse"),
    (
        "reassign_organisation_contact",
        "ReassignOrganisationContactResponse",
    ),
    ("recommended_jobs", "Array<RecommendedJobsItem>"),
    (
        "record_customer_invoice_payment",
        "CustomerInvoiceMutationResponse",
    ),
    (
        "record_customer_invoice_refund",
        "CustomerInvoiceMutationResponse",
    ),
    (
        "register_customer_credit_note",
        "CustomerInvoiceMutationResponse",
    ),
    (
        "register_customer_invoice",
        "CustomerInvoiceMutationResponse",
    ),
    ("register_executed_contract", "string"),
    (
        "remove_company_participant",
        "RemoveCompanyParticipantResponse",
    ),
    ("remove_course_exam_pdf", "null"),
    ("replace_job_lecturer", "ManualAssignJobResponse"),
    (
        "replacement_assignments",
        "Array<ReplacementAssignmentsItem>",
    ),
    (
        "replacement_marketplace",
        "Array<ReplacementMarketplaceItem>",
    ),
    (
        "report_assignment_sick_day",
        "ReportAssignmentSickDayResponse",
    ),
    (
        "request_assignment_withdrawal",
        "RequestAssignmentWithdrawalResponse",
    ),
    (
        "request_company_participant_link",
        "RequestCompanyParticipantLinkResponse",
    ),
    ("request_invoice_review", "string"),
    ("resolve_invoice_review_request", "null"),
    ("respond_job_substitution", "ManualAssignJobResponse"),
    (
        "reverse_customer_invoice_credit_note",
        "CustomerInvoiceMutationResponse",
    ),
    (
        "reverse_customer_invoice_payment",
        "CustomerInvoiceMutationResponse",
    ),
    (
        "reverse_customer_invoice_refund",
        "CustomerInvoiceMutationResponse",
    ),
    ("person_contact", "PersonContactResponse"),
    ("profile_courses", "Array<ProfileCourseItemResponse>"),
];

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "PersonContactResponse")]
struct PersonContactResponse {
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "ProfileCourseItemResponse")]
struct ProfileCourseItemResponse {
    course_run_id: String,
    title: String,
    time_zone: String,
    starts_at: String,
    ends_at: String,
    state: String,
    can_open: bool,
    topic_ids: Vec<String>,
}

pub(super) fn entries(cfg: &Config) -> Result<Vec<DeclEntry>, String> {
    Ok(vec![
        DeclEntry::of::<PersonContactResponse>(cfg)?,
        DeclEntry::of::<ProfileCourseItemResponse>(cfg)?,
        DeclEntry::of::<InvoiceBrowserInputsEntry>(cfg)?,
        DeclEntry::of::<InvoiceBrowserInputsProfile>(cfg)?,
        DeclEntry::of::<InvoiceBrowserInputsItem>(cfg)?,
        DeclEntry::of::<InvoiceSeriesContractOption>(cfg)?,
        DeclEntry::of::<InvoiceExceptionActive>(cfg)?,
        DeclEntry::of::<InvoiceExceptionOptionsResponse>(cfg)?,
        DeclEntry::of::<InvoiceRecordItem>(cfg)?,
        DeclEntry::of::<InvoiceHistoryNextCursor>(cfg)?,
        DeclEntry::of::<InvoiceHistoryResponse>(cfg)?,
        DeclEntry::of::<InvoiceHistoryOverviewTotal>(cfg)?,
        DeclEntry::of::<InvoiceHistoryOverviewMonth>(cfg)?,
        DeclEntry::of::<InvoiceHistoryOverviewResponse>(cfg)?,
        DeclEntry::of::<InvoicePaymentsItem>(cfg)?,
        DeclEntry::of::<InvoiceReviewCasesItem>(cfg)?,
        DeclEntry::of::<InvoiceSeriesCreditItem>(cfg)?,
        DeclEntry::of::<InvoiceSeriesRepaymentItem>(cfg)?,
        DeclEntry::of::<InvoiceSeriesCorrectionOptions>(cfg)?,
        DeclEntry::of::<InvoiceSeriesCorrectionEntry>(cfg)?,
        DeclEntry::of::<InvoiceSeriesCorrectionsResponse>(cfg)?,
        DeclEntry::of::<InvoiceSeriesRecordItem>(cfg)?,
        DeclEntry::of::<InvoiceSeriesOptionsResponse>(cfg)?,
        DeclEntry::of::<CustomerInvoiceMutationResponse>(cfg)?,
        DeclEntry::of::<MyInvoiceExceptionsItem>(cfg)?,
        DeclEntry::of::<MyInvoiceReviewCandidatesItem>(cfg)?,
        DeclEntry::of::<IssueAccountApiTokenMetadata>(cfg)?,
        DeclEntry::of::<IssueAccountApiTokenResponse>(cfg)?,
        DeclEntry::of::<IssueCompanyIntegrationKeyResponse>(cfg)?,
        DeclEntry::of::<JobBoardItem>(cfg)?,
        DeclEntry::of::<JobBoardPageLecturer>(cfg)?,
        DeclEntry::of::<JobBoardPageItem>(cfg)?,
        DeclEntry::of::<JobBoardPageResponse>(cfg)?,
        DeclEntry::of::<JobDispatchContact>(cfg)?,
        DeclEntry::of::<JobBriefingResponse>(cfg)?,
        DeclEntry::of::<JobBuildingBlockReferenceResponse>(cfg)?,
        DeclEntry::of::<JobCommissionReportItem>(cfg)?,
        DeclEntry::of::<JobDeliveryLocation>(cfg)?,
        DeclEntry::of::<JobDeliverySummary>(cfg)?,
        DeclEntry::of::<JobSessionWindow>(cfg)?,
        DeclEntry::of::<JobRenderedSession>(cfg)?,
        DeclEntry::of::<JobRequirementTopic>(cfg)?,
        DeclEntry::of::<JobDetailResponse>(cfg)?,
        DeclEntry::of::<JobDiscoveryItem>(cfg)?,
        DeclEntry::of::<JobDiscoveryNextCursor>(cfg)?,
        DeclEntry::of::<JobDiscoveryEchoFilters>(cfg)?,
        DeclEntry::of::<JobDiscoveryResponse>(cfg)?,
        DeclEntry::of::<JobDashboardAcceptedFee>(cfg)?,
        DeclEntry::of::<JobDashboardNextAssignmentJob>(cfg)?,
        DeclEntry::of::<JobDashboardNextAssignment>(cfg)?,
        DeclEntry::of::<JobDashboardManagement>(cfg)?,
        DeclEntry::of::<JobDashboardResponse>(cfg)?,
        DeclEntry::of::<JobDirectEditCompensationCap>(cfg)?,
        DeclEntry::of::<JobDirectEditFields>(cfg)?,
        DeclEntry::of::<JobDirectEditSnapshotResponse>(cfg)?,
        DeclEntry::of::<JobDispatchClassOption>(cfg)?,
        DeclEntry::of::<JobDispatchOptionsResponse>(cfg)?,
        DeclEntry::of::<JobLifecycleSession>(cfg)?,
        DeclEntry::of::<JobLifecycleEvent>(cfg)?,
        DeclEntry::of::<JobLifecycleClaim>(cfg)?,
        DeclEntry::of::<JobLifecycleResponse>(cfg)?,
        DeclEntry::of::<JobMatchingRequirementsResponse>(cfg)?,
        DeclEntry::of::<JobOfferItem>(cfg)?,
        DeclEntry::of::<JobPickerItem>(cfg)?,
        DeclEntry::of::<JobPickerNextCursor>(cfg)?,
        DeclEntry::of::<JobPickerResponse>(cfg)?,
        DeclEntry::of::<JobPublicationInvitee>(cfg)?,
        DeclEntry::of::<JobPublicationPlanResponse>(cfg)?,
        DeclEntry::of::<JobPublicationCandidatesItem>(cfg)?,
        DeclEntry::of::<JobRelatedNavigationRoom>(cfg)?,
        DeclEntry::of::<JobRelatedNavigationResponse>(cfg)?,
        DeclEntry::of::<JobCandidateQuote>(cfg)?,
        DeclEntry::of::<JobReplacementCandidatesItem>(cfg)?,
        DeclEntry::of::<ManualAssignmentCandidatesItem>(cfg)?,
        DeclEntry::of::<JobSourceMetadataResponse>(cfg)?,
        DeclEntry::of::<JobSubstitutionQuote>(cfg)?,
        DeclEntry::of::<JobSubstitutionItem>(cfg)?,
        DeclEntry::of::<JobWaitlistResponse>(cfg)?,
        DeclEntry::of::<MyJobWaitlistItem>(cfg)?,
        DeclEntry::of::<ManualAssignJobResponse>(cfg)?,
        DeclEntry::of::<MyAssignmentFeesItem>(cfg)?,
        DeclEntry::of::<MyJobAllocationSession>(cfg)?,
        DeclEntry::of::<MyJobAllocationResponse>(cfg)?,
        DeclEntry::of::<OwnLecturerMatchingPreferencesResponse>(cfg)?,
        DeclEntry::of::<RecommendedJobsItem>(cfg)?,
        DeclEntry::of::<ReplacementAssignmentsItem>(cfg)?,
        DeclEntry::of::<ReplacementMarketplaceQuote>(cfg)?,
        DeclEntry::of::<ReplacementMarketplaceItem>(cfg)?,
        DeclEntry::of::<ReportAssignmentSickDayResponse>(cfg)?,
        DeclEntry::of::<RequestAssignmentWithdrawalResponse>(cfg)?,
        DeclEntry::of::<KnowledgeAccessResponse>(cfg)?,
        DeclEntry::of::<KnowledgeCategoriesItem>(cfg)?,
        DeclEntry::of::<LearningAnalyticsOrganisation>(cfg)?,
        DeclEntry::of::<LearningAnalyticsAccessResponse>(cfg)?,
        DeclEntry::of::<LearningAnalyticsTotals>(cfg)?,
        DeclEntry::of::<LearningAnalyticsMonth>(cfg)?,
        DeclEntry::of::<LearningAnalyticsCourse>(cfg)?,
        DeclEntry::of::<LearningAnalyticsAssessmentCourse>(cfg)?,
        DeclEntry::of::<LearningAnalyticsAssessment>(cfg)?,
        DeclEntry::of::<LearningAnalyticsReportResponse>(cfg)?,
        DeclEntry::of::<LearningProgramClassProgressItem>(cfg)?,
        DeclEntry::of::<LearningProgramGradeItem>(cfg)?,
        DeclEntry::of::<LearningProgramGradeReportResponse>(cfg)?,
        DeclEntry::of::<LearningProgramCohortGradesRow>(cfg)?,
        DeclEntry::of::<LearningProgramCohortGradesResponse>(cfg)?,
        DeclEntry::of::<LearningProgramsSummary>(cfg)?,
        DeclEntry::of::<LearningProgramsNamedOption>(cfg)?,
        DeclEntry::of::<LearningProgramsCourseOption>(cfg)?,
        DeclEntry::of::<LearningProgramsCandidateOption>(cfg)?,
        DeclEntry::of::<LearningProgramStep>(cfg)?,
        DeclEntry::of::<LearningProgramPathRule>(cfg)?,
        DeclEntry::of::<LearningProgramPrerequisiteException>(cfg)?,
        DeclEntry::of::<LearningProgramPrerequisiteItem>(cfg)?,
        DeclEntry::of::<LearningProgramStepPrerequisites>(cfg)?,
        DeclEntry::of::<LearningProgramProgressStep>(cfg)?,
        DeclEntry::of::<LearningProgramProgress>(cfg)?,
        DeclEntry::of::<LearningProgramPlacement>(cfg)?,
        DeclEntry::of::<LearningProgramRosterItem>(cfg)?,
        DeclEntry::of::<LearningProgramsDetail>(cfg)?,
        DeclEntry::of::<LearningProgramsResponse>(cfg)?,
        DeclEntry::of::<LecturerCompensationResponse>(cfg)?,
        DeclEntry::of::<LecturerExpenseActionResponse>(cfg)?,
        DeclEntry::of::<LecturerExpenseInvoicesItem>(cfg)?,
        DeclEntry::of::<LecturerExpenseOptionSession>(cfg)?,
        DeclEntry::of::<LecturerExpenseOptionsItem>(cfg)?,
        DeclEntry::of::<LecturerExpenseReportItem>(cfg)?,
        DeclEntry::of::<LecturerExpenseReportTotal>(cfg)?,
        DeclEntry::of::<LecturerExpenseReportResponse>(cfg)?,
        DeclEntry::of::<LecturerReviewsItem>(cfg)?,
        DeclEntry::of::<ChatArchiveSummaryItem>(cfg)?,
        DeclEntry::of::<ListChatArchivesResponse>(cfg)?,
        DeclEntry::of::<ReadChatArchiveReaction>(cfg)?,
        DeclEntry::of::<ReadChatArchiveAttachment>(cfg)?,
        DeclEntry::of::<ReadChatArchiveMessage>(cfg)?,
        DeclEntry::of::<ReadChatArchiveResponse>(cfg)?,
        DeclEntry::of::<ListTrainingBlockImportsItem>(cfg)?,
        DeclEntry::of::<ListTrainingBlockOffersItem>(cfg)?,
        DeclEntry::of::<PreviewTrainingBlockImportBlock>(cfg)?,
        DeclEntry::of::<PreviewTrainingBlockImportScheduleChange>(cfg)?,
        DeclEntry::of::<PreviewTrainingBlockImportResponse>(cfg)?,
        DeclEntry::of::<LtiDeepLinkReviewLineItem>(cfg)?,
        DeclEntry::of::<LtiDeepLinkReviewResponse>(cfg)?,
        DeclEntry::of::<MailDeliveryFailuresItem>(cfg)?,
        DeclEntry::of::<ManageAnnouncementRevision>(cfg)?,
        DeclEntry::of::<ManageAnnouncementResponse>(cfg)?,
        DeclEntry::of::<ManageGlobalEventResponse>(cfg)?,
        DeclEntry::of::<ManageTimesheetResponse>(cfg)?,
        DeclEntry::of::<ManagedProfileResponse>(cfg)?,
        DeclEntry::of::<ManagedProfileDetailsResponse>(cfg)?,
        DeclEntry::of::<OwnProfileDetailsResponse>(cfg)?,
        DeclEntry::of::<PersonProfileTopic>(cfg)?,
        DeclEntry::of::<PersonProfileCv>(cfg)?,
        DeclEntry::of::<PersonProfileCertificate>(cfg)?,
        DeclEntry::of::<PersonProfileResponse>(cfg)?,
        DeclEntry::of::<PeopleDirectoryReadiness>(cfg)?,
        DeclEntry::of::<PeopleDirectoryItem>(cfg)?,
        DeclEntry::of::<PersonRatingReceivedItem>(cfg)?,
        DeclEntry::of::<PersonRatingResponse>(cfg)?,
        DeclEntry::of::<ProfileAvatarResponse>(cfg)?,
        DeclEntry::of::<ProfileTopicPreferencesResponse>(cfg)?,
        DeclEntry::of::<QualificationPageCursor>(cfg)?,
        DeclEntry::of::<OwnQualificationCertificateItem>(cfg)?,
        DeclEntry::of::<OwnQualificationCertificatesResponse>(cfg)?,
        DeclEntry::of::<QualificationHistoryItem>(cfg)?,
        DeclEntry::of::<QualificationHistoryResponse>(cfg)?,
        DeclEntry::of::<QualificationReviewEvidence>(cfg)?,
        DeclEntry::of::<QualificationReviewResponse>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportSelfDeclared>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportEvidence>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportAttestation>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportEntry>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportData>(cfg)?,
        DeclEntry::of::<OwnQualificationPassportResponse>(cfg)?,
        DeclEntry::of::<MyAvailabilityItem>(cfg)?,
        DeclEntry::of::<MyCalendarSubscriptionsItem>(cfg)?,
        DeclEntry::of::<PersonalCalendarWindowPersonalItem>(cfg)?,
        DeclEntry::of::<PersonalCalendarWindowJobClaims>(cfg)?,
        DeclEntry::of::<PersonalCalendarWindowAssignmentItem>(cfg)?,
        DeclEntry::of::<PersonalCalendarWindowItem>(cfg)?,
        DeclEntry::of::<PersonalCalendarWindowResponse>(cfg)?,
        DeclEntry::of::<MyCourseWorkspacesFullItem>(cfg)?,
        DeclEntry::of::<MyCourseWorkspacesCardItem>(cfg)?,
        DeclEntry::of::<MyCourseWorkspacesCursor>(cfg)?,
        DeclEntry::of::<MyCourseWorkspacesPageResponse>(cfg)?,
        DeclEntry::of::<MyFavouritesItem>(cfg)?,
        DeclEntry::of::<MyFavouritesOrganisation>(cfg)?,
        DeclEntry::of::<MyFavouritesResponse>(cfg)?,
        DeclEntry::of::<MyPushDevicesItem>(cfg)?,
        DeclEntry::of::<MyPushDevicesResponse>(cfg)?,
        DeclEntry::of::<NotificationChannelPreferencesEmail>(cfg)?,
        DeclEntry::of::<NotificationChannelPreferencesPush>(cfg)?,
        DeclEntry::of::<NotificationChannelPreferencesChannels>(cfg)?,
        DeclEntry::of::<NotificationChannelPreferencesResponse>(cfg)?,
        DeclEntry::of::<NotificationInboxItem>(cfg)?,
        DeclEntry::of::<NotificationInboxResponse>(cfg)?,
        DeclEntry::of::<NotificationPreferencesResponse>(cfg)?,
        DeclEntry::of::<MyCompanyParticipantInvitationsItem>(cfg)?,
        DeclEntry::of::<RemoveCompanyParticipantResponse>(cfg)?,
        DeclEntry::of::<RequestCompanyParticipantLinkResponse>(cfg)?,
        DeclEntry::of::<OrganisationContractDownloadResponse>(cfg)?,
        DeclEntry::of::<OrganisationContractsItem>(cfg)?,
        DeclEntry::of::<OrganisationContractsResponse>(cfg)?,
        DeclEntry::of::<OrganisationDirectoryCompanyItem>(cfg)?,
        DeclEntry::of::<OrganisationDirectoryContactItem>(cfg)?,
        DeclEntry::of::<OrganisationDirectoryMembershipItem>(cfg)?,
        DeclEntry::of::<OrganisationDirectoryIntakeItem>(cfg)?,
        DeclEntry::of::<PlanCourseSeriesConflict>(cfg)?,
        DeclEntry::of::<PlanCourseSeriesResponse>(cfg)?,
        DeclEntry::of::<PlatformJsonPlanResultItem>(cfg)?,
        DeclEntry::of::<PlatformJsonPlanResponse>(cfg)?,
        DeclEntry::of::<PlatformJsonTargetsItem>(cfg)?,
        DeclEntry::of::<PlatformJsonTargetsResponse>(cfg)?,
        DeclEntry::of::<PlatformLmsSettingsResponse>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewInstallation>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewStorageKind>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewStorageStatus>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewStorage>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewEntities>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewMailQueue>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewAudit>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewRuntimeGuidance>(cfg)?,
        DeclEntry::of::<PlatformSystemOverviewResponse>(cfg)?,
        DeclEntry::of::<PreviewCourseDeletionBlocker>(cfg)?,
        DeclEntry::of::<PreviewCourseDeletionReferenceLinks>(cfg)?,
        DeclEntry::of::<PreviewCourseDeletionsItem>(cfg)?,
        DeclEntry::of::<PublishedCourseExamResultsItem>(cfg)?,
        DeclEntry::of::<PublishedCourseExamResultsResponse>(cfg)?,
        DeclEntry::of::<ReassignOrganisationContactResponse>(cfg)?,
    ])
}
