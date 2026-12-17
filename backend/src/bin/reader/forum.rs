//! Reports may outlive thread visibility. The reporter/moderator inbox
//! must therefore remain independent of the archived thread filter.
use crate::{
    Projection,
    commands::{path, setting_uuid, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
#[path = "forum/write.rs"]
mod write;
pub(super) use write::commands;

const CREATE: &str = "/rpc/create_forum_thread";
const ADD: &str = "/rpc/add_forum_post";
const EDIT: &str = "/rpc/edit_forum_post";
const REPORT: &str = "/rpc/report_forum_post";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("forum_actor", actor()),
    built_view!("forum_visible", visible()),
    built_view!("forum_entries", entries()),
    built_view!("forum_thread_facts", facts()),
    built_view!("forum_live_post_facts", live()),
    built_view!("forum_cases", cases()),
    built_view!(
        "forum_own_cases",
        own(
            "forum_reports",
            "reporter_id",
            ["id", "post_id", "created_at"],
            path().eq(REPORT)
        )
    ),
    built_view!(
        "forum_own_posts",
        own(
            "forum_posts",
            "author_id",
            ["id", "thread_id", "client_id", "request_hash", "created_at"],
            path().is_in([ADD, CREATE])
        )
    ),
    built_view!(
        "forum_own_revisions",
        own(
            "forum_post_revisions",
            "editor_id",
            ["created_at"],
            path().eq(EDIT)
        )
    ),
    built_view!("forum_recipients", recipients()),
];

fn col(alias: &'static str, k: &'static str) -> Expr {
    Expr::col((alias, k))
}
fn actor() -> SelectStatement {
    Query::select()
        .column("id")
        .expr_as(crate::knowledge::staff(), "staff")
        .expr_as(grant("forum.moderate"), "moderator")
        .expr_as(setting_uuid("luminovia.forum_thread"), "thread_key")
        .expr_as(setting_uuid("luminovia.forum_post"), "post_key")
        .expr_as(setting_uuid("luminovia.forum_report"), "report_key")
        .from(("private", "reader_identity"))
        .and_where(Expr::col("operational"))
        .take()
}
fn visible() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "title",
                "category_id",
                "owner_id",
                "locked",
                "pinned",
                "archived",
                "accepted_post_id",
                "created_at",
                "updated_at",
                "metadata_version",
            ]
            .map(|k| ("t", k)),
        )
        .from_as(("public", "forum_threads"), "t")
        .from_as(("private", "forum_actor"), "a")
        .and_where(col("a", "staff"))
        .and_where(
            col("t", "archived")
                .not()
                .or(col("t", "owner_id").equals(("a", "id")))
                .or(col("a", "moderator")),
        )
        .take()
}
fn posts() -> SelectStatement {
    Query::select()
        .from_as(("public", "forum_posts"), "p")
        .join_as(
            InnerJoin,
            ("private", "forum_visible"),
            "t",
            col("t", "id").equals(("p", "thread_id")),
        )
        .take()
}
fn entries() -> SelectStatement {
    posts()
        .columns([("p", "id"), ("p", "thread_id"), ("p", "author_id")])
        .expr_as(col("u", "display_name"), "author_name")
        .columns(
            [
                "content",
                "content_text",
                "created_at",
                "edited_at",
                "deleted_at",
                "version",
            ]
            .map(|k| ("p", k)),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "u",
            col("u", "id").equals(("p", "author_id")),
        )
        .take()
}
fn facts() -> SelectStatement {
    let subscribed = Query::select()
        .expr(1)
        .from_as(("public", "forum_subscriptions"), "s")
        .and_where(col("s", "thread_id").equals(("t", "id")))
        .and_where(col("s", "user_id").eq(uid()))
        .take();
    Query::select()
        .columns([("t", "id"), ("t", "title"), ("t", "category_id")])
        .expr_as(col("c", "label_de"), "category_label_de")
        .expr_as(col("c", "label_en"), "category_label_en")
        .column(("t", "owner_id"))
        .expr_as(col("u", "display_name"), "owner_name")
        .columns(["locked", "pinned", "archived", "accepted_post_id"].map(|k| ("t", k)))
        .expr_as(Expr::exists(subscribed), "subscribed")
        .columns([("t", "created_at"), ("t", "updated_at")])
        .from_as(("private", "forum_visible"), "t")
        .join_as(
            InnerJoin,
            ("public", "knowledge_categories"),
            "c",
            col("c", "id").equals(("t", "category_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "u",
            col("u", "id").equals(("t", "owner_id")),
        )
        .take()
}
fn live() -> SelectStatement {
    posts()
        .column(("p", "thread_id"))
        .and_where(col("p", "deleted_at").is_null())
        .and_where(path().is_in(["/rpc/forum_threads_list", "/rpc/forum_thread"]))
        .take()
}
fn cases() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "post_id"),
            ("p", "thread_id"),
            ("r", "reason"),
            ("r", "status"),
        ])
        .expr_as(col("u", "display_name"), "reporter_name")
        .column(("r", "created_at"))
        .from_as(("public", "forum_reports"), "r")
        .join_as(
            InnerJoin,
            ("public", "forum_posts"),
            "p",
            col("p", "id").equals(("r", "post_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "u",
            col("u", "id").equals(("r", "reporter_id")),
        )
        .join_as(
            sea_query::JoinType::CrossJoin,
            ("private", "forum_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(col("a", "staff"))
        .and_where(
            col("r", "reporter_id")
                .equals(("a", "id"))
                .or(col("a", "moderator")),
        )
        .take()
}
fn own<const N: usize>(
    table: &'static str,
    owner: &'static str,
    fields: [&'static str; N],
    route: Expr,
) -> SelectStatement {
    Query::select()
        .columns(fields.map(|k| ("e", k)))
        .from_as(("public", table), "e")
        .join_as(
            InnerJoin,
            ("private", "forum_actor"),
            "a",
            col("a", "staff").and(col("e", owner).equals(("a", "id"))),
        )
        .and_where(route)
        .take()
}
fn recipients() -> SelectStatement {
    Query::select()
        .columns([("s", "user_id"), ("s", "thread_id")])
        .from_as(("public", "forum_subscriptions"), "s")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id")
                .equals(("s", "user_id"))
                .and(col("p", "active")),
        )
        .join_as(
            InnerJoin,
            ("private", "forum_visible"),
            "t",
            col("t", "id").equals(("s", "thread_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "forum_actor"),
            "a",
            col("a", "thread_key").equals(("t", "id")),
        )
        .and_where(path().eq(ADD))
        .and_where(col("s", "user_id").ne(col("a", "id")))
        .and_where(col("t", "locked").not())
        .and_where(col("t", "archived").not())
        .take()
}
