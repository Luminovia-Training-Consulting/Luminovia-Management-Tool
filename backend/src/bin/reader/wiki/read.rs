//! Typed wiki reader actor, page, and revision projections.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn current_version() -> Expr {
    Expr::case(
        Expr::col(("p", "owner_id"))
            .equals(("a", "id"))
            .or(Expr::col(("a", "wiki"))),
        Expr::col(("p", "current_version")),
    )
    .finally(Expr::col(("p", "published_version")))
    .into()
}

pub(super) fn wiki_reader_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "courses"), ("a", "wiki")])
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.wiki_target"), "page_key")
        .expr_as(setting_uuid("luminovia.wiki_company"), "org_key")
        .expr_as(setting_uuid("luminovia.wiki_version"), "version_key")
        .expr_as(setting_uuid("luminovia.wiki_link"), "link_key")
        .from_as(("private", "knowledge_actor"), "a")
        .and_where(Expr::col(("a", "staff")))
        .and_where(path().is_in([
            "/rpc/wiki_pages_list",
            "/rpc/wiki_page",
            "/rpc/wiki_page_history",
            "/rpc/wiki_attachments",
            "/rpc/wiki_attachment_access",
            "/rpc/wiki_course_templates",
            "/rpc/wiki_course_template_choices",
            "/rpc/save_wiki_page",
            "/rpc/manage_wiki_attachment",
        ]))
        .take()
}

pub(super) fn wiki_reader_pages() -> SelectStatement {
    let owner_or_wiki = Expr::col(("p", "owner_id"))
        .equals(("a", "id"))
        .or(Expr::col(("a", "wiki")));
    let attachment_link = Expr::exists(
        one("private", "wiki_revision_attachments", "x")
            .and_where(Expr::col(("x", "id")).equals(("a", "link_key")))
            .and_where(Expr::col(("x", "page_id")).equals(("p", "id")))
            .and_where(Expr::col(("x", "revision")).eq(current_version()))
            .take(),
    );
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "owner_id"),
            ("p", "archived"),
            ("p", "updated_at"),
            ("p", "published_version"),
        ])
        .expr_as(current_version(), "version")
        .expr_as(owner_or_wiki.clone(), "editor")
        .columns([("a", "route"), ("a", "org_key"), ("a", "link_key")])
        .from_as(("public", "wiki_pages"), "p")
        .join_as(
            JoinType::CrossJoin,
            ("private", "wiki_reader_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            owner_or_wiki.or(Expr::col(("p", "archived"))
                .not()
                .and(Expr::col(("p", "published_version")).is_not_null())),
        )
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/wiki_pages_list")
                .or(Expr::col(("p", "id")).equals(("a", "page_key")))
                .or(Expr::col(("a", "route"))
                    .eq("/rpc/wiki_attachment_access")
                    .and(attachment_link)),
        )
        .take()
}

pub(super) fn wiki_reader_current() -> SelectStatement {
    let content = Expr::case(
        Expr::col(("p", "route")).eq("/rpc/wiki_page"),
        Expr::col(("r", "content")),
    );
    Query::select()
        .columns([
            ("p", "id"),
            ("r", "title"),
            ("r", "locale"),
            ("r", "category_id"),
        ])
        .expr_as(Expr::col(("c", "label_de")), "category_label_de")
        .expr_as(Expr::col(("c", "label_en")), "category_label_en")
        .columns([("p", "owner_id")])
        .expr_as(Expr::col(("u", "display_name")), "owner_name")
        .columns([
            ("p", "archived"),
            ("p", "editor"),
            ("p", "version"),
            ("p", "published_version"),
            ("p", "updated_at"),
            ("r", "content_text"),
        ])
        .expr_as(content, "content")
        .from_as(("private", "wiki_reader_pages"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "wiki_revisions"),
            "r",
            Expr::col(("r", "page_id"))
                .equals(("p", "id"))
                .and(Expr::col(("r", "version")).equals(("p", "version"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "knowledge_categories"),
            "c",
            Expr::col(("c", "id")).equals(("r", "category_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "u",
            Expr::col(("u", "id")).equals(("p", "owner_id")),
        )
        .and_where(Expr::col(("p", "route")).is_in(["/rpc/wiki_page", "/rpc/wiki_pages_list"]))
        .take()
}

pub(super) fn wiki_reader_history() -> SelectStatement {
    Query::select()
        .columns([("r", "version"), ("r", "title"), ("r", "locale")])
        .expr_as(Expr::col(("u", "display_name")), "editor_name")
        .columns([("r", "created_at"), ("r", "published"), ("r", "content")])
        .from_as(("private", "wiki_reader_pages"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "wiki_revisions"),
            "r",
            Expr::col(("r", "page_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "u",
            Expr::col(("u", "id")).equals(("r", "editor_id")),
        )
        .and_where(Expr::col(("p", "route")).eq("/rpc/wiki_page_history"))
        .and_where(Expr::col(("p", "editor")).or(Expr::col(("r", "published"))))
        .take()
}

#[test]
fn wiki_reader_views_keep_route_version_and_history_visibility() {
    use sea_query::PostgresQueryBuilder;
    let actor = wiki_reader_actor().to_string(PostgresQueryBuilder);
    let pages = wiki_reader_pages().to_string(PostgresQueryBuilder);
    let current = wiki_reader_current().to_string(PostgresQueryBuilder);
    let history = wiki_reader_history().to_string(PostgresQueryBuilder);
    assert!(actor.contains("wiki_target") && actor.contains("wiki_link"));
    assert!(actor.contains("wiki_course_template_choices") && actor.contains("save_wiki_page"));
    assert!(pages.contains("published_version") && pages.contains("wiki_revision_attachments"));
    assert!(pages.contains("attachment_access") && pages.contains("editor"));
    assert!(current.contains("wiki_revisions") && current.contains("content_text"));
    assert!(current.contains("category_label_de") && current.contains("wiki_page"));
    assert!(history.contains("editor_id") && history.contains("published"));
    assert!(history.contains("wiki_page_history"));
}
