//! The HTTP router and offline routine review share this inventory.
//! Specialised financial reads, editor commands and imports live outside
//! the generic POST request enum but still need a registered native handler.
use super::{
    EDITOR_ROUTES, EXCHANGE_ROUTES, FRAMEWORK_ROUTES, IMPORT_ROUTES, PRICING_ROUTES, PortalRequest,
    WORK_ROUTES,
};
use std::sync::OnceLock;
pub const FORECAST: &str = "/rest/v1/rpc/finance_forecast";
pub const PREP_CARDS: &str = "/rest/v1/rpc/course_card_readiness";
pub const PREP_OVERVIEW: &str = "/rest/v1/rpc/course_readiness_overview";
pub const PREP_NEXT: &str = "/rest/v1/rpc/dashboard_next_course_preparation";
pub const SAVE_DELIVERY: &str = "/rest/v1/rpc/save_training_delivery";
pub const SAVE_VENUE: &str = "/rest/v1/rpc/save_training_venue";
pub const DELIVERY: &str = "/rest/v1/rpc/training_delivery_view";
pub const OFFER_DELIVERY: &str = "/rest/v1/rpc/training_offer_delivery";
pub const TRAINING: &str = "/rest/v1/rpc/training_control_center";
pub const ASSIGNMENT_EXPORT: &str = "/rest/v1/rpc/assignment_finance_export";
pub const RECONCILE: &str = "/rest/v1/rpc/assignment_finance_reconciliation";
pub const COMPANY_SETTLEMENT: &str = "/rest/v1/rpc/accounting_company_settlement";
pub const EXCEPTIONS: &str = "/rest/v1/rpc/finance_pending_invoice_exceptions";
pub const LEARNING_ACCESS: &str = "/rest/v1/rpc/learning_analytics_access";
pub const ANALYTICS_ACCESS: &str = "/rest/v1/rpc/analytics_access";
pub const CUSTOMER_SETTLEMENT: &str = "/rest/v1/rpc/accounting_customer_settlement";
pub const CONTROL: &str = "/rest/v1/rpc/control_center";
pub const LEARNING_REPORT: &str = "/rest/v1/rpc/learning_analytics_report";
pub const ANALYTICS_REPORT: &str = "/rest/v1/rpc/analytics_report";
pub const STAFF_ACCOUNTS: &str = "/rest/v1/rpc/staff_lecturer_finance_accounts";
pub const STAFF_REPORT: &str = "/rest/v1/rpc/staff_lecturer_finance_report";
pub const STAFF_ASSIGNMENTS: &str = "/rest/v1/rpc/staff_lecturer_finance_assignments";
pub const COMMISSION_ROWS: &str = "/rest/v1/rpc/commission_report";
pub const EARNINGS_ROWS: &str = "/rest/v1/rpc/finance_earnings";
pub const COMMISSION: &str = "/rest/v1/rpc/commission_report_snapshot";
pub const JOB: &str = "/rest/v1/rpc/job_commission_report";
pub const EARNINGS: &str = "/rest/v1/rpc/finance_earnings_snapshot";
pub const EXPORT: &str = "/rest/v1/rpc/finance_earnings_export";
pub const TIMELINE: &str = "/rest/v1/rpc/invoice_payments";
pub const HISTORY: &str = "/rest/v1/rpc/invoice_history";
pub const RECORD: &str = "/rest/v1/rpc/invoice_record";
pub const RECORDS: &str = "/rest/v1/rpc/invoice_records";
pub fn fixed_routes() -> impl Iterator<Item = &'static &'static str> {
    READER_ROUTES
        .iter()
        .chain(WORK_ROUTES)
        .chain(PRICING_ROUTES)
        .chain(EXCHANGE_ROUTES)
        .chain(IMPORT_ROUTES)
        .chain(FRAMEWORK_ROUTES)
        .chain(EDITOR_ROUTES)
}
fn direct_routes() -> impl Iterator<Item = &'static &'static str> {
    fixed_routes().chain(PortalRequest::paths())
}
pub const READER_ROUTES: &[&str] = &[
    PREP_CARDS,
    PREP_OVERVIEW,
    PREP_NEXT,
    DELIVERY,
    OFFER_DELIVERY,
    SAVE_DELIVERY,
    SAVE_VENUE,
    TRAINING,
    ASSIGNMENT_EXPORT,
    RECONCILE,
    COMPANY_SETTLEMENT,
    EXCEPTIONS,
    LEARNING_ACCESS,
    ANALYTICS_ACCESS,
    CUSTOMER_SETTLEMENT,
    CONTROL,
    LEARNING_REPORT,
    ANALYTICS_REPORT,
    STAFF_ACCOUNTS,
    STAFF_REPORT,
    STAFF_ASSIGNMENTS,
    COMMISSION,
    COMMISSION_ROWS,
    EARNINGS_ROWS,
    JOB,
    EARNINGS,
    EXPORT,
    TIMELINE,
    HISTORY,
    RECORD,
    RECORDS,
];
pub const OVERVIEW: &str = "/rest/v1/rpc/invoice_history_overview";
pub const ROUTE: &str = "/rest/v1/rpc/dashboard_financial_summary";

pub fn all() -> &'static [&'static str] {
    static PATHS: OnceLock<Vec<&'static str>> = OnceLock::new();
    PATHS.get_or_init(|| {
        let mut paths = direct_routes()
            .copied()
            .chain([ROUTE, OVERVIEW, FORECAST])
            .collect::<Vec<_>>();
        paths.sort_unstable();
        assert!(
            paths.windows(2).all(|pair| pair[0] != pair[1]),
            "overlapping native RPC routes"
        );
        paths
    })
}

/// Exact cutover group for each public path. Versioned editor and import
/// calls must never enter the more general command group.
pub fn gateway(path: &str) -> Option<&'static str> {
    if let Some(label) = PortalRequest::gateway(path) {
        return Some(label);
    }
    if IMPORT_ROUTES.contains(&path) {
        return Some("rustInternalImport");
    }
    if PRICING_ROUTES.contains(&path) && path != "/rest/v1/rpc/training_assignment_compensation" {
        return Some("rustPricing");
    }
    if !fixed_routes().any(|&p| p == path) && !matches!(path, ROUTE | FORECAST | OVERVIEW) {
        return None;
    }
    Some(match path {
        "/rest/v1/rpc/save_course_template" | "/rest/v1/rpc/save_course_run" => "rustCourseEditor",
        SAVE_DELIVERY
        | SAVE_VENUE
        | "/rest/v1/rpc/review_organisation_contract"
        | "/rest/v1/rpc/register_executed_contract"
        | "/rest/v1/rpc/submit_course_review"
        | "/rest/v1/rpc/delete_course_review"
        | "/rest/v1/rpc/moderate_course_review"
        | "/rest/v1/rpc/save_course_evaluation"
        | "/rest/v1/rpc/set_contract_status"
        | "/rest/v1/rpc/acknowledge_contract"
        | "/rest/v1/rpc/request_invoice_review"
        | "/rest/v1/rpc/resolve_invoice_review_request"
        | "/rest/v1/rpc/set_company_lecturer"
        | "/rest/v1/rpc/set_company_lecturer_block" => "rustPricing",
        _ => "rustFinance",
    })
}
