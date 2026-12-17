//! Read-only facts shared by the direct finance repositories.
use super::Projection;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
#[path = "access/book.rs"]
mod book;
#[path = "access/commission.rs"]
mod commission;
#[path = "access/company.rs"]
mod company;
#[path = "access/earning.rs"]
mod earning;
#[path = "access/staff.rs"]
mod staff;

fn permission(name: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(name))
            .take(),
    )
}
fn manage() -> Expr {
    permission("finance.manage")
}
fn gross() -> Expr {
    permission("finance.gross.read")
}

fn assignment(claim: Expr) -> SelectStatement {
    Query::select()
        .expr(1)
        .from(("public", "assignment_sessions"))
        .and_where(Expr::col("claim_id").eq(claim))
        .take()
}

#[path = "access/forecast.rs"]
mod forecast;

pub(super) const GATE: &str = "dashboard_reader";

// Build once from the validated installation logins, before any consumer.
pub(super) fn install_gate(
    out: &mut impl std::io::Write,
    login: &str,
    writer: Option<&str>,
) -> std::io::Result<()> {
    let rows = authorized(login, writer);
    writeln!(
        out,
        "create or replace view private.{GATE} with (security_barrier=true) as
{rows};
revoke all on private.{GATE} from public, anon, service_role, authenticated;
grant select on private.{GATE} to authenticated;"
    )
}

fn authorized(login: &str, writer: Option<&str>) -> String {
    use sea_query::PostgresQueryBuilder;
    let identity = |value: &str| Expr::val(value.to_owned()).cast_as("name");
    let session = Expr::custom_keyword("SESSION_USER");
    let gate = match writer {
        Some(writer) => session.is_in([identity(login), identity(writer)]),
        None => session.eq(identity(login)),
    };
    Query::select()
        .expr_as(gate, "authorized")
        .to_string(PostgresQueryBuilder)
}

#[path = "access/memberships.rs"]
mod memberships;
room_registry!(MEMBERSHIPS, {
    "reader_roles" => memberships::roles,
    "reader_grants" => memberships::grants,
    "dashboard_memberships" => memberships::organisations,
    "reader_lms_clients" => memberships::clients,
});

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "dashboard_company_inputs",
        company::dashboard_company_inputs()
    ),
    built_view!("book_invoices", book::book_invoices()),
    built_view!("book_items", book::book_items()),
    built_view!("book_receipts", book::book_receipts()),
    built_view!(
        "invoice_payment_recorders",
        book::invoice_payment_recorders()
    ),
    built_view!("earning_base", earning::earning_base()),
    built_view!("earning_versions", earning::earning_versions()),
    built_view!("earning_terms", earning::earning_terms()),
    built_view!("earning_reviews", earning::earning_reviews()),
    built_view!("earning_session_inputs", earning::earning_session_inputs()),
    built_view!("earning_plan_inputs", earning::earning_plan_inputs()),
    built_view!("commission_base", commission::commission_base()),
    built_view!("commission_versions", commission::commission_versions()),
    built_view!("commission_terms", commission::commission_terms()),
    built_view!("commission_prices", commission::commission_prices()),
    built_view!(
        "commission_slot_inputs",
        commission::commission_slot_inputs()
    ),
    built_view!("forecast_confirmed", forecast::confirmed()),
    built_view!("forecast_active_sessions", forecast::sessions()),
    built_view!("forecast_base_v2", forecast::base()),
    built_view!("forecast_payment_inputs", forecast::payments()),
    built_view!("forecast_offer_inputs_v2", forecast::offers()),
    built_view!("forecast_positions", forecast::positions()),
    built_view!("forecast_schedule", forecast::schedule()),
    built_view!("forecast_request_inputs", forecast::requests()),
    built_view!("staff_finance_reader", staff::reader()),
    built_view!("staff_finance_subjects", staff::subjects()),
    built_view!("staff_finance_sessions", staff::sessions()),
    built_view!("forecast_versions_v2", forecast::versions()),
    built_view!("forecast_terms", forecast::terms()),
    built_view!("staff_finance_base_v2", staff::base()),
    built_view!("staff_platform_versions", staff::versions()),
    built_view!("staff_platform_terms", staff::terms()),
    built_view!("staff_finance_repayments", staff::repayments()),
];
