//! Teaching team discussion, scoped before staff-only notes leave storage.
use crate::{
    Projection,
    commands::{path, setting_uuid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Order, Query, SelectStatement,
};
#[path = "comments/scope.rs"]
mod scope;
#[path = "comments/teaching.rs"]
mod teaching;
#[path = "comments/write.rs"]
mod write;
pub(super) use write::commands;

const LIST: &str = "/rpc/resource_comments";
const ADD: &str = "/rpc/add_resource_comment";
const EDIT: &str = "/rpc/edit_resource_comment";
const MODERATE: &str = "/rpc/moderate_resource_comment";
const WITHDRAW: &str = "/rpc/withdraw_resource_comment";
const SCOPE: &str = "comment_resource_scope";
const EXAM: &str = "/rpc/mark_course_exam_prepared";
const OUTLINE: &str = "/rpc/course_teaching_outline_access";

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("comment_resource_scope", scope::resource()),
    built_view!("comment_visible", visible()),
    built_view!("comment_actor_receipt", receipt()),
    built_view!("comment_author_times", author_times()),
    built_view!("comment_teaching_run", teaching::run()),
    built_view!("comment_teaching_candidates", teaching::candidates()),
    built_view!("comment_teaching_staff", teaching::staff()),
    built_view!(
        "comment_teaching_outline",
        teaching::comment_teaching_outline()
    ),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn visible() -> SelectStatement {
    let own = col("c", "author_id").equals(("a", "actor_id"));
    let privileged = own.clone().or(col("a", "moderator"));
    let linked = |kind: &'static str, key| {
        col("a", "kind")
            .eq(kind)
            .and(col("c", key).equals(("a", "resource_id")))
    };
    Query::select()
        .columns([("c", "id"), ("c", "author_id")])
        .expr_as(col("p", "display_name"), "author_name")
        .expr_as(
            Expr::case(col("c", "deleted_at").is_null(), col("c", "body")).finally(""),
            "body",
        )
        .columns([("c", "version"), ("c", "hidden")])
        .expr_as(col("c", "deleted_at").is_not_null(), "withdrawn")
        .expr_as(
            Expr::case(
                col("c", "hidden").and(privileged.clone()),
                col("c", "moderation_reason"),
            )
            .finally(""),
            "moderation_reason",
        )
        .columns([("c", "created_at"), ("c", "updated_at")])
        .expr_as(own, "mine")
        .from_as(("private", SCOPE), "a")
        .join_as(
            InnerJoin,
            ("private", "resource_comments"),
            "c",
            linked("job", "job_id").or(linked("template", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("c", "author_id")),
        )
        .and_where(col("c", "hidden").not().or(privileged))
        .and_where(path().eq(LIST))
        .take()
}
fn adding() -> SelectStatement {
    Query::select()
        .from_as(("private", SCOPE), "a")
        .and_where(col("a", "archived").not())
        .and_where(path().eq(ADD))
        .take()
}
fn receipt() -> SelectStatement {
    adding()
        .columns(["id", "job_id", "template_id", "body", "version"].map(|k| ("c", k)))
        .join_as(
            InnerJoin,
            ("private", "resource_comments"),
            "c",
            col("c", "author_id")
                .equals(("a", "actor_id"))
                .and(col("c", "request_id").eq(setting_uuid("luminovia.comment_request"))),
        )
        .take()
}
fn author_times() -> SelectStatement {
    let recent = Query::select()
        .column("created_at")
        .from(("private", "resource_comments"))
        .and_where(Expr::col("author_id").equals(("a", "actor_id")))
        .order_by("created_at", Order::Desc)
        .limit(100)
        .take();
    adding()
        .column(("c", "created_at"))
        .join_lateral(LeftJoin, recent, "c", Expr::val(true))
        .take()
}

#[test]
fn mutations_derive_the_resource_from_the_comment() {
    let sql = scope::resource().to_string(sea_query::PostgresQueryBuilder);
    for term in [
        EDIT,
        MODERATE,
        WITHDRAW,
        "luminovia.comment_id",
        "COALESCE",
        "reader_visible_jobs",
        "reader_company_blocks",
    ] {
        assert!(sql.contains(term), "{sql}");
    }
}
#[test]
fn teaching_access_binds_the_original_slot_and_zone() {
    let sql = teaching::staff().to_string(sea_query::PostgresQueryBuilder);
    for pin in ["slot_id", "teacher", "start", "end", "zone"] {
        assert!(sql.contains(&format!("luminovia.comment_{pin}")), "{sql}");
    }
}
