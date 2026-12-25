//! Use the same task visibility as the workbench. Actual task edits go
//! through the shared task writer in the same transaction.
use crate::{
    Projection,
    commands::{Commands, filtered_member, member, path, setting_uuid, uid},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
const CLOSE: &str = "/rpc/set_course_closeout_followup_state";
const ESCALATE: &str = "/rpc/set_training_escalation_state";
const BULK: &str = "/rpc/bulk_work_task_state";
const HISTORY: &str = "/rpc/work_task_history";
const SAVE: &str = "/rpc/save_work_template";
const APPLY: &str = "/rpc/apply_work_template";
const WITHDRAW: &str = "/rpc/withdraw_resource_comment";
const ACTOR: &str = "workflow_actor";
const SCOPE: &str = "workflow_task_scope";

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("workflow_actor", actor()),
    built_view!("workflow_task_scope", scope()),
    built_view!("workflow_history", history()),
    built_view!("workflow_owned_templates", templates()),
];

fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "staff"),
            ("a", "jobs"),
            ("a", "courses"),
            ("p", "time_zone"),
        ])
        .expr_as(setting_uuid("luminovia.workflow_task"), "task_id")
        .expr_as(setting_uuid("luminovia.workflow_template"), "template_id")
        .expr_as(
            setting_uuid("luminovia.workflow_template_request"),
            "request_id",
        )
        .expr_as(path(), "path")
        .from_as(("private", "work_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("a", "id")),
        )
        .and_where(col("a", "internal"))
        .and_where(path().is_in([
            CLOSE,
            ESCALATE,
            BULK,
            "/rpc/work_task_detail",
            HISTORY,
            SAVE,
            APPLY,
            WITHDRAW,
        ]))
        .take()
}
fn scope() -> SelectStatement {
    let task = |alias, route: &'static str| {
        col(alias, "id")
            .equals(("t", "id"))
            .and(col("a", "path").eq(route))
    };
    Query::select()
        .column(("t", "id"))
        .expr_as(
            Func::coalesce([col("o", "run_id"), col("e", "run_id")]),
            "run_id",
        )
        .column(("r", "organisation_id"))
        .expr_as(
            col("a", "jobs")
                .or(col("a", "id").is_in([col("t", "creator_id"), col("t", "assignee_id")])),
            "can_update",
        )
        .column(("a", "path"))
        .from_as(("private", ACTOR), "a")
        .join_as(
            InnerJoin,
            ("private", "work_visible"),
            "t",
            col("t", "id").equals(("a", "task_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "work_closeout"),
            "o",
            task("o", CLOSE),
        )
        .join_as(
            LeftJoin,
            ("private", "work_escalations"),
            "e",
            task("e", ESCALATE),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id").equals(("o", "run_id")),
        )
        .and_where(
            col("a", "path")
                .is_in([BULK, HISTORY])
                .or(col("o", "id").is_not_null())
                .or(col("e", "id").is_not_null()),
        )
        .take()
}
fn history() -> SelectStatement {
    Query::select()
        .columns(["id", "created_at", "before_state", "after_state"].map(|k| ("h", k)))
        .from_as(("private", SCOPE), "t")
        .join_as(
            InnerJoin,
            ("private", "work_task_history"),
            "h",
            col("h", "task_id").equals(("t", "id")),
        )
        .and_where(col("t", "path").eq(HISTORY))
        .take()
}
fn templates() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(true), "owned")
        .from_as(("private", ACTOR), "a")
        .join_as(
            InnerJoin,
            ("private", "work_task_templates"),
            "w",
            col("w", "creator_id").equals(("a", "id")),
        )
        .and_where(col("a", "path").eq(SAVE))
        .take()
}
fn gate(view: &'static str, condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", view))
            .and_where(condition)
            .take(),
    )
}
fn pair(source: [&'static str; 2], fields: [&'static str; 2]) -> Expr {
    Expr::tuple(source.map(Expr::col)).in_subquery(
        Query::select()
            .columns(fields)
            .from(("private", ACTOR))
            .take(),
    )
}
fn applicable() -> Expr {
    let own = col("work_task_templates", "creator_id").equals(("a", "id"));
    let shared = col("work_task_templates", "shared").and(col("a", "staff"));
    Expr::col("archived").not().and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", ACTOR), "a")
            .and_where(col("a", "template_id").equals(("work_task_templates", "id")))
            .and_where(own.or(shared))
            .take(),
    ))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let route = |r: &'static str| gate(ACTOR, Expr::col("path").eq(r));
    let active = || Expr::col("archived_at").is_null();
    let actor = || Expr::col("actor_id").eq(uid());
    let defs = [
        (
            "profile",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "run",
            "id",
            "public.course_runs",
            member("id", SCOPE, "run_id").and(active()),
            "select,update(id)",
        ),
        (
            "platform",
            "enabled",
            "private.platform_lms_settings",
            Expr::col("singleton").and(Expr::col("enabled")),
            "select,update(enabled)",
        ),
        (
            "company",
            "id",
            "public.organisations",
            member("id", SCOPE, "organisation_id").and(active()),
            "select,update(id)",
        ),
        (
            "premium",
            "organisation_id",
            "private.company_premium_settings",
            member("organisation_id", SCOPE, "organisation_id")
                .and(Expr::col("enabled"))
                .and(Expr::col("activation")),
            "select,update(organisation_id)",
        ),
    ];
    c.install_built(
        "workflow_closeout_",
        gate(SCOPE, Expr::col("path").eq(CLOSE)),
        &defs,
    )?;
    let defs = [(
        "task",
        "id",
        "private.work_tasks",
        filtered_member(
            "id",
            SCOPE,
            "id",
            Expr::col("can_update").or(Expr::col("path").eq(BULK)),
        ),
        "select,update(id)",
    )];
    c.install_built(
        "workflow_update_",
        gate(ACTOR, Expr::col("path").is_in([CLOSE, ESCALATE, BULK])),
        &defs,
    )?;
    let defs = [(
        "row",
        "id,creator_id,title,shared,archived,items,version",
        "private.work_task_templates",
        pair(["id", "creator_id"], ["template_id", "id"])
            .and(Expr::col("shared").not().or(gate(ACTOR, Expr::col("jobs"))))
            .or(Expr::col("id")
                .eq(setting_uuid("luminovia.workflow_template"))
                .and(Expr::col("shared"))
                .and(gate(ACTOR, Expr::col("jobs")))),
        "select,insert(id,creator_id,title,shared,archived,items),update(title,shared,archived,items,version)",
    )];
    c.install_built("workflow_template_write_", route(SAVE), &defs)?;
    let defs = [
        (
            "row",
            "id,items,version",
            "private.work_task_templates",
            applicable(),
            "select,update(id)",
        ),
        (
            "receipt",
            "user_id,client_id,template_id,template_version,task_ids",
            "private.work_template_runs",
            pair(["user_id", "client_id"], ["id", "request_id"]),
            "select,insert",
        ),
    ];
    c.install_built("workflow_template_apply_", route(APPLY), &defs)?;
    let defs = [
        (
            "row",
            "id,body,deleted_at,version,updated_at",
            "private.resource_comments",
            Expr::col("author_id").eq(uid()).and(member(
                "id",
                "comment_resource_scope",
                "comment_id",
            )),
            "select,update(body,deleted_at,version,updated_at)",
        ),
        (
            "revision",
            "comment_id,version,actor_id,previous_body,action",
            "private.resource_comment_revisions",
            actor()
                .and(Expr::col("action").eq("withdraw"))
                .and(filtered_member(
                    "comment_id",
                    "workflow_comment_row",
                    "id",
                    Expr::col("deleted_at").is_null(),
                )),
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id",
            "public.audit_events",
            actor()
                .and(Expr::col("action").eq("comment.withdrawn"))
                .and(filtered_member(
                    "resource_id",
                    "workflow_comment_row",
                    "id",
                    Expr::col("deleted_at").is_not_null(),
                )),
            "insert",
        ),
    ];
    c.install_built("workflow_comment_", route(WITHDRAW), &defs)?;
    Ok(())
}
