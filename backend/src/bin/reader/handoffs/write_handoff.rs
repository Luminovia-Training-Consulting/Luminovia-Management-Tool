use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let close_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "release_target"))
            .take(),
    );
    let notice_target = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "handoff_close_pending"), "x")
        .and_where(Expr::col(("x", "id")).equals(("notifications", "resource_id")))
        .and_where(Expr::col(("x", "target_user_id")).equals(("notifications", "user_id")))
        .take();
    let market_paths = [
        "/rpc/respond_job_substitution",
        "/rpc/report_assignment_sick_day",
    ];
    let market_ids = Query::select()
        .column("id")
        .from(("private", "handoff_close_market"))
        .take();
    c.install_built(
        "handoff_close_",
        close_gate,
        &[
            (
                "pending",
                "id,status,resolved_at,target_user_id",
                "private.job_substitutions",
                Expr::col("original_claim_id").eq(target_key("id")),
                "select,update(status,resolved_at)",
            ),
            (
                "notice",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                Expr::col("kind")
                    .eq("substitution_closed")
                    .and(Expr::exists(notice_target)),
                "select,insert(user_id,kind,resource_id)",
            ),
            (
                "market",
                "id,status,version",
                "private.replacement_offers",
                Expr::col("original_claim_id")
                    .eq(target_key("id"))
                    .and(path().is_in(market_paths)),
                "select,update(status,version)",
            ),
            (
                "events",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("replacement.superseded_by_directed_handover"))
                    .and(Expr::col("resource_id").in_subquery(market_ids)),
                "insert",
            ),
        ],
    )?;

    let handoff_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .take(),
    )
    .and(path().is_in([
        "/rpc/request_replacement",
        "/rpc/claim_replacement",
        "/rpc/propose_job_substitution",
        "/rpc/respond_job_substitution",
    ]));
    let offer_visible = Expr::col("proposed_by")
        .eq(uid())
        .or(Expr::col("target_user_id").eq(uid()))
        .or(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "release_claims_v2"), "c")
                .and_where(
                    Expr::col(("c", "id")).equals(("job_substitutions", "original_claim_id")),
                )
                .take(),
        ))
        .or(scalar_field("market_actor", "manager"));
    let notice_party = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "handoff_parties"), "p")
        .and_where(Expr::col(("p", "id")).equals(("notifications", "resource_id")))
        .and_where(Expr::col(("notifications", "user_id")).is_in([
            Expr::col(("p", "target_user_id")),
            Expr::col(("p", "proposed_by")),
            Expr::col(("p", "lecturer_id")),
        ]))
        .take();
    c.install_built("handoff_write_", handoff_gate, &[
        ("people", "id,active", "public.profiles", Expr::val(true), "select,update(id)"),
        ("offers", "id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,status,expires_at,accepted_claim_id,accept_request_id,resolved_at", "private.job_substitutions", offer_visible, "select,update(status,resolved_at,accepted_claim_id,accept_request_id)"),
        ("new", "id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,expires_at", "private.job_substitutions", Expr::col("proposed_by").eq(uid()).and(Expr::col("original_claim_id").eq(target_key("id"))).and(Expr::col("job_id").eq(target_key("job_id"))), "insert,select(id)"),
        ("jobs", "id", "public.jobs", member("id", "handoff_parties", "job_id").or(Expr::col("id").eq(target_key("job_id"))), "select,update(id)"),
        ("claims", "id,status,lecturer_id,job_id", "public.job_claims", member("id", "handoff_parties", "original_claim_id").or(Expr::col("id").eq(target_key("id"))).or(Expr::col("lecturer_id").eq(uid())), "select,update(id)"),
        ("notices", "user_id,kind,resource_id,id,created_at", "public.notifications", Expr::col("kind").is_in(["substitution_proposed", "substitution_closed"]).and(Expr::exists(notice_party)), "select,insert(user_id,kind,resource_id)"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in(["assignment.substitution_proposed", "assignment.substitution_accepted", "assignment.substitution_decline", "assignment.substitution_withdraw"])), "insert"),
        ("waiting", "user_id,job_id", "private.job_waitlist", Expr::col("user_id").eq(uid()).and(Expr::col("job_id").eq(target_key("job_id"))), "select,delete"),
    ])?;
    Ok(())
}

fn target_key(field: &'static str) -> Expr {
    scalar_field("release_target", field)
}
