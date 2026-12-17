use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn project(query: &mut SelectStatement) {
    let rejected = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_lecturer_decisions"),
            "d",
            Expr::col(("d", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
        .and_where(Expr::col(("d", "decision")).eq("rejected"))
        .and_where(Expr::col(("d", "rejection_released_at")).is_null())
        .take();
    let blocked = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_lecturer_blocks"), "b")
        .and_where(Expr::col(("b", "lecturer_id")).equals(("a", "person")))
        .and_where(Expr::col(("b", "blocked")))
        .and_where(
            Expr::col(("b", "organisation_id"))
                .equals(("r", "organisation_id"))
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "job_commission_offers"), "o")
                        .and_where(Expr::col(("o", "job_id")).equals(("a", "job")))
                        .and_where(
                            Expr::col(("o", "organisation_id")).equals(("b", "organisation_id")),
                        )
                        .take(),
                ))
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "client_course_requests"), "q")
                        .join_as(
                            JoinType::InnerJoin,
                            "ancestry",
                            "x",
                            Expr::col(("x", "job")).equals(("q", "job_id")),
                        )
                        .and_where(
                            Expr::col(("q", "organisation_id")).equals(("b", "organisation_id")),
                        )
                        .take(),
                )),
        )
        .take();
    let accepted = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    let staffing = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_json_staffing_context"), "c")
        .and_where(
            Expr::col(("c", "transaction_id"))
                .eq(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")),
        )
        .and_where(Expr::col(("c", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
        .take();
    let roster = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_lecturers"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("l", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
        )
        .and_where(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
        .and_where(Expr::col(("l", "lecturer_id")).equals(("a", "person")))
        .take();
    let invited = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "job_publication_invitees"), "v")
        .and_where(Expr::col(("v", "job_id")).equals(("a", "job")))
        .and_where(Expr::col(("v", "lecturer_id")).equals(("a", "person")))
        .and_where(Expr::col(("v", "cancelled_at")).is_null())
        .take();

    query
        .expr_as(Expr::exists(rejected), "rejected")
        .expr_as(Expr::exists(blocked), "blocked")
        .expr_as(Expr::exists(accepted), "accepted")
        .expr_as(
            Expr::col(("r", "id"))
                .is_not_null()
                .and(Expr::col(("j", "company_internal"))),
            "internal_course",
        )
        .column(("r", "own_lecturers_only"))
        .expr_as(Expr::exists(staffing), "direct_staffing")
        .expr_as(Expr::exists(roster), "roster")
        .expr_as(Expr::col(("j", "status")).cast_as("text"), "status")
        .expr_as(Expr::col(("pub", "state")).cast_as("text"), "state")
        .expr_as(Expr::col(("pub", "audience")).cast_as("text"), "audience")
        .column(("pub", "selection_ends_at"))
        .expr_as(Expr::exists(invited), "invited");
}
