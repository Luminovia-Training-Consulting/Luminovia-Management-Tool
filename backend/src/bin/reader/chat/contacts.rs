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
        .with_cte(source.contact_history())
        .take()
}

#[test]
fn chat_contacts_share_one_actor_history_in_durable_and_preview_reads() {
    for (source, schema) in [(Source::Private, r#""private"."#), (Source::Local, "")] {
        let sql = reader_chat_contacts(source)
            .to_string(sea_query::PostgresQueryBuilder)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(sql.matches("reader_chat_history").count(), 1);
        assert!(sql.contains(r#""history" AS MATERIALIZED"#), "{sql}");
        assert!(
            sql.contains(&format!(
                r#"SELECT "lecturer_id", "client_id" FROM {schema}"reader_chat_history""#
            )),
            "{sql}"
        );
        for (peer, actor) in [("lecturer_id", "client_id"), ("client_id", "lecturer_id")] {
            let membership = format!(
                r#""m"."user_id" IN (SELECT "{peer}" FROM "history" WHERE "{actor}" = auth.uid())"#
            );
            assert!(sql.contains(&membership), "{sql}");
        }
        assert!(sql.contains(r#""m"."removed_at" IS NULL"#));
        assert!(sql.contains(r#""p"."active""#));
        assert!(sql.contains("reader_chat_peers"));
    }
}
