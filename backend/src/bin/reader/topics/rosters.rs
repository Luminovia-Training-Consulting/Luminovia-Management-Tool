use super::{actor, path, selected_uuid, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn topics_candidates() -> SelectStatement {
    let staff = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_chat_topic_staff"), "s")
        .and_where(Expr::col(("s", "id")).equals(("p", "id")))
        .take();
    let participant = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).eq("participant"))
        .take();
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::exists(staff), "staff")
        .expr_as(Expr::exists(participant), "participant")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(selected_uuid(
            Expr::col(("p", "id")),
            "luminovia.topic_people",
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "topics_actor"))
                .and_where(Expr::col("staff").or(Expr::col("manager")))
                .take(),
        ))
        .take()
}
pub(super) fn topics_existing() -> SelectStatement {
    Query::select()
        .columns(["id", "course_run_id"])
        .from(("public", "chat_rooms"))
        .and_where(Expr::col("kind").eq("participant_course"))
        .and_where(Expr::col("course_run_id").eq(setting_uuid("luminovia.topic_run")))
        .and_where(actor("manager"))
        .take()
}
pub(super) fn topics_courses() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "course_run_id")])
        .from_as(("public", "jobs"), "j")
        .and_where(path().eq("/rpc/create_chat_group"))
        .and_where(actor("manager"))
        .take()
}
pub(super) fn topics_roster() -> SelectStatement {
    let mut learners = Query::select()
        .expr(Expr::col(("r", "id")))
        .expr(Expr::col(("e", "user_id")))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active")).eq(true)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::col(("r", "id")).eq(setting_uuid("luminovia.topic_run")))
        .and_where(actor("manager"))
        .take();
    let staff = Query::select()
        .expr(Expr::col(("j", "course_run_id")))
        .expr(Expr::col(("c", "lecturer_id")))
        .from_as(("public", "jobs"), "j")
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
            ("private", "reader_chat_topic_staff"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).eq(setting_uuid("luminovia.topic_run")))
        .and_where(actor("manager"))
        .take();
    learners.union(UnionType::Distinct, staff).take()
}
pub(super) fn topics_grants() -> SelectStatement {
    let mut learners = Query::select()
        .expr(Expr::col(("r", "id")))
        .expr(Expr::col(("e", "user_id")))
        .from_as(("private", "reader_chat_topic_managed"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "course_run_id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .and_where(Expr::col(("r", "kind")).eq("participant_course"))
        .take();
    let staff = Query::select()
        .expr(Expr::col(("r", "id")))
        .expr(Expr::col(("c", "lecturer_id")))
        .from_as(("private", "reader_chat_topic_managed"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .and_where(Expr::col(("r", "kind")).eq("participant_course"))
        .take();
    learners.union(UnionType::All, staff).take()
}
