//! Company proposals must match the scoped claim, its customer and lecturer.
use super::commands::{Commands, member, path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};

fn submitted() -> Expr {
    let matched = Query::select()
        .expr(1)
        .from_as(("private", "change_claims"), "c")
        .and_where(Expr::col(("c", "id")).equals(("assignment_change_requests", "claim_id")))
        .and_where(Expr::col(("c", "customer_id")).equals((
            "assignment_change_requests",
            "company_review_organisation_id",
        )))
        .and_where(
            Expr::col(("c", "lecturer_id")).equals(("assignment_change_requests", "lecturer_id")),
        )
        .take();
    Expr::col("requester_id")
        .eq(uid())
        .and(Expr::col("requested_by_customer"))
        .and(Expr::col("company_review_patch").is_not_null())
        .and(Expr::col("status").eq("submitted"))
        .and(Expr::exists(matched))
}
fn reviewers() -> Expr {
    let eligible = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("profiles", "id")))
        .and_where(Expr::col(("u", "role")).is_in(["owner", "admin", "management"]))
        .and_where(Expr::col(("r", "permission")).eq("jobs.manage"))
        .take();
    Expr::col("active").and(Expr::exists(eligible))
}
fn review() -> Expr {
    let authorised = Query::select()
        .expr(Expr::col("manager").and(Expr::col("owner").or(Expr::col("correction"))))
        .from(("private", "change_actor"))
        .take();
    Expr::col("company_review_patch")
        .is_not_null()
        .and(Expr::SubQuery(None, Box::new(authorised.into())))
        .and(Expr::col("id").eq(setting_uuid("luminovia.proposal_id")))
}
fn event(key: &'static str, submission: &'static str, decisions: [&'static str; 2]) -> Expr {
    let submitted = Expr::col("action")
        .eq(submission)
        .and(member(key, "proposal_submitted", "id"));
    let decided = Expr::col("action")
        .is_in(decisions)
        .and(member(key, "proposal_review", "id"));
    Expr::col("actor_id").eq(uid()).and(submitted.or(decided))
}
fn client() -> Expr {
    let requester = Query::select()
        .expr(1)
        .from_as(("private", "proposal_review"), "x")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("x", "requester_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(
            Expr::col(("x", "company_review_organisation_id"))
                .equals(("client_organisation_memberships", "organisation_id")),
        )
        .and_where(Expr::col(("p", "id")).equals(("client_organisation_memberships", "user_id")))
        .take();
    Expr::col("removed_at")
        .is_null()
        .and(Expr::exists(requester))
}
fn notification() -> Expr {
    let reviewer = member("resource_id", "proposal_submitted", "id").and(member(
        "user_id",
        "proposal_reviewers",
        "id",
    ));
    let customer = member("resource_id", "proposal_review", "id").and(member(
        "user_id",
        "proposal_client",
        "user_id",
    ));
    Expr::col("kind")
        .eq("assignment_change")
        .and(reviewer.or(customer))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "change_actor"))
            .and_where(Expr::col("manager"))
            .and_where(Expr::col("owner").or(Expr::col("correction")))
            .take(),
    )
    .and(path().eq("/rpc/decide_company_assignment_change"));
    let definitions = [
        (
            "submitted",
            "id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,requested_by_customer,company_review_patch,company_review_organisation_id,company_review_price",
            "private.assignment_change_requests",
            submitted(),
            "select,insert",
        ),
        ("reviewers", "id", "public.profiles", reviewers(), "select"),
        (
            "review",
            "id,claim_id,requester_id,company_review_organisation_id,company_review_patch,source_hash,reason,status,manager_approved_by,manager_approved_at,applied_at,updated_at,version",
            "private.assignment_change_requests",
            review(),
            "select,update(status,manager_approved_by,manager_approved_at,applied_at,updated_at,version)",
        ),
        (
            "events",
            "change_id,actor_id,action,note,previous_version,snapshot",
            "private.assignment_change_events",
            event("change_id", "submitted", ["approved", "rejected"]),
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            event(
                "resource_id",
                "assignment.change.company_submitted",
                [
                    "assignment.change.company_approve",
                    "assignment.change.company_reject",
                ],
            ),
            "insert",
        ),
        (
            "client",
            "user_id",
            "public.client_organisation_memberships",
            client(),
            "select",
        ),
        (
            "notifications",
            "user_id,kind,resource_id,read_at,created_at,id",
            "public.notifications",
            notification(),
            "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
        ),
    ];
    c.install_built("proposal_", gate, &definitions)
}

#[test]
fn company_proposal_must_match_all_three_scope_keys() {
    use sea_query::{PostgresQueryBuilder, QueryBuilder};
    let mut guard = String::new();
    PostgresQueryBuilder.prepare_expr(&submitted(), &mut guard);
    for key in ["claim_id", "company_review_organisation_id", "lecturer_id"] {
        assert!(
            guard.contains(&format!(r#""assignment_change_requests"."{key}""#)),
            "{guard}"
        );
    }
    assert!(guard.contains("requested_by_customer"));
    assert!(guard.contains("auth.uid()"));
}
