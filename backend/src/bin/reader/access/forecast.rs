//! Read-only inputs for the Rust forecast. The finance-only exception for
//! older claims must never grant course access or invoice eligibility.
use crate::commands::scalar_field;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
    extension::postgres::PgBinOper,
};

fn permission(name: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(name))
            .take(),
    )
}
fn manager() -> Expr {
    scalar_field("dashboard_reader", "authorized").and(permission("finance.manage"))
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

// A released assignment still counts as history. Only jobs with planned
// sessions and no assignment history can use their original schedule.
fn unscheduled() -> Expr {
    let planned = Query::select()
        .expr(1)
        .from(("public", "job_sessions"))
        .and_where(Expr::col("job_id").equals(("c", "job_id")))
        .take();
    let removed = Query::select()
        .expr(1)
        .from(("public", "claim_events"))
        .and_where(Expr::col("claim_id").equals(("c", "id")))
        .and_where(Expr::col("event_type").is_in([
            "cancelled",
            "substituted_out",
            "emergency_day_released",
        ]))
        .take();
    let emergency = Query::select()
        .expr(1)
        .from(("private", "emergency_assignment_days"))
        .and_where(Expr::col("source_claim_id").equals(("c", "id")))
        .take();
    Expr::col(("j", "status"))
        .is_in(["published", "filled"])
        .and(Expr::exists(planned))
        .and(Expr::exists(assignment(Expr::col(("c", "id")))).not())
        .and(Expr::exists(removed).not())
        .and(Expr::exists(emergency).not())
}

fn claims() -> SelectStatement {
    let active = assignment(Expr::col(("c", "id")))
        .and_where(Expr::col("released_at").is_null())
        .take();
    Query::select()
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .column(("c", "job_id"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::exists(active).or(unscheduled()))
        .and_where(manager())
        .take()
}

// Keep the schedule anchor independent of the pricing tables.
pub(super) fn confirmed() -> SelectStatement {
    claims().column(("j", "company_internal")).take()
}

pub(super) fn sessions() -> SelectStatement {
    let slots = || {
        Query::select()
            .columns([
                ("f", "claim_id"),
                ("f", "job_id"),
                ("f", "company_internal"),
                ("s", "starts_at"),
            ])
            .from_as(("private", "forecast_confirmed"), "f")
            .take()
    };
    let planned = slots()
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("f", "job_id")),
        )
        .and_where(Expr::exists(assignment(Expr::col(("f", "claim_id")))).not())
        .take();
    slots()
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("f", "claim_id")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .union(UnionType::All, planned)
        .take()
}

fn fee() -> Expr {
    Expr::col(("i", "calculation"))
        .binary(PgBinOper::GetJsonField, "fee")
        .binary(PgBinOper::CastJsonField, "total")
}

pub(super) fn base() -> SelectStatement {
    claims()
        .columns([
            ("j", "course_run_id"),
            ("j", "company_internal"),
            ("c", "currency"),
            ("c", "total_amount"),
            ("l", "gross_total_amount"),
        ])
        .expr_as(
            Expr::case(gross(), Expr::col(("i", "amount"))),
            "internal_amount",
        )
        .expr_as(fee(), "internal_fee")
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id"))
                .equals(("c", "id"))
                .and(gross()),
        )
        .join_as(
            LeftJoin,
            ("private", "internal_course_revenue"),
            "i",
            Expr::col(("i", "job_id"))
                .equals(("c", "job_id"))
                .and(Expr::col(("j", "company_internal"))),
        )
        .take()
}

pub(super) fn payments() -> SelectStatement {
    Query::select()
        .columns(["paid_at", "currency", "amount"])
        .from(("public", "payment_records"))
        .and_where(Expr::col("voided_at").is_null())
        .and_where(manager())
        .take()
}

pub(super) fn offers() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "capacity"),
            ("j", "currency"),
            ("j", "rate_unit"),
            ("j", "total_amount"),
            ("j", "time_zone"),
            ("j", "claim_deadline"),
            ("f", "pricing_mode"),
        ])
        .expr_as(Expr::col(("f", "gross_amount")), "offer_rate")
        .expr_as(Expr::col(("f", "gross_total_amount")), "offer_total")
        .expr_as(Expr::col(("f", "platform_share_fixed_total")), "fixed")
        .expr_as(Expr::col(("f", "platform_share_per_teaching_day")), "daily")
        .columns([
            ("f", "platform_percent_override"),
            ("f", "regular_percent"),
            ("j", "company_internal"),
            ("f", "senior_percent"),
        ])
        .expr_as(Expr::col(("i", "amount")), "internal_amount")
        .expr_as(fee(), "internal_fee")
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_commission_offers"),
            "f",
            Expr::col(("f", "job_id")).equals(("j", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "internal_course_revenue"),
            "i",
            Expr::col(("i", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("j", "company_internal")))
                .and(gross()),
        )
        .and_where(Expr::col(("j", "status")).eq("published"))
        .and_where(manager())
        .take()
}

pub(super) fn positions() -> SelectStatement {
    Query::select()
        .column("job_id")
        .from(("public", "job_claims"))
        .and_where(Expr::col("status").eq("confirmed"))
        .and_where(manager())
        .take()
}
pub(super) fn schedule() -> SelectStatement {
    Query::select()
        .columns(["job_id", "starts_at", "ends_at"])
        .from(("public", "job_sessions"))
        .and_where(manager())
        .take()
}
pub(super) fn requests() -> SelectStatement {
    let payload = || Expr::col("payload");
    Query::select()
        .expr_as(
            payload().binary(PgBinOper::CastJsonField, "currency"),
            "currency",
        )
        .expr_as(
            payload().binary(PgBinOper::CastJsonField, "gross_total_amount"),
            "amount",
        )
        .expr_as(
            payload().binary(PgBinOper::GetJsonField, "sessions"),
            "sessions",
        )
        .from(("private", "client_course_requests"))
        .and_where(Expr::col("job_id").is_null())
        .and_where(Expr::col("status").eq("submitted"))
        .and_where(manager())
        .and_where(gross())
        .take()
}
fn amendments(join: sea_query::JoinType) -> SelectStatement {
    Query::select()
        .column(("f", "claim_id"))
        .from_as(("private", "forecast_confirmed"), "f")
        .join_as(
            join,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("f", "claim_id")),
        )
        .take()
}
pub(super) fn versions() -> SelectStatement {
    amendments(LeftJoin)
        .columns([("f", "company_internal"), ("m", "version")])
        .take()
}
pub(super) fn terms() -> SelectStatement {
    amendments(InnerJoin)
        .column(("m", "version"))
        .expr_as(
            Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
            "revised_total",
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn schedule_is_independent_of_pricing() {
        let anchor = confirmed().to_string(PostgresQueryBuilder);
        assert!(!anchor.contains("revenue"));
        for gate in [
            "cancelled",
            "substituted_out",
            "emergency_day_released",
            "emergency_assignment_days",
            "finance.manage",
            "dashboard_reader",
        ] {
            assert!(anchor.contains(gate));
        }
    }
    #[test]
    fn direct_sources_check_finance_permissions() {
        for query in [
            payments(),
            offers(),
            positions(),
            schedule(),
            requests(),
            base(),
        ] {
            let sql = query.to_string(PostgresQueryBuilder);
            assert!(sql.contains("dashboard_reader") && sql.contains("finance.manage"));
        }
        for query in [base(), offers(), requests()] {
            assert!(
                query
                    .to_string(PostgresQueryBuilder)
                    .contains("finance.gross.read")
            );
        }
    }
}
