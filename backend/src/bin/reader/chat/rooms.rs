use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_task_rooms() -> SelectStatement {
    let management = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("courses.manage"))
            .take(),
    );
    let client = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_lms_clients"), "x")
        .and_where(Expr::col(("x", "organisation_id")).equals(("c", "organisation_id")))
        .take();
    let teacher = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_chat_teachers"), "t")
        .and_where(Expr::col(("t", "id")).equals(("c", "id")))
        .and_where(Expr::col(("t", "user_id")).equals(("m", "user_id")))
        .take();
    let participant = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_runs"), "c")
            .and_where(Expr::col(("c", "id")).equals(("r", "course_run_id")))
            .and_where(
                management
                    .or(Expr::exists(client))
                    .or(Expr::exists(teacher)),
            )
            .take(),
    );
    let grant_jobs = |permission| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").eq(permission))
                .take(),
        )
    };
    let unblocked = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_unblocked_jobs"), "j")
        .and_where(Expr::col(("j", "id")).equals(("r", "job_id")))
        .take();
    let job_access = Expr::col(("r", "job_id"))
        .is_null()
        .or(grant_jobs("jobs.manage"))
        .or(Expr::exists(unblocked));
    let kind_access = Expr::case(
        Expr::col(("r", "kind")).eq("participant_course"),
        participant,
    )
    .finally(job_access);
    let general_role = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["owner", "admin", "lecturer", "senior_lecturer"]))
        .take();
    let managed_role = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    let dm_contact = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_chat_contacts"), "dm")
        .and_where(Expr::col(("dm", "room_id")).equals(("r", "id")))
        .take();
    Query::select()
        .expr(Expr::col(("r", "id")))
        .from_as(("public", "chat_rooms"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("m", "user_id")).eq(scalar(Query::select().expr(uid()).take())))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(scalar(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take(),
        ))
        .and_where(kind_access.into())
        .and_where(
            Expr::col(("r", "kind"))
                .ne("general")
                .or(Expr::exists(general_role)),
        )
        .and_where(
            Expr::col(("r", "kind"))
                .is_not_in(["topic", "lecturer_course"])
                .or(Expr::exists(managed_role)),
        )
        .and_where(
            Expr::col(("r", "kind"))
                .ne("dm")
                .or(Expr::exists(dm_contact)),
        )
        .take()
}

fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
