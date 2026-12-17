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
        |(route, action, target)| Expr::tuple([Expr::val(route), Expr::val(action), key(target)]),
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
