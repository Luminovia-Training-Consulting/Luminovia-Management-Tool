//! Identity, actor, room scope, and management projections for chat topics.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_chat_topic_staff() -> SelectStatement {
    let role = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).is_in([
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
        ]))
        .take();
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::exists(role))
        .take()
}

pub(super) fn topics_actor() -> SelectStatement {
    let staff = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_chat_topic_staff"))
        .and_where(Expr::col("id").equals(("i", "id")))
        .take();
    let manager = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("courses.manage"))
        .take();
    let internal = Query::select()
        .expr(Expr::val(1))
        .from(("private", "installation_identity"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column(("i", "id"))
        .expr_as(Expr::exists(staff), "staff")
        .expr_as(Expr::exists(manager), "manager")
        .from_as(("private", "reader_identity"), "i")
        .and_where(Expr::col(("i", "operational")))
        .and_where(Expr::exists(internal))
        .take()
}

pub(super) fn topics_rooms() -> SelectStatement {
    let actor = Query::select()
        .expr(Expr::val(1))
        .from(("private", "topics_actor"))
        .take();
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "kind"),
            ("r", "owner_id"),
            ("r", "invitation_only"),
            ("r", "course_run_id"),
        ])
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .and_where(Expr::col(("r", "kind")).is_in([
            "topic",
            "participant_course",
            "lecturer_course",
        ]))
        .and_where(Expr::exists(actor))
        .take()
}

pub(super) fn reader_chat_topic_managed() -> SelectStatement {
    Query::select()
        .column(("r", sea_query::Asterisk))
        .from_as(("private", "topics_rooms"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "topics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("r", "owner_id"))
                .equals(("a", "id"))
                .or(Expr::col(("r", "kind"))
                    .is_in(["participant_course", "lecturer_course"])
                    .and(Expr::col(("a", "manager")))),
        )
        .take()
}
