use crate::commands::{scalar_field, uid};
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn notice_contracts() -> SelectStatement {
    Query::select()
        .columns([("contracts", "id"), ("contracts", "title")])
        .from(("public", "contracts"))
        .and_where(Expr::col(("contracts", "user_id")).eq(uid()))
        .take()
}

pub(super) fn notice_announcements() -> SelectStatement {
    let publication = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "announcement_publications"), "p")
        .and_where(Expr::col(("p", "revision_id")).equals(("r", "id")))
        .take();
    let audience = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_roles"), "x")
        .and_where(Expr::col(("x", "role")).eq(PgFunc::any(Expr::col(("r", "audience_roles")))))
        .take();
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "title_en"),
            ("r", "title_de"),
            ("r", "starts_at"),
            ("r", "ends_at"),
        ])
        .from_as(("private", "announcement_revisions"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "portal_announcements"),
            "a",
            Expr::col(("a", "published_revision_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("a", "archived_at")).is_null())
        .and_where(Expr::exists(publication))
        .and_where(
            Expr::col(("r", "audience_roles"))
                .eq("{}")
                .or(Expr::exists(audience)),
        )
        .take()
}

pub(super) fn notice_topics() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "label_en"),
            ("t", "label_de"),
            ("l", "valid_until"),
        ])
        .from_as(("public", "lecturer_topics"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("l", "topic_id")),
        )
        .and_where(Expr::col(("l", "user_id")).eq(uid()))
        .and_where(Expr::col(("l", "verified")))
        .and_where(Expr::col(("l", "valid_until")).is_not_null())
        .take()
}

pub(super) fn notice_support() -> SelectStatement {
    Query::select()
        .columns([("support_tickets", "id"), ("support_tickets", "title")])
        .from(("private", "support_tickets"))
        .and_where(
            Expr::col(("support_tickets", "requester_id"))
                .eq(uid())
                .or(super::permission("support.manage")),
        )
        .take()
}

pub(super) fn notice_forum() -> SelectStatement {
    Query::select()
        .columns([("forum_threads", "id"), ("forum_threads", "title")])
        .from(("public", "forum_threads"))
        .and_where(scalar_field("personal_capabilities", "staff"))
        .and_where(
            Expr::col("archived")
                .not()
                .or(Expr::col("owner_id").eq(uid()))
                .or(super::permission("forum.moderate")),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn notice_content_keeps_authority_and_audience_filters() {
        let announcements = notice_announcements().to_string(PostgresQueryBuilder);
        assert!(announcements.contains("announcement_publications"));
        assert!(announcements.contains("= ANY("));
        assert!(announcements.contains("'{}'"));
        assert!(
            notice_contracts()
                .to_string(PostgresQueryBuilder)
                .contains("auth.uid()")
        );
        let topics = notice_topics().to_string(PostgresQueryBuilder);
        assert!(topics.contains(r#""valid_until" IS NOT NULL"#));
        assert!(
            notice_support()
                .to_string(PostgresQueryBuilder)
                .contains("support.manage")
        );
        let forum = notice_forum().to_string(PostgresQueryBuilder);
        assert!(forum.contains("personal_capabilities"));
        assert!(forum.contains("forum.moderate"));
    }
}
