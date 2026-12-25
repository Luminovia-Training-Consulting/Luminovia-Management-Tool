//! Only the selected own claim may originate an emergency offer. The service
//! pins the replacement ID within the transaction.
use super::{
    Projection,
    commands::{Commands, path, scalar_field, setting, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("emergency_origin", origin()),
    built_view!("emergency_positions", positions()),
];

fn origin() -> SelectStatement {
    let linked = |schema: &'static str, table: &'static str| {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .take()
    };
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("j", "course_run_id"),
            ("j", "time_zone"),
            ("j", "rate_unit"),
            ("c", "amount"),
            ("c", "total_amount"),
        ])
        .columns(
            [
                "gross_amount",
                "gross_total_amount",
                "pricing_mode",
                "lecturer_net_amount",
                "lecturer_net_total_amount",
                "regular_percent",
                "platform_percent",
            ]
            .map(|k| ("o", k)),
        )
        .expr_as(Expr::col(("l", "gross_total_amount")), "ledger")
        .expr_as(
            Expr::exists(
                linked("public", "invoice_items")
                    .and_where(Expr::col(("x", "active")))
                    .take(),
            ),
            "personal",
        )
        .expr_as(
            Expr::exists(linked("private", "accounting_customer_items")),
            "billed",
        )
        .expr_as(
            Expr::exists(
                linked("private", "invoice_series_approvals")
                    .and_where(Expr::col(("x", "revoked_at")).is_null())
                    .take(),
            ),
            "reserved",
        )
        .from_as(("private", "release_target"), "a")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "job_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .and_where(path().eq("/rpc/report_assignment_sick_day"))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .take()
}

fn positions() -> SelectStatement {
    Query::select()
        .column(("c", "id"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("private", "emergency_origin"),
            "o",
            Expr::col(("o", "job_id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "emergency_origin"))
            .take(),
    );
    let source = |column: &'static str, field: &'static str| {
        Expr::col(column).eq(scalar_field("emergency_origin", field))
    };
    let replacement = |field: &'static str| {
        Expr::col(field)
            .cast_as("text")
            .eq(setting("luminovia.sick_job"))
    };
    let offer = replacement("id")
        .and(Expr::col("created_by").is_null())
        .and(Expr::col("urgent_reopened_at").is_not_null())
        .and(Expr::col("status").eq("published"))
        .and(Expr::col("capacity").eq(1));
    c.install_built("sick_",access,&[
("course","id","public.course_runs",source("id","course_run_id").and(Expr::col("archived_at").is_null()),"select,update(id)"),
("slots","id,claim_id,starts_at,ends_at,released_at","public.assignment_sessions",source("claim_id","id"),"select,update(released_at)"),
("days","job_id,source_claim_id,teaching_date,released_count,released_gross","private.emergency_assignment_days",source("source_claim_id","id"),"select,insert"),
("source","id,title,description,customer_name,delivery_type,location,time_zone,requires_contract,company_internal,course_run_id,capacity,status","public.jobs",source("id","job_id"),"select,update(capacity,status)"),
("claim","id,currency,rate_unit,terms","public.job_claims",source("id","id"),"select"),
("session_source","job_id,course_session_id,starts_at,ends_at","public.job_sessions",source("job_id","job_id"),"select"),
("topics","job_id,topic_id","public.job_requirements",source("job_id","job_id"),"select"),
("pricing","job_id,organisation_id,currency,pricing_mode,regular_percent,senior_percent,policy_version","private.job_commission_offers",source("job_id","job_id"),"select"),
("new","id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,capacity,capacity_basis,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by,urgent_reopened_at,company_internal","public.jobs",offer,"insert"),
("times","job_id,course_session_id,starts_at,ends_at","public.job_sessions",replacement("job_id"),"insert"),
("needs","job_id,topic_id","public.job_requirements",replacement("job_id"),"insert"),
("offer","job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version","private.job_commission_offers",replacement("job_id"),"insert"),
])
}

#[test]
fn illness_origin_requires_own_claim_and_tracks_billing_separately() {
    let sql = origin().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "'/rpc/report_assignment_sick_day'",
        r#""c"."lecturer_id" = (SELECT auth.uid())"#,
        "invoice_items",
        "accounting_customer_items",
        "invoice_series_approvals",
        "revoked_at",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
