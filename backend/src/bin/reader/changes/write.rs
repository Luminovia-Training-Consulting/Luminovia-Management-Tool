use crate::commands::{Commands, member, path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let claim = setting_uuid("luminovia.amend_claim");
    let permission = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "change_actor"))
            .take(),
    )
    .and(path().is_in([
        "/rpc/save_assignment_change",
        "/rpc/assignment_change_action",
        "/rpc/submit_company_assignment_change",
        "/rpc/decide_company_assignment_change",
    ]));
    let company = Expr::col("id")
        .in_subquery(
            Query::select()
                .column("customer_id")
                .from(("private", "change_claims"))
                .and_where(Expr::col("id").eq(claim.clone()))
                .take(),
        )
        .and(Expr::col("archived_at").is_null());
    let claims = Expr::col("id")
        .eq(claim.clone())
        .and(member("id", "change_claims", "id"));
    let other = member("lecturer_id", "amend_claims", "lecturer_id")
        .and(member("claim_id", "amend_claims", "id").not())
        .and(Expr::col("released_at").is_null());
    let requests = Expr::col("requester_id")
        .eq(uid())
        .and(Expr::col("company_review_patch").is_null())
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "amend_claims"), "c")
                .and_where(
                    Expr::col(("c", "id")).equals(("assignment_change_requests", "claim_id")),
                )
                .and_where(
                    Expr::col(("c", "lecturer_id"))
                        .equals(("assignment_change_requests", "lecturer_id")),
                )
                .take(),
        ));
    let definitions = [
        (
            "profile",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "company",
            "id",
            "public.organisations",
            company,
            "select,update(id)",
        ),
        (
            "claims",
            "id,job_id,lecturer_id",
            "public.job_claims",
            claims,
            "select,update(id)",
        ),
        (
            "agreements",
            "id,parent_contract_id,version,effective_from,expires_at,status,revoked_at",
            "public.contracts",
            member("user_id", "amend_claims", "lecturer_id"),
            "select",
        ),
        (
            "other",
            "starts_at,ends_at",
            "public.assignment_sessions",
            other,
            "select",
        ),
        (
            "calendar",
            "starts_at,ends_at",
            "public.personal_events",
            member("user_id", "amend_claims", "lecturer_id"),
            "select",
        ),
        (
            "blocked",
            "starts_at,ends_at",
            "public.lecturer_availability",
            member("user_id", "amend_claims", "lecturer_id")
                .and(Expr::col("kind").eq("unavailable")),
            "select",
        ),
        (
            "requests",
            "id,claim_id,requester_id,lecturer_id,reason,status,version,original,proposed,source_hash,manager_approved_by,manager_approved_at,lecturer_approved_at,created_at,updated_at,applied_at,requested_by_customer,shared_schedule_group_id,shared_schedule_offer_hash,requires_coordination,staff_direct,company_review_patch,company_review_organisation_id,company_review_price",
            "private.assignment_change_requests",
            requests,
            "select,insert(claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash,requested_by_customer,requires_coordination),update(reason,proposed,requires_coordination,version,updated_at)",
        ),
        (
            "events",
            "change_id,actor_id,action,previous_version,snapshot",
            "private.assignment_change_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").eq("saved"))
                .and(member("change_id", "amend_requests", "id")),
            "insert",
        ),
        (
            "operations",
            "actor_id,request_id,payload,result",
            "private.assignment_change_operations",
            Expr::col("actor_id").eq(uid()),
            "select,insert",
        ),
    ];
    c.install_built("amend_", permission, &definitions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_change_writes_keep_routes_and_correlated_request_gates() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for route in [
            "/rpc/save_assignment_change",
            "/rpc/assignment_change_action",
            "/rpc/submit_company_assignment_change",
            "/rpc/decide_company_assignment_change",
        ] {
            assert!(sql.contains(route));
        }
        assert!(sql.contains("luminovia.amend_claim"));
        assert!(sql.contains("amend_claims"));
        assert!(sql.contains("company_review_patch"));
        assert!(sql.contains("assignment_change_requests"));
        assert!(sql.contains("assignment_change_events"));
        assert!(sql.contains("update(reason,proposed,requires_coordination,version,updated_at)"));
    }
}
