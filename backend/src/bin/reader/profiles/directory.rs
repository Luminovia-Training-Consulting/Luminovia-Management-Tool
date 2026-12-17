//! Typed session directory projections.
use crate::{commands::path, reader_scope::grant};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn directory_roles() -> SelectStatement {
    Query::select()
        .columns([("u", "user_id"), ("u", "role")])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("a", "id")),
        )
        .and_where(path().eq("/rpc/session_directory"))
        .and_where(
            Expr::col(("a", "operational"))
                .or(Expr::col(("a", "guest")))
                .or(Expr::col(("a", "participant"))),
        )
        .take()
}

pub(super) fn directory_people() -> SelectStatement {
    let self_visible = Expr::col(("p", "id")).equals(("a", "id")).and(
        Expr::col(("a", "operational"))
            .or(Expr::col(("a", "guest")))
            .or(Expr::col(("a", "participant"))),
    );
    let staff_visible = Expr::col(("a", "operational")).and(grant("users.manage"));
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "luminovia_user_id"),
            ("p", "display_name"),
            ("p", "bio_de"),
            ("p", "bio_en"),
            ("p", "phone"),
            ("p", "time_zone"),
            ("p", "locale"),
            ("p", "active"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("public", "profiles"),
            "p",
            Expr::val(true),
        )
        .and_where(path().eq("/rpc/session_directory"))
        .and_where(self_visible.or(staff_visible))
        .take()
}

pub(super) fn directory_skills() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "user_id"),
            ("t", "topic_id"),
            ("t", "verified"),
            ("t", "valid_until"),
        ])
        .from_as(("public", "lecturer_topics"), "t")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_identity"),
            "a",
            Expr::val(true),
        )
        .and_where(path().eq("/rpc/session_directory"))
        .and_where(Expr::col(("a", "operational")))
        .and_where(
            Expr::col(("t", "user_id"))
                .equals(("a", "id"))
                .or(grant("qualifications.verify")),
        )
        .take()
}

pub(super) fn directory_topics() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "label_de",
            "label_en",
            "kind",
            "parent_id",
            "aliases",
            "archived_at",
            "version",
            "description_de",
            "description_en",
        ])
        .from(("public", "topics"))
        .and_where(path().eq("/rpc/session_directory"))
        .and_where(Expr::exists(
            one("private", "reader_identity", "a")
                .and_where(Expr::col(("a", "operational")))
                .take(),
        ))
        .take()
}

#[test]
fn directory_views_keep_route_and_actor_permissions() {
    use sea_query::PostgresQueryBuilder;
    let roles = directory_roles().to_string(PostgresQueryBuilder);
    let people = directory_people().to_string(PostgresQueryBuilder);
    let skills = directory_skills().to_string(PostgresQueryBuilder);
    let topics = directory_topics().to_string(PostgresQueryBuilder);
    for sql in [&roles, &people, &skills, &topics] {
        assert!(sql.contains("/rpc/session_directory"));
    }
    assert!(roles.contains("guest") && roles.contains("participant"));
    assert!(people.contains("users.manage") && people.contains("bio_de"));
    assert!(skills.contains("qualifications.verify") && skills.contains("valid_until"));
    assert!(topics.contains("description_de") && topics.contains("reader_identity"));
}
