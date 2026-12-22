//! Reports may outlive thread visibility. The reporter/moderator inbox
//! must therefore remain independent of the archived thread filter.
use crate::{
    Projection,
    commands::{path, setting_uuid, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
mod write {
    use super::{ADD, CREATE, EDIT, REPORT};
    use crate::commands::{Commands, filtered_member, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    const DELETE: &str = "/rpc/delete_forum_post";
    const ACCEPT: &str = "/rpc/accept_forum_answer";
    const METADATA: &str = "/rpc/edit_forum_thread_metadata";
    const MODERATE: &str = "/rpc/moderate_forum_thread";
    const RESOLVE: &str = "/rpc/resolve_forum_report";
    fn actor(condition: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "forum_actor"))
                .and_where(condition)
                .take(),
        )
    }
    fn staff() -> Expr {
        actor(Expr::col("staff"))
    }
    fn moderator() -> Expr {
        scalar_field("forum_actor", "moderator")
    }
    fn key(field: &'static str) -> Expr {
        scalar_field("forum_actor", field)
    }
    fn thread(field: &'static str) -> Expr {
        Expr::col(field).eq(key("thread_key"))
    }
    fn post(field: &'static str) -> Expr {
        Expr::col(field).eq(key("post_key"))
    }
    fn own(field: &'static str) -> Expr {
        Expr::col(field).eq(uid())
    }
    fn open() -> Expr {
        Expr::col("archived").not().and(Expr::col("locked").not())
    }
    fn editable() -> Expr {
        filtered_member("thread_id", "forum_visible", "id", open())
    }
    fn visible() -> Expr {
        member("thread_id", "forum_visible", "id")
    }
    fn recipient() -> Expr {
        Expr::tuple([Expr::col("user_id"), Expr::col("resource_id")]).in_subquery(
            Query::select()
                .columns(["user_id", "thread_id"])
                .from(("private", "forum_recipients"))
                .take(),
        )
    }
    fn audit() -> Expr {
        let rules = [
            (ACCEPT, "forum.answer_selected", "thread_key"),
            (METADATA, "forum.thread_metadata_updated", "thread_key"),
            (DELETE, "forum.post_deleted", "post_key"),
            (RESOLVE, "forum.report_reviewed", "report_key"),
            (MODERATE, "forum.thread_moderated", "thread_key"),
        ];
        Expr::tuple([path(), Expr::col("action"), Expr::col("resource_id")]).is_in(rules.map(
            |(route, action, target)| {
                Expr::tuple([Expr::val(route), Expr::val(action), key(target)])
            },
        ))
    }
    fn lock(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [
            (
                "profile",
                "id",
                "public.profiles",
                own("id").and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                own("user_id"),
                "select,update(user_id)",
            ),
            (
                "category",
                "id",
                "public.knowledge_categories",
                Expr::col("kind")
                    .eq("forum")
                    .and(Expr::col("archived").not()),
                "select,update(id)",
            ),
            (
                "thread",
                "id,owner_id,locked,archived,category_id,metadata_version,accepted_post_id",
                "public.forum_threads",
                thread("id").and(
                    Expr::col("archived")
                        .not()
                        .or(own("owner_id"))
                        .or(moderator()),
                ),
                "select,update(id)",
            ),
            (
                "post",
                "id,author_id,version,content,deleted_at",
                "public.forum_posts",
                post("id")
                    .and(thread("thread_id"))
                    .and(visible())
                    .and(own("author_id").or(moderator())),
                "select,update(id)",
            ),
        ];
        c.install_built(
            "forum_lock_",
            staff().and(path().is_in([CREATE, ADD, EDIT, DELETE, ACCEPT, METADATA])),
            &defs,
        )
    }
    fn new(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [
            (
                "thread",
                "id,title,category_id,owner_id",
                "public.forum_threads",
                path().eq(CREATE).and(own("owner_id")),
                "insert(title,category_id,owner_id),select(id)",
            ),
            (
                "post",
                "id,thread_id,author_id,client_id,content,content_text,request_hash",
                "public.forum_posts",
                path()
                    .is_in([CREATE, ADD])
                    .and(own("author_id"))
                    .and(thread("thread_id"))
                    .and(editable()),
                "insert(thread_id,author_id,client_id,content,content_text,request_hash),select(id)",
            ),
            (
                "report",
                "id,post_id,reporter_id,reason",
                "public.forum_reports",
                path()
                    .eq(REPORT)
                    .and(own("reporter_id"))
                    .and(post("post_id"))
                    .and(filtered_member(
                        "post_id",
                        "forum_entries",
                        "id",
                        Expr::col("deleted_at").is_null(),
                    )),
                "insert(post_id,reporter_id,reason),select(id)",
            ),
            (
                "revision",
                "post_id,version,editor_id,previous_content",
                "public.forum_post_revisions",
                path()
                    .is_in([EDIT, DELETE])
                    .and(own("editor_id"))
                    .and(post("post_id"))
                    .and(member("post_id", "forum_lock_post", "id")),
                "insert",
            ),
            (
                "notice",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                path()
                    .eq(ADD)
                    .and(Expr::col("kind").eq("forum_reply"))
                    .and(recipient()),
                "insert(user_id,kind,resource_id),select(user_id,kind,resource_id,id,created_at),update(created_at,read_at)",
            ),
        ];
        c.install_built("forum_new_", staff(), &defs)
    }
    fn edit(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [
            (
                "metadata",
                "title,category_id,metadata_version,updated_at",
                "public.forum_threads",
                path()
                    .eq(METADATA)
                    .and(thread("id"))
                    .and(own("owner_id").and(open()).or(moderator())),
                "select(metadata_version),update(title,category_id,metadata_version,updated_at)",
            ),
            (
                "post",
                "content,content_text,version,edited_at",
                "public.forum_posts",
                path()
                    .eq(EDIT)
                    .and(post("id"))
                    .and(own("author_id"))
                    .and(Expr::col("deleted_at").is_null())
                    .and(thread("thread_id"))
                    .and(editable()),
                "select(version),update(content,content_text,version,edited_at)",
            ),
            (
                "tombstone",
                "content,content_text,version,deleted_at",
                "public.forum_posts",
                path()
                    .eq(DELETE)
                    .and(post("id"))
                    .and(thread("thread_id"))
                    .and(own("author_id").and(editable()).or(moderator())),
                "select(version),update(content,content_text,version,deleted_at)",
            ),
            (
                "activity",
                "updated_at",
                "public.forum_threads",
                path().is_in([ADD, EDIT]).and(thread("id")).and(open()),
                "update(updated_at)",
            ),
            (
                "cleanup",
                "accepted_post_id,updated_at",
                "public.forum_threads",
                path()
                    .eq(DELETE)
                    .and(thread("id"))
                    .and(open().or(moderator())),
                "update(accepted_post_id,updated_at)",
            ),
        ];
        c.install_built("forum_edit_", staff(), &defs)
    }
    fn select(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [(
            "answer",
            "accepted_post_id,updated_at",
            "public.forum_threads",
            thread("id").and(own("owner_id").or(moderator())),
            "update(accepted_post_id,updated_at)",
        )];
        c.install_built("forum_select_", path().eq(ACCEPT).and(staff()), &defs)
    }
    fn moderate(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [
            (
                "thread",
                "locked,pinned,archived,updated_at",
                "public.forum_threads",
                path().eq(MODERATE).and(thread("id")),
                "select,update(locked,pinned,archived,updated_at)",
            ),
            (
                "report",
                "id,status,handled_by",
                "public.forum_reports",
                path()
                    .eq(RESOLVE)
                    .and(Expr::col("id").eq(key("report_key"))),
                "select(id),update(status,handled_by)",
            ),
        ];
        c.install_built("forum_moderate_", actor(Expr::col("moderator")), &defs)
    }
    fn log(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let defs = [(
            "events",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(),
            "insert",
        )];
        c.install_built(
            "forum_log_",
            own("actor_id").and(actor(Expr::col("staff").or(Expr::col("moderator")))),
            &defs,
        )
    }
    pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        lock(c)?;
        new(c)?;
        c.install_built(
            "forum_self_",
            staff().and(path().is_in([CREATE, "/rpc/subscribe_forum_thread"])),
            &[(
                "subscription",
                "thread_id,user_id",
                "public.forum_subscriptions",
                own("user_id").and(thread("thread_id")).and(visible()),
                "select,insert,delete",
            )],
        )?;
        edit(c)?;
        select(c)?;
        moderate(c)?;
        log(c)
    }

    #[test]
    fn report_visibility_does_not_depend_on_archived_threads() {
        let query = super::cases().to_string(sea_query::PostgresQueryBuilder);
        assert!(!query.contains("forum_visible"));
        assert!(query.contains("reporter_id") && query.contains("moderator"));
    }
}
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
