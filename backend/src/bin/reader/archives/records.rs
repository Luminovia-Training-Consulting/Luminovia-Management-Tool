use crate::commands::path;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn archives_owned() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "source"),
            ("s", "source_exported_at"),
            ("s", "imported_at"),
            ("s", "fingerprint"),
            ("s", "request_id"),
        ])
        .from_as(("private", "archives_room"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_archives"),
            "s",
            Expr::col(("s", "owner_id"))
                .equals(("a", "actor"))
                .and(Expr::col(("s", "room_id")).equals(("a", "id"))),
        )
        .and_where(Expr::col(("a", "path")).is_in([
            "/rpc/import_chat_archive",
            "/rpc/read_chat_archive",
            "/rpc/list_chat_archives",
        ]))
        .take()
}

pub(super) fn archives_quota() -> SelectStatement {
    Query::select()
        .column(("s", "byte_count"))
        .expr_as(Expr::col(("s", "room_id")).equals(("a", "id")), "same_room")
        .column(("s", "request_id"))
        .from_as(("private", "archives_room"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_archives"),
            "s",
            Expr::col(("s", "owner_id")).equals(("a", "actor")),
        )
        .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_archive"))
        .take()
}

pub(super) fn archives_entries() -> SelectStatement {
    let readable = path().eq("/rpc/read_chat_archive");
    Query::select()
        .columns([("e", "archive_id"), ("e", "message_id"), ("e", "position")])
        .expr_as(
            Expr::case(readable, Expr::col(("e", "ciphertext"))),
            "ciphertext",
        )
        .from_as(("private", "archives_owned"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_archive_messages"),
            "e",
            Expr::col(("e", "archive_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "archives_live"),
            "m",
            Expr::col(("m", "id")).equals(("e", "message_id")),
        )
        .take()
}

pub(super) fn archives_versions() -> SelectStatement {
    Query::select()
        .column("version")
        .from(("private", "chat_encryption_keys"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "archives_room"))
                .and_where(Expr::col("path").eq("/rpc/import_chat_archive"))
                .take(),
        ))
        .take()
}

pub(super) fn archives_draft_receipts() -> SelectStatement {
    Query::select()
        .columns([("d", "request_id"), ("d", "request_fingerprint")])
        .from_as(("private", "archives_room"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_message_draft_imports"),
            "d",
            Expr::col(("d", "actor_id")).equals(("a", "actor")),
        )
        .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_message_drafts"))
        .take()
}

pub(super) fn archives_client_ids() -> SelectStatement {
    Query::select()
        .column(("m", "client_id"))
        .from_as(("private", "archives_room"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "sender_id")).equals(("a", "actor")),
        )
        .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_message_drafts"))
        .and_where(Expr::col(("m", "client_id")).is_not_null())
        .take()
}
