use super::{ADD, EDIT, LIST, MODERATE, WITHDRAW, col};
use crate::{
    commands::{path, setting, setting_uuid},
    knowledge::template_client,
    reader_scope::{grant, teaching_role},
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType, WithClause,
};

// On edits, infer the target only from the pinned comment, never from
// caller-supplied resource metadata.
fn requested() -> SelectStatement {
    let mutation = path().is_in([EDIT, MODERATE, WITHDRAW]);
    let kind = Expr::case(col("c", "job_id").is_not_null(), "job").finally("template");
    let id: Expr = Expr::case(mutation.clone(), col("c", "id")).into();
    Query::select()
        .expr_as(col("a", "id"), "actor_id")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(teaching_role(), "teacher")
        .expr_as(id, "comment_id")
        .expr_as(
            Expr::case(mutation.clone(), kind).finally(setting("luminovia.comment_kind")),
            "kind",
        )
        .expr_as(
            Expr::case(
                mutation.clone(),
                Func::coalesce([col("c", "job_id"), col("c", "template_id")]),
            )
            .finally(setting_uuid("luminovia.comment_resource")),
            "resource_id",
        )
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "resource_comments"),
            "c",
            mutation.and(col("c", "id").eq(setting_uuid("luminovia.comment_id"))),
        )
        .and_where(col("a", "operational"))
        .and_where(col("i", "edition").eq("internal"))
        .and_where(path().is_in([LIST, "/rpc/comment_context", ADD, EDIT, MODERATE, WITHDRAW]))
        .take()
}

fn assigned() -> Expr {
    let blocked = Query::select()
        .expr(1)
        .from_as(("private", "reader_company_blocks"), "b")
        .and_where(col("b", "organisation_id").equals(("r", "organisation_id")))
        .take();
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "course_run_id").equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "job_id")
                    .equals(("j", "id"))
                    .and(col("c", "lecturer_id").equals(("a", "actor_id")))
                    .and(col("c", "status").eq("confirmed")),
            )
            .and_where(col("r", "template_id").equals(("t", "id")))
            .and_where(
                col("t", "owner_organisation_id")
                    .is_null()
                    .or(col("r", "organisation_id").equals(("t", "owner_organisation_id"))),
            )
            .and_where(Expr::exists(blocked).not())
            .take(),
    )
}

fn target(kind: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .columns([("a", "actor_id"), ("a", "comment_id"), ("a", "kind")])
        .expr_as(col(alias, "id"), "resource_id")
        .from_as("requested", "a")
        .join_as(
            InnerJoin,
            ("public", table),
            alias,
            col("a", "kind")
                .eq(kind)
                .and(col(alias, "id").equals(("a", "resource_id"))),
        )
        .take()
}

pub(super) fn resource() -> SelectStatement {
    let cte = CommonTableExpression::new()
        .table_name("requested")
        .query(requested())
        .to_owned();
    let templates = target("template", "course_templates", "t")
        .expr_as(col("t", "archived_at").is_not_null(), "archived")
        .expr_as(col("a", "courses"), "moderator")
        .and_where(
            col("a", "courses").or(col("a", "teacher").and(template_client().or(assigned()))),
        )
        .take();
    target("job", "jobs", "j")
        .expr_as(col("j", "status").eq("archived"), "archived")
        .expr_as(col("a", "jobs"), "moderator")
        .join_as(
            InnerJoin,
            ("private", "reader_visible_jobs"),
            "v",
            col("v", "id").equals(("j", "id")),
        )
        .and_where(col("a", "jobs").or(col("a", "teacher")))
        .union(UnionType::All, templates)
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}
