//! Course and company labels attached to scoped messaging rooms.
use crate::commands::uid;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn in_view(id: Expr, view: &'static str) -> Expr {
    id.in_subquery(Query::select().column("id").from(("private", view)).take())
}

fn grant(permission: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(permission))
            .take(),
    )
}

pub(super) fn messaging_courses() -> SelectStatement {
    let manager = grant("courses.manage");
    let lms = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    let lecturer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let not_blocked = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_company_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    )
    .not();
    let confirmed_claim = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("a", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    let run_access = manager
        .or(lms)
        .or(lecturer.and(not_blocked).and(confirmed_claim));
    let run_id = Func::coalesce([
        Expr::col(("room", "course_run_id")),
        Expr::col(("j", "course_run_id")),
    ]);

    Query::select()
        .column(("room", "id"))
        .expr_as(Expr::col(("j", "id")), "job_id")
        .expr_as(Expr::col(("j", "title")), "job_title")
        .column(("customer", "customer_name"))
        .expr_as(Expr::col(("r", "id")), "run_id")
        .expr_as(Expr::col(("t", "title")), "course_title")
        .expr_as(Expr::col(("o", "id")), "company_id")
        .expr_as(Expr::col(("o", "name")), "company_name")
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "room",
            Expr::col(("room", "id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id"))
                .equals(("room", "job_id"))
                .and(in_view(Expr::col(("j", "id")), "reader_visible_jobs")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "customer",
            Expr::col(("customer", "id"))
                .equals(("j", "id"))
                .and(in_view(Expr::col(("j", "id")), "reader_customer_jobs")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).eq(run_id).and(run_access),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(in_view(Expr::col(("r", "id")), "reader_customer_runs")),
        )
        .and_where(Expr::col(("room", "kind")).is_in(["participant_course", "lecturer_course"]))
        .take()
}

pub(super) fn messaging_companies() -> SelectStatement {
    let elevated = grant("users.roles.manage");
    let dashboard = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "d")
            .and_where(Expr::col(("d", "organisation_id")).equals(("o", "id")))
            .take(),
    );
    Query::select()
        .column(("room", "id"))
        .expr_as(Expr::col(("o", "id")), "company_id")
        .column(("o", "name"))
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "room",
            Expr::col(("room", "id"))
                .equals(("s", "id"))
                .and(Expr::col(("room", "kind")).eq("dm")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("room", "id"))
                .and(Expr::col(("m", "removed_at")).is_null())
                .and(Expr::col(("m", "user_id")).ne(uid())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("client")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "client_organisation_memberships"),
            "c",
            Expr::col(("c", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("c", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("c", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(elevated.or(dashboard))
        .take()
}
