//! Owned claim financial and interval projections for discovery.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType,
    extension::postgres::PgBinOper,
};

pub(super) fn discovery_busy() -> SelectStatement {
    Query::select()
        .columns(["starts_at", "ends_at"])
        .from(("public", "personal_events"))
        .and_where(Expr::col("user_id").eq(crate::commands::uid()))
        .union(
            UnionType::All,
            Query::select()
                .columns(["starts_at", "ends_at"])
                .from(("public", "lecturer_availability"))
                .and_where(Expr::col("user_id").eq(crate::commands::uid()))
                .and_where(Expr::col("kind").eq("unavailable"))
                .take(),
        )
        .union(
            UnionType::All,
            Query::select()
                .columns(["starts_at", "ends_at"])
                .from(("public", "assignment_sessions"))
                .and_where(Expr::col("lecturer_id").eq(crate::commands::uid()))
                .and_where(Expr::col("released_at").is_null())
                .take(),
        )
        .take()
}
pub(super) fn discovery_match() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .column(("r", "teaching_language"))
        .expr_as(Expr::col(("p", "teaching_languages")), "languages")
        .expr_as(Expr::col(("m", "teaching_languages")), "required")
        .expr_as(
            Expr::col(("m", "qualification_topics")).cast_as("text[]"),
            "qualifications",
        )
        .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "lecturer_takeover_exemptions"), "x")
                    .and_where(Expr::col(("x", "lecturer_id")).eq(crate::commands::uid()))
                    .take(),
            ),
            "exempt",
        )
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "p",
            Expr::col(("p", "user_id")).eq(crate::commands::uid()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_matching_requirements"),
            "m",
            Expr::col(("m", "job_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .take()
}
pub(super) fn discovery_case_history() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "claim_id"),
            ("e", "event_type"),
            ("e", "created_at"),
            ("c", "job_id"),
            ("j", "title"),
            ("j", "time_zone"),
        ])
        .from_as(("public", "claim_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(crate::commands::path().eq("/rpc/assignment_case_rows"))
        .and_where(
            Expr::col(("a", "manager"))
                .or(Expr::col(("a", "teacher"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id"))))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_visible_jobs"), "v")
                        .and_where(Expr::col(("v", "id")).equals(("j", "id")))
                        .take(),
                ))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_customer_jobs"), "x")
                        .and_where(Expr::col(("x", "id")).equals(("j", "id")))
                        .take(),
                ))
                .and(Expr::col(("e", "event_type")).is_in([
                    "cancelled",
                    "substituted_out",
                    "emergency_day_released",
                ])),
        )
        .take()
}
pub(super) fn discovery_owned_index() -> SelectStatement {
    let actor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .and_where(Expr::col("teacher").or(Expr::col("manager")))
            .take(),
    );
    Query::select()
        .columns([("c", "id"), ("c", "job_id")])
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(actor)
        .take()
}
pub(super) fn discovery_owned_amounts() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("j", "company_internal"),
            ("j", "title"),
            ("c", "total_amount"),
            ("c", "currency"),
        ])
        .expr_as(
            Func::coalesce([
                super::revisions::internal_fee(),
                Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
            ]),
            "revised",
        )
        .expr_as(
            Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "currency"),
            "revised_currency",
        )
        .column(("am", "version"))
        .from_as(("private", "discovery_owned_index"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "internal_course_revenue"),
            "r",
            super::revisions::internal_revenue_scope(),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "am",
            Expr::col(("am", "claim_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn discovery_owned_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "claim_id"),
        ])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discovery_owned_index"),
            "a",
            Expr::col(("a", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}
