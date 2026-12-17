//! Only authorised staff can inspect the pinned job. Rust determines what
//! the current editor may disclose and change.
use super::{
    Projection,
    commands::{path, setting_uuid, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
#[path = "correction/write.rs"]
mod write;
pub(super) use write::commands;

const APPLY: &str = "/rpc/apply_job_direct_edit";
const DECIDE: &str = "/rpc/decide_company_assignment_change";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("correction_actor", actor()),
    built_view!("correction_source", source()),
    built_view!("correction_claim_index", claims()),
    built_view!("correction_versions", versions()),
    built_view!("correction_terms_v2", terms()),
    built_view!("correction_active_assignment_sessions", active_sessions()),
    built_view!(
        "correction_sessions",
        job_rows(
            "job_sessions",
            ["id", "starts_at", "ends_at", "course_session_id"]
        )
    ),
    built_view!(
        "correction_topics",
        job_rows("job_requirements", ["topic_id"])
    ),
];

fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn actor() -> SelectStatement {
    let has = |table: &'static str, condition: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(condition)
                .take(),
        )
    };
    Query::select()
        .columns([("a", "id"), ("p", "gross"), ("p", "price_own")])
        .expr_as(
            has(
                "reader_grants",
                Expr::col("permission").eq("finance.manage"),
            ),
            "finance",
        )
        .expr_as(
            has("reader_roles", Expr::col("role").eq("management")),
            "management",
        )
        .from_as(("private", "market_actor"), "a")
        .from_as(("private", "pricing_capabilities"), "p")
        .and_where(col("a", "manager"))
        .and_where(has(
            "reader_roles",
            Expr::col("role").is_in(["owner", "admin", "management"]),
        ))
        .and_where(path().is_in(["/rpc/job_direct_edit_snapshot", APPLY, DECIDE]))
        .take()
}

fn source() -> SelectStatement {
    let sibling = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "s")
        .and_where(col("s", "course_run_id").equals(("j", "course_run_id")))
        .and_where(col("s", "id").ne(col("j", "id")))
        .take();
    let history = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "h")
        .and_where(col("h", "job_id").equals(("j", "id")))
        .take();
    Query::select()
        .columns(
            [
                "id",
                "course_run_id",
                "status",
                "title",
                "description",
                "time_zone",
                "delivery_type",
                "location",
                "lifecycle_version",
                "terms_version",
                "terms",
                "requires_contract",
                "claim_deadline",
                "capacity",
                "company_internal",
            ]
            .map(|k| ("j", k)),
        )
        .expr_as(col("j", "created_by").equals(("a", "id")), "owned")
        .columns(["amount", "total_amount", "currency", "rate_unit"].map(|k| ("j", k)))
        .columns(["gross", "finance", "management", "price_own"].map(|k| ("a", k)))
        .expr_as(col("o", "job_id").is_not_null(), "commissioned")
        .columns(
            [
                "gross_amount",
                "gross_total_amount",
                "platform_percent_override",
                "platform_share_per_teaching_day",
            ]
            .map(|k| ("o", k)),
        )
        .expr_as(col("o", "training_components").is_not_null(), "structured")
        .expr_as(Expr::exists(sibling), "sibling")
        .expr_as(Expr::exists(history), "history")
        .from_as(("private", "correction_actor"), "a")
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            col("o", "job_id").equals(("j", "id")),
        )
        .and_where(col("j", "id").eq(setting_uuid("luminovia.edit_job")))
        .take()
}
fn job_rows<const N: usize>(table: &'static str, fields: [&'static str; N]) -> SelectStatement {
    Query::select()
        .columns(fields.map(|k| ("c", k)))
        .from_as(("private", "correction_source"), "j")
        .join_as(
            InnerJoin,
            ("public", table),
            "c",
            col("c", "job_id").equals(("j", "id")),
        )
        .take()
}
fn claims() -> SelectStatement {
    job_rows("job_claims", ["id", "lecturer_id"])
        .and_where(col("c", "status").eq("confirmed"))
        .take()
}
fn versions() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("m", "version")])
        .from_as(("private", "correction_claim_index"), "c")
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            col("m", "claim_id").equals(("c", "id")),
        )
        .take()
}
fn terms() -> SelectStatement {
    let related = |schema: &'static str, table: &'static str| {
        Query::select()
            .expr(1)
            .from_as((schema, table), "x")
            .and_where(col("x", "claim_id").equals(("c", "id")))
            .take()
    };
    let reserved = related("private", "invoice_series_approvals")
        .and_where(col("x", "revoked_at").is_null())
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "lecturer_id")])
        .expr_as(col("c", "lecturer_id").eq(uid()), "own")
        .columns(
            [
                "amount",
                "total_amount",
                "terms",
                "rate_unit",
                "currency",
                "contract_id",
            ]
            .map(|k| ("c", k)),
        )
        .expr_as(col("l", "claim_id").is_not_null(), "ledger")
        .columns([
            ("l", "gross_amount"),
            ("l", "gross_total_amount"),
            ("l", "organisation_id"),
        ])
        .expr_as(col("l", "currency"), "ledger_currency")
        .columns([("m", "accepted"), ("m", "version")])
        .expr_as(Expr::exists(related("public", "invoice_items")), "invoiced")
        .expr_as(
            Expr::exists(related("private", "invoice_review_requests")),
            "under_review",
        )
        .expr_as(
            Expr::exists(related("private", "accounting_customer_items")),
            "billed",
        )
        .expr_as(Expr::exists(reserved), "reserved")
        .from_as(("private", "correction_claim_index"), "scope")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "id").equals(("scope", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            col("l", "claim_id").equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            col("m", "claim_id").equals(("c", "id")),
        )
        .take()
}
fn active_sessions() -> SelectStatement {
    Query::select()
        .expr_as(col("c", "id"), "claim_id")
        .column(("s", "starts_at"))
        .from_as(("private", "correction_claim_index"), "c")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "claim_id").equals(("c", "id")),
        )
        .and_where(col("s", "released_at").is_null())
        .take()
}

#[test]
fn editor_snapshot_cannot_authorise_writes() {
    use crate::commands::Commands;
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("editor_fixture"))).unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    assert!(!ddl.contains("/rpc/job_direct_edit_snapshot"));
    for view in ddl.split("create or replace view ").skip(1) {
        for guard in ["correction_actor", APPLY, DECIDE] {
            assert!(view.contains(guard), "missing {guard} in {view}");
        }
    }
    assert!(ddl.contains("grant select,update(id) on private.correct_claims"));
    assert!(ddl.contains("grant insert on private.correct_ledger"));
}

#[test]
fn amendments_require_the_same_change_claim_and_teacher() {
    use crate::commands::Commands;
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("editor_fixture"))).unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let amendment = ddl
        .split_once("view private.correct_amendments ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    for (field, target) in [
        ("id", "change_id"),
        ("claim_id", "claim_id"),
        ("lecturer_id", "lecturer_id"),
    ] {
        assert!(
            amendment.contains(&format!(
                r#""d"."{field}" = "assignment_amendments"."{target}""#
            )),
            "{amendment}"
        );
    }
}
