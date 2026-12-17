use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let room_id: Expr = Expr::case(
        Expr::col(("a", "kind")).eq("chat_room"),
        Expr::col(("a", "target")),
    )
    .finally(Expr::col(("m", "room_id")))
    .into();
    Query::select()
        .columns([("r", "id"), ("r", "kind")])
        .expr_as(
            crate::commands::distinct(Expr::col(("r", "owner_id")), Expr::col(("a", "id"))).not(),
            "owned",
        )
        .expr_as(
            crate::commands::distinct(Expr::col(("m", "sender_id")), Expr::col(("a", "id"))).not(),
            "authored",
        )
        .from_as(("private", "deletion_review_actor"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "messages"),
            "m",
            Expr::col(("a", "kind"))
                .eq("message")
                .and(Expr::col(("m", "id")).equals(("a", "target"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).eq(room_id),
        )
        .join_as(
            JoinType::InnerJoin,
            "reader_task_rooms",
            "s",
            Expr::col(("s", "id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("a", "kind")).is_in(["chat_room", "message"]))
        .take()
}

pub(super) fn dashboard_reader() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(true), "authorized")
        .from(("private", "deletion_review_actor"))
        .take()
}

pub(super) fn reader_identity() -> SelectStatement {
    Query::select()
        .column("id")
        .expr_as(Expr::val(true), "operational")
        .from(("private", "deletion_review_actor"))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn visible_room_keeps_message_and_room_ownership_flags() {
        let sql = statement().to_string(PostgresQueryBuilder);
        assert!(sql.contains(
            r#"CASE WHEN ("a"."kind" = 'chat_room') THEN "a"."target" ELSE "m"."room_id" END"#
        ));
        assert_eq!(sql.matches("IS DISTINCT FROM").count(), 2);
        assert!(sql.contains(r#""s"."id" = "r"."id""#));
        assert!(sql.contains("'chat_room', 'message'"));
        let identity = reader_identity().to_string(PostgresQueryBuilder);
        assert!(identity.contains(r#"TRUE AS "operational""#));
        let dashboard = dashboard_reader().to_string(PostgresQueryBuilder);
        assert!(dashboard.contains(r#"TRUE AS "authorized""#));
    }
}
