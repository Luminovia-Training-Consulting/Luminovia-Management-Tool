use crate::commands::distinct;
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

use super::column;
fn source(table: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", table), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            column("p", "id")
                .equals(("a", "actor_id"))
                .and(column("p", "active")),
        )
        .take()
}
fn audit(fields: &[&'static str], gate: Expr) -> SelectStatement {
    Query::select()
        .columns(fields.iter().copied())
        .from(("public", "audit_events"))
        .and_where(gate)
        .take()
}
fn evidence_audit() -> SelectStatement {
    let details = column("audit_events", "details");
    let action = column("audit_events", "action");
    let encoded = Func::cust("jsonb_build_object")
        .arg("version_id")
        .arg(column("a", "version_id"));
    let expense = column("a", "kind")
        .eq("expense")
        .and(action.clone().eq("expense.receipt_downloaded"))
        .and(details.clone().eq(encoded));
    let others = [
        ("certificate", "qualification.evidence_downloaded"),
        ("contract", "contract.review_downloaded"),
        ("organisation_contract", "organisation.contract_downloaded"),
    ]
    .map(|(kind, action)| Expr::tuple([Expr::val(kind), Expr::val(action)]));
    let download = details
        .eq(Expr::val("{}").cast_as("jsonb"))
        .and(Expr::tuple([column("a", "kind"), action]).is_in(others));
    let gate = source("file_worker_evidence")
        .and_where(column("a", "route").eq("record_evidence_download"))
        .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
        .and_where(column("audit_events", "resource_id").equals(("a", "attachment_id")))
        .and_where(expense.or(download))
        .take();
    audit(
        &["actor_id", "action", "resource_id", "details"],
        Expr::exists(gate),
    )
}
fn file_audit() -> SelectStatement {
    let digest = Func::cust("nullif")
        .arg(column("a", "digest"))
        .arg("")
        .into();
    let gate = source("file_worker_request")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            column("d", "id")
                .equals(("a", "document_id"))
                .and(column("d", "deleted_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "document_id")
                .equals(("d", "id"))
                .and(column("v", "id").equals(("a", "version_id")))
                .and(column("v", "status").eq("clean")),
        )
        .and_where(column("a", "route").eq("record_document_download"))
        .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
        .and_where(column("audit_events", "resource_id").equals(("d", "id")))
        .and_where(distinct(column("v", "sha256"), digest).not())
        .and_where(
            column("d", "scope")
                .is_in(["personal", "job_before", "job_after"])
                .and(column("d", "kind").is_in(["material", "invoice", "participant_submission"]))
                .not(),
        )
        .take();
    audit(
        &["actor_id", "action", "resource_id"],
        Expr::col("action")
            .eq("document.downloaded")
            .and(Expr::exists(gate)),
    )
}
fn source_audit() -> SelectStatement {
    let claim = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "c")
        .and_where(column("c", "job_id").equals(("j", "id")))
        .and_where(column("c", "lecturer_id").equals(("p", "id")))
        .and_where(column("c", "status").eq("confirmed"))
        .take();
    let manage = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "rp",
            column("rp", "role").equals(("u", "role")),
        )
        .and_where(column("u", "user_id").equals(("p", "id")))
        .and_where(column("rp", "permission").eq("jobs.manage"))
        .take();
    let gate = source("file_worker_request")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            column("j", "id").equals(("a", "document_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            column("r", "id").equals(("j", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            column("t", "id").equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "building_block_sources"),
            "s",
            column("s", "building_block_id")
                .equals(("t", "building_block_id"))
                .and(column("s", "id").equals(("a", "attachment_id"))),
        )
        .and_where(column("a", "route").eq("record_job_source_download"))
        .and_where(column("audit_events", "actor_id").equals(("a", "actor_id")))
        .and_where(column("audit_events", "resource_id").equals(("j", "id")))
        .and_where(
            column("audit_events", "details").eq(Func::cust("jsonb_build_object")
                .arg("source_id")
                .arg(column("s", "id"))),
        )
        .and_where(Expr::exists(claim).or(Expr::exists(manage)))
        .take();
    audit(
        &["actor_id", "action", "resource_id", "details"],
        Expr::col("action")
            .eq("job.source_downloaded")
            .and(Expr::exists(gate)),
    )
}
fn admin_audit() -> SelectStatement {
    let actor = Query::select()
        .column("id")
        .from(("private", "file_worker_audit_profile"))
        .take();
    let resource = Query::select()
        .column("document_id")
        .from(("private", "file_worker_request"))
        .and_where(Expr::col("route").eq("record_admin_file_download"))
        .take();
    Query::select()
        .columns(["actor_id", "action", "resource_id"])
        .from(("private", "administration_activity"))
        .and_where(Expr::col("action").eq("document.file_downloaded"))
        .and_where(Expr::col("actor_id").in_subquery(actor))
        .and_where(Expr::col("resource_id").in_subquery(resource))
        .take()
}
pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
    vec![
        ("evidence_audit", evidence_audit(), "insert"),
        ("file_audit", file_audit(), "insert"),
        ("source_audit", source_audit(), "insert"),
        ("admin_audit", admin_audit(), "insert"),
    ]
}
