//! Course chat participation rules and eligible peer identities.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn reader_chat_runs(_source: super::Source) -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_premium_settings"),
            "p",
            Expr::col(("p", "organisation_id"))
                .equals(("o", "id"))
                .and(Expr::col(("p", "enabled")))
                .and(Expr::col(("p", "activation"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            Expr::col(("s", "singleton")).equals(("i", "singleton")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(
            Expr::col(("i", "edition"))
                .ne("internal")
                .or(Expr::col(("s", "enabled"))),
        )
        .take()
}

pub(super) fn reader_chat_teachers(source: super::Source) -> SelectStatement {
    let lecturer_role = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let blocked = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    );
    Query::select()
        .column(("r", "id"))
        .expr_as(Expr::col(("c", "lecturer_id")), "user_id")
        .from_as(source.table("reader_chat_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(lecturer_role)
        .and_where(blocked.not())
        .take()
}

pub(super) fn reader_chat_peers(source: super::Source) -> SelectStatement {
    let teacher = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_chat_teachers"), "t")
            .and_where(Expr::col(("t", "id")).equals(("r", "id")))
            .and_where(Expr::col(("t", "user_id")).equals(("p", "id")))
            .take(),
    );
    let participant_role = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("participant"))
            .take(),
    );
    let participant_membership = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_participant_memberships"), "c")
            .and_where(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("c", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("c", "status")).eq("active"))
            .take(),
    );
    let enrolment = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("room", "id")), "room_id")
        .column(("m", "user_id"))
        .from_as(("public", "chat_rooms"), "room")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("room", "id"))
                .and(Expr::col(("m", "removed_at")).is_null()),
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
            source.table("reader_chat_runs"),
            "r",
            Expr::col(("r", "id")).equals(("room", "course_run_id")),
        )
        .and_where(Expr::col(("room", "kind")).eq("participant_course"))
        .and_where(teacher.or(participant_role.and(participant_membership).and(enrolment)))
        .take()
}
