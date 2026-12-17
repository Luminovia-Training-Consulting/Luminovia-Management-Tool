//! Offer access is scoped to the marketplace or an actor-owned receipt.
//! A receipt alone never establishes eligibility to take the assignment.
use super::{Projection, permission};
use crate::{
    commands::{path, uid},
    reader_scope::teaching_role,
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
    extension::postgres::PgFunc,
};

pub(crate) const REPLACEMENTS: &[Projection] = &[
    built_view!("notice_replacements", offers()),
    built_view!("notice_replacement_slots", slots()),
    built_view!("notice_busy", busy()),
    built_view!("notice_teacher", teacher()),
    built_view!("notice_agreements", agreements()),
];

fn job_member(view: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", view))
            .and_where(Expr::col("id").equals(("j", "id")))
            .take(),
    )
}
fn assigned() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "own")
            .and_where(Expr::col(("own", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("own", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("own", "status")).eq("confirmed"))
            .take(),
    )
}
fn rejected() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_decisions"), "d")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "orig",
                Expr::col(("orig", "id")).equals(("d", "claim_id")),
            )
            .and_where(Expr::col(("orig", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("orig", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("d", "decision")).eq("rejected"))
            .and_where(Expr::col(("d", "rejection_released_at")).is_null())
            .take(),
    )
}

fn receipt() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "notice_items"), "n")
            .and_where(Expr::col(("n", "resource_id")).equals(("o", "id")))
            .and_where(
                Expr::col(("n", "kind")).is_in(["replacement_available", "replacement_completed"]),
            )
            .take(),
    )
}

fn offers() -> SelectStatement {
    let involved = uid().is_in([
        Expr::col(("c", "lecturer_id")),
        Expr::col(("repl", "lecturer_id")),
    ]);
    let manager = permission("jobs.manage");
    let invited = Expr::col(("o", "mode"))
        .eq("open")
        .or(uid().eq(PgFunc::any(Expr::col(("o", "invited_user_ids")))));
    let candidate = Expr::col(("o", "status"))
        .eq("open")
        .and(invited.clone())
        .and(job_member("reader_teacher_jobs"));
    let market = path()
        .is_in(["/rpc/replacement_marketplace", "/rpc/claim_replacement"])
        .and(involved.clone().or(manager.clone()).or(candidate));
    let invoiced = Expr::exists(
        Query::select()
            .expr(1)
            .from(("public", "invoice_items"))
            .and_where(Expr::col("claim_id").equals(("c", "id")))
            .take(),
    );
    let emergency = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "emergency_assignment_days"))
            .and_where(Expr::col("source_claim_id").equals(("c", "id")))
            .take(),
    );
    Query::select()
        .columns([("o", "id"), ("j", "title"), ("o", "status")])
        .expr_as(Expr::col(("c", "status")), "assignment")
        .expr_as(Expr::col(("j", "status")), "job_status")
        .columns([("j", "lifecycle_version"), ("o", "job_version")])
        .expr_as(involved, "involved")
        .expr_as(manager, "manager")
        .expr_as(teaching_role(), "teacher")
        .expr_as(job_member("reader_unblocked_jobs"), "unblocked")
        .expr_as(invited, "invited")
        .expr_as(invoiced, "invoiced")
        .expr_as(assigned(), "assigned")
        .expr_as(emergency, "emergency")
        .expr_as(rejected(), "rejected")
        .from_as(("private", "replacement_offers"), "o")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("o", "original_claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "job_claims"),
            "repl",
            Expr::col(("repl", "id")).equals(("o", "replacement_claim_id")),
        )
        .and_where(market.or(receipt()))
        .take()
}

fn slots() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "notice_replacements"), "o")
        .join_as(
            InnerJoin,
            ("private", "replacement_offers"),
            "src",
            Expr::col(("src", "id")).equals(("o", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("src", "original_claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("c", "job_id")),
        )
        .take()
}

fn busy() -> SelectStatement {
    let own = |table: &'static str, column: &'static str| {
        Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("public", table))
            .and_where(Expr::col(column).eq(uid()))
            .take()
    };
    let unavailable = own("lecturer_availability", "user_id")
        .and_where(Expr::col("kind").eq("unavailable"))
        .take();
    own("assignment_sessions", "lecturer_id")
        .and_where(Expr::col("released_at").is_null())
        .union(UnionType::All, own("personal_events", "user_id"))
        .union(UnionType::All, unavailable)
        .take()
}

fn teacher() -> SelectStatement {
    let exemption = Query::select()
        .expr(1)
        .from(("private", "lecturer_takeover_exemptions"))
        .and_where(Expr::col("lecturer_id").eq(uid()))
        .take();
    let cv = Query::select()
        .expr(1)
        .from_as(("public", "documents"), "d")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "kind")).eq("cv"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .take();
    Query::select()
        .expr_as(Expr::exists(exemption), "exempt")
        .expr_as(Expr::exists(cv), "cv")
        .take()
}
fn agreements() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "version",
            "parent_contract_id",
            "effective_from",
            "expires_at",
            "status",
            "revoked_at",
        ])
        .from(("public", "contracts"))
        .and_where(Expr::col("user_id").eq(uid()))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn marketplace_and_receipt_paths_stay_distinct() {
        let sql = offers().to_string(PostgresQueryBuilder);
        for marker in [
            "replacement_marketplace",
            "claim_replacement",
            "reader_teacher_jobs",
            "jobs.manage",
            "notice_items",
            "replacement_available",
            "replacement_completed",
        ] {
            assert!(sql.contains(marker));
        }
    }
    #[test]
    fn busy_includes_unreleased_assignments_and_explicit_unavailability() {
        let sql = busy().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("UNION ALL").count(), 2);
        assert_eq!(sql.matches("auth.uid()").count(), 3);
        assert!(sql.contains("unavailable") && sql.contains("released_at"));
    }
}
