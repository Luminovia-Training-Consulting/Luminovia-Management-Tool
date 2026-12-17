//! Room identity and authorization envelope for personal chat archives.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

fn role_any(roles: [&'static str; 4]) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(roles))
            .take(),
    )
}

pub(super) fn archives_room() -> SelectStatement {
    let task_room = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_task_rooms"), "x")
            .and_where(Expr::col(("x", "id")).equals(("r", "id")))
            .take(),
    );
    let peer = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_peers"), "p")
            .and_where(Expr::col(("p", "room_id")).equals(("r", "id")))
            .and_where(Expr::col(("p", "user_id")).equals(("a", "id")))
            .take(),
    );
    let allowed_role = role_any(["owner", "admin", "management", "client"]);
    let protection = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_runs"), "run")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_chat_protection_settings"),
                "s",
                Expr::col(("s", "organisation_id")).is_null().or(Expr::col((
                    "s",
                    "organisation_id",
                ))
                .equals(("run", "organisation_id"))),
            )
            .and_where(Expr::col(("run", "id")).equals(("r", "course_run_id")))
            .and_where(Expr::col(("s", "enabled")))
            .take(),
    );
    let peer_name = Query::select()
        .column(("m", "display_name"))
        .from_as(("private", "messaging_members"), "m")
        .and_where(Expr::col(("r", "kind")).eq("dm"))
        .and_where(Expr::col(("m", "room_id")).equals(("r", "id")))
        .and_where(Expr::col(("m", "own")).not())
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "messaging_contacts"), "p")
                .and_where(Expr::col(("p", "id")).equals(("m", "user_id")))
                .take(),
        ))
        .order_by(("m", "joined_at"), Order::Asc)
        .order_by(("m", "user_id"), Order::Asc)
        .limit(1)
        .take();
    let job_title = Expr::case(
        Expr::col(("r", "kind")).ne("dm").and(
            Func::cust("NULLIF")
                .arg(Expr::col(("r", "title")))
                .arg("")
                .is_null(),
        ),
        Expr::col(("j", "title")),
    );

    Query::select()
        .column(("r", "id"))
        .column(("r", "kind"))
        .expr_as(Expr::col(("a", "id")), "actor")
        .column(("i", "installation_id"))
        .expr_as(path(), "path")
        .expr_as(
            Func::cust("coalesce")
                .arg(Expr::col(("r", "retention_hours")))
                .arg(Expr::col(("d", "hours"))),
            "hours",
        )
        .expr_as(
            Expr::case(
                Expr::col(("r", "kind")).ne("dm"),
                Expr::col(("r", "title")).cast_as("text"),
            ),
            "title",
        )
        .expr_as(
            Expr::SubQuery(None, Box::new(peer_name.into())),
            "peer_title",
        )
        .expr_as(job_title, "job_title")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "chat_retention_default"),
            "d",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).eq(setting_uuid("luminovia.archive_room")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("r", "job_id")),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(
            path()
                .is_in([
                    "/rpc/export_chat_history",
                    "/rpc/export_chat_archive",
                    "/rpc/import_chat_archive",
                    "/rpc/list_chat_archives",
                    "/rpc/read_chat_archive",
                    "/rpc/delete_chat_archive",
                ])
                .or(path()
                    .eq("/rpc/import_chat_message_drafts")
                    .and(Expr::col(("a", "operational")).and(allowed_role))),
        )
        .and_where(
            Expr::col(("a", "operational"))
                .and(task_room)
                .or(Expr::col(("a", "participant"))
                    .and(Expr::col(("r", "kind")).eq("participant_course"))
                    .and(peer)),
        )
        .and_where(
            Expr::col(("r", "kind"))
                .ne("participant_course")
                .or(protection.not()),
        )
        .take()
}
