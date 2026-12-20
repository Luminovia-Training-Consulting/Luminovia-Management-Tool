use super::scope::{offer_id as offer, teacher_id as teacher};
use crate::commands::{Definition, member, path, uid};
use sea_query::{Expr, ExprTrait};

pub(super) fn definitions() -> [Definition<Expr>; 7] {
    // Every command is gated by EXISTS(allocation_scope). Use the exact same
    // transaction-local UUID expressions as the scope projection for row pins.
    // Re-selecting each constant expands the entire actor and release plan
    // three times per claim, including in all downstream receipt checks.
    [
        (
            "profile",
            "id",
            "public.profiles",
            Expr::col("id").eq(teacher()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "jobs",
            "id,status,lifecycle_version,capacity",
            "public.jobs",
            Expr::col("id").eq(offer()),
            "select,update(capacity,status,lifecycle_version)",
        ),
        (
            "claims",
            "id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id",
            "public.job_claims",
            Expr::col("job_id")
                .eq(offer())
                .and(Expr::col("lecturer_id").eq(teacher())),
            "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)",
        ),
        (
            "slots",
            "claim_id,lecturer_id,starts_at,ends_at",
            "public.assignment_sessions",
            Expr::col("lecturer_id")
                .eq(teacher())
                .and(member("claim_id", "allocate_claims", "id")),
            "insert",
        ),
        (
            "overrides",
            "claim_id",
            "private.staff_assignment_requirement_overrides",
            path()
                .eq("/rpc/manual_assign_job_with_exception")
                .and(member("claim_id", "allocate_claims", "id")),
            "insert",
        ),
        (
            "ledger",
            "claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,training_snapshot",
            "private.claim_revenue_ledger",
            member("claim_id", "allocate_claims", "id")
                .and(Expr::col("job_id").eq(offer()))
                .and(Expr::col("lecturer_id").eq(teacher())),
            "insert",
        ),
        (
            "events",
            "claim_id,actor_id,event_type",
            "public.claim_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("event_type").eq("confirmed"))
                .and(member("claim_id", "allocate_claims", "id")),
            "insert",
        ),
    ]
}
