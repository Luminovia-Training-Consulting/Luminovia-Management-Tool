//! Operations plans require a restricted projection for archived presets,
//! explicit company contact selections and privately owned workflows.
use super::{Projection, commands::Commands};
use crate::commands::{member, path, scalar_field, uid};
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_ops_actor", actor()),
    built_view!("plan_ops_dispatch", dispatch()),
    built_view!("plan_ops_presets", presets()),
    built_view!("plan_ops_templates", templates(false)),
    built_view!("plan_ops_owned_templates", templates(true)),
];

fn actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "courses"), ("a", "jobs")])
        .from_as(("private", "work_actor"), "a")
        .and_where(Expr::col(("a", "internal")))
        .and_where(path().eq("/rpc/platform_json_plan"))
        .take()
}

fn actor_gate(filter: Option<Expr>) -> Expr {
    let mut query = Query::select();
    query.expr(Expr::val(1)).from(("private", "plan_ops_actor"));
    if let Some(filter) = filter {
        query.and_where(filter);
    }
    Expr::exists(query)
}

fn dispatch() -> SelectStatement {
    let membership = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "dashboard_memberships"), "m")
        .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
        .take();
    Query::select()
        .column(("o", "id"))
        .expr_as(Expr::col(("c", "id")), "contact_id")
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "plan_ops_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_dispatch_settings"),
            "s",
            Expr::col(("s", "organisation_id")).equals(("o", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisation_contacts"),
            "c",
            Expr::col(("c", "organisation_id"))
                .equals(("o", "id"))
                .and(Expr::col(("c", "id")).equals(("s", "contact_id")))
                .and(Expr::col(("c", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(
            Expr::col(("a", "jobs"))
                .or(grant("organisations.manage"))
                .or(Expr::exists(membership)),
        )
        .take()
}

fn presets() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "organisation_id"),
            ("p", "name"),
            ("p", "config"),
            ("p", "revision"),
        ])
        .expr_as(Expr::col(("p", "archived_at")).is_not_null(), "archived")
        .from_as(("private", "training_operational_presets"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "work_clients"),
            "c",
            Expr::col(("c", "id")).equals(("p", "organisation_id")),
        )
        .and_where(actor_gate(Some(Expr::col("courses"))))
        .take()
}

fn templates(owned: bool) -> SelectStatement {
    let mut query = Query::select();
    if owned {
        query.expr_as(Expr::val(true), "owned");
    } else {
        query
            .columns([
                ("w", "id"),
                ("w", "version"),
                ("w", "title"),
                ("w", "shared"),
                ("w", "archived"),
                ("w", "items"),
            ])
            .and_where(
                Expr::col(("w", "shared"))
                    .not()
                    .or(Expr::col(("a", "jobs"))),
            );
    }
    query
        .from_as(("private", "work_task_templates"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_ops_actor"),
            "a",
            Expr::col(("a", "id")).equals(("w", "creator_id")),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "plan_ops_",
        actor_gate(None),
        &[
            (
                "course_lock",
                "id",
                "public.course_runs",
                Expr::col("archived_at")
                    .is_null()
                    .and(scalar_field("plan_ops_actor", "courses")),
                "select,update(id)",
            ),
            (
                "company_lock",
                "id",
                "public.organisations",
                member("id", "plan_ops_dispatch", "id"),
                "select,update(id)",
            ),
            (
                "workflow",
                "id,creator_id,title,shared,archived,items,version",
                "private.work_task_templates",
                Expr::col("creator_id").eq(uid()).and(
                    Expr::col("shared")
                        .not()
                        .or(scalar_field("plan_ops_actor", "jobs")),
                ),
                "select,insert(creator_id,title,shared,archived,items),\
                update(title,shared,archived,items,version)",
            ),
        ],
    )
}

#[test]
fn shared_workflows_remain_owner_scoped() {
    use sea_query::PostgresQueryBuilder;
    let sql = templates(false).to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""a"."id" = "w"."creator_id""#));
    assert!(sql.contains(r#"(NOT "w"."shared") OR "a"."jobs""#));
}
