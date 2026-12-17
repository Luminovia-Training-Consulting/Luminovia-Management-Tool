//! Live archive rows are constrained by the reviewed room and per-message fences.
use crate::commands::setting;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn archives_live() -> SelectStatement {
    let path = Expr::col(("a", "path")).is_in([
        "/rpc/export_chat_history",
        "/rpc/export_chat_archive",
        "/rpc/import_chat_archive",
    ]);
    let fence = |kind, field| {
        Expr::col(("op", "kind"))
            .eq(kind)
            .and(Expr::col(("op", "target_id")).equals(("m", field)))
    };
    let deletion = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                fence("message", "id").or(Expr::col(("op", "status")).ne("completed").and(
                    fence("account", "sender_id")
                        .or(fence("chat_room", "room_id"))
                        .or(fence("document", "document_id")),
                )),
            )
            .take(),
    );
    let cutoff = |key| Expr::from(Func::cust("NULLIF").arg(setting(key)).arg(""));
    // A caller-supplied cutoff cannot exceed the database's retention ceiling.
    let ceiling = Expr::from(Func::cust("pg_catalog.now")).sub(
        Func::cust("pg_catalog.make_interval")
            .arg(0)
            .arg(0)
            .arg(0)
            .arg(0)
            .arg(Expr::col(("a", "hours")).cast_as("int")),
    );
    Query::select()
        .column(("m", "id"))
        .expr_as(Expr::case(path, Expr::col(("m", "body"))), "body")
        .columns([
            ("m", "created_at"),
            ("m", "edited_at"),
            ("m", "document_id"),
            ("p", "display_name"),
        ])
        .expr_as(deletion.not(), "unfenced")
        .from_as(("private", "archives_room"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "room_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("m", "sender_id")),
        )
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .and_where(Expr::col(("a", "hours")).eq(cutoff("luminovia.archive_hours").cast_as("int")))
        .and_where(
            Expr::col(("m", "created_at"))
                .gt(cutoff("luminovia.archive_since").cast_as("timestamptz")),
        )
        .and_where(
            Expr::col(("a", "hours"))
                .lte(0)
                .or(Expr::col(("m", "created_at")).gt(ceiling)),
        )
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "chat_hidden_messages"), "h")
                    .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
                    .and_where(Expr::col(("h", "user_id")).equals(("a", "actor")))
                    .take(),
            )
            .not(),
        )
        .and_where(Expr::col(("a", "path")).is_in([
            "/rpc/export_chat_history",
            "/rpc/export_chat_archive",
            "/rpc/import_chat_archive",
            "/rpc/read_chat_archive",
            "/rpc/list_chat_archives",
        ]))
        .take()
}
