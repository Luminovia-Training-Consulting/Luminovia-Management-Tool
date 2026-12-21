use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn workspace() -> SelectStatement {
    workspace_from("learning_notice_workspace_facts")
}

pub(super) fn workspace_from(facts_view: &'static str) -> SelectStatement {
    let mut only_user = Query::select()
        .expr_as(Expr::col(("a", "only_user")), "user_id")
        .and_where(Expr::col(("a", "only_user")).is_not_null())
        .take();
    let learners = Query::select()
        .column(("e", "user_id"))
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col(("a", "learners")))
        .and_where(Expr::col(("e", "course_run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .take();
    let staff = Query::select()
        .column(("c", "lecturer_id"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("a", "staff")))
        .and_where(Expr::col(("j", "course_run_id")).equals(("a", "run_id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("c", "lecturer_id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .take();
    let duplicate_org = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "client_organisation_memberships"), "other")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "org",
            Expr::col(("org", "id"))
                .equals(("other", "organisation_id"))
                .and(Expr::col(("org", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("other", "user_id")).equals(("m", "user_id")))
        .and_where(Expr::col(("other", "removed_at")).is_null())
        .offset(1)
        .limit(1)
        .take();
    let clients = Query::select()
        .column(("m", "user_id"))
        .from_as(("public", "client_organisation_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("u", "role")).eq("client")),
        )
        .and_where(Expr::col(("a", "clients")))
        .and_where(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(
            Expr::col(("a", "internal"))
                .eq(false)
                .or(Expr::exists(duplicate_org).not()),
        )
        .take();
    let recipients = only_user
        .union(UnionType::Distinct, learners)
        .union(UnionType::Distinct, staff)
        .union(UnionType::Distinct, clients)
        .take();
    Query::select()
        .expr_as(Expr::col(("p", "id")), "user_id")
        .expr(Expr::col(("a", "kind")))
        .expr(Expr::col(("a", "resource_id")))
        .from_as(("private", facts_view), "a")
        .join_lateral(JoinType::InnerJoin, recipients, "x", Expr::val(true))
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("x", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(
            Expr::col(("p", "id"))
                .ne(Expr::col(("a", "actor")))
                .or(Expr::col(("a", "kind"))
                    .eq("course_completion_issued")
                    .and(Expr::col(("a", "internal")).eq(false))),
        )
        .take()
}
