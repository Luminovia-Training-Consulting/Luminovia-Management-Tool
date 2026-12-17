use super::super::messaging::contact_permission;
use crate::{commands::uid, reader_scope::Source};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_chat_contacts(source: Source) -> SelectStatement {
    Query::select()
        .column(("m", "room_id"))
        .from_as(("public", "chat_members"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active")).eq(true)),
        )
        .and_where(Expr::col(("m", "user_id")).ne(uid()))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(contact_permission(source, Expr::col(("m", "user_id"))))
        .take()
}
