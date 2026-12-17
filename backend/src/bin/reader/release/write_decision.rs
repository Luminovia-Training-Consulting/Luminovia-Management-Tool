use crate::commands::{Commands, path, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let target = Query::select()
        .column("id")
        .from(("private", "decision_target"))
        .take();
    let decision_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "decision_target"))
            .take(),
    );
    let rejection_claims = Query::select()
        .column(("c", "id"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "decision_target"),
            "d",
            Expr::col(("d", "job_id"))
                .equals(("c", "job_id"))
                .and(Expr::col(("d", "lecturer_id")).equals(("c", "lecturer_id"))),
        )
        .take();
    let invoice_ids = Query::select()
        .column(("i", "id"))
        .from_as(("private", "decision_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "decision_target"),
            "d",
            Expr::col(("d", "id")).equals(("i", "claim_id")),
        )
        .take();
    let actions = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("result").in_subquery(target.clone()));
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("resource_id").in_subquery(target.clone()))
        .and(Expr::col("action").is_in([
            "company.lecturer_rejection_released",
            "company.lecturer_rejection_finance_review",
            "company.lecturer_accepted",
            "company.lecturer_rejected",
            "company.rejection_finance_resolved",
        ]));
    c.install_built("decision_write_", decision_gate, &[
        ("profiles", "id", "public.profiles", Expr::col("id").eq(uid()).and(Expr::col("active")), "select,update(id)"),
        ("items", "claim_id,decision,decided_by,decided_at", "private.company_lecturer_decisions", Expr::col("claim_id").in_subquery(target.clone()), "select,insert(claim_id,decision,decided_by),update(decision,decided_by,decided_at)"),
        ("rejections", "claim_id,rejection_released_at,rejection_released_by", "private.company_lecturer_decisions", path().eq("/rpc/release_company_rejection").and(Expr::col("decision").eq("rejected")).and(Expr::col("claim_id").in_subquery(rejection_claims)), "select,update(rejection_released_at,rejection_released_by)"),
        ("invoices", "id", "public.invoices", path().eq("/rpc/resolve_company_invoice_rejection").and(Expr::col("id").in_subquery(invoice_ids)), "select,update(id)"),
        ("reviews", "claim_id,reviewer_id,note", "private.company_rejection_finance_resolutions", path().eq("/rpc/resolve_company_invoice_rejection").and(Expr::col("claim_id").in_subquery(target.clone())), "select(claim_id),insert"),
        ("actions", "actor_id,request_id,payload,result", "private.job_lifecycle_requests", actions, "insert"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", audit, "insert"),
    ])?;

    let market = scalar(
        Query::select()
            .column("manager")
            .from(("private", "market_actor"))
            .take(),
    )
    .and(path().eq("/rpc/replace_job_lecturer"));
    let release_target = Query::select()
        .column("job_id")
        .from(("private", "release_target"))
        .take();
    let teacher = Query::select()
        .column("teacher")
        .from(("private", "allocation_scope"))
        .take();
    c.install_built(
        "handover_write_",
        market,
        &[
            (
                "blocks",
                "job_id,authorized_publication",
                "private.training_block_imports",
                Expr::col("job_id").eq(scalar(release_target)),
                "select,update(authorized_publication)",
            ),
            (
                "approvals",
                "job_id,lecturer_id,request_id,approved_by,reason",
                "private.training_block_assignment_approvals",
                Expr::col("job_id")
                    .eq(scalar(
                        Query::select()
                            .column("job_id")
                            .from(("private", "release_target"))
                            .take(),
                    ))
                    .and(Expr::col("lecturer_id").eq(scalar(teacher)))
                    .and(Expr::col("approved_by").eq(uid())),
                "insert",
            ),
        ],
    )?;
    Ok(())
}

fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
