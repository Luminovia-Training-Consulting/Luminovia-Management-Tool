//! Notification grants use the exact saved LMS row and its current authorized
//! course scope. Recipient groups carry only identifiers.
use super::{Projection, commands::Commands};
#[path = "learning_notices/hooks.rs"]
mod hooks;
pub(super) use hooks::{install, trigger_pins};

use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};
#[path = "learning_notices/extra.rs"]
mod extra;
#[path = "learning_notices/recipients.rs"]
mod recipients;
#[path = "learning_notices/request.rs"]
mod request;
#[path = "learning_notices/scope.rs"]
mod scope;
#[path = "learning_notices/workspace.rs"]
mod workspace;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "learning_notice_request",
        request::learning_notice_request()
    ),
    built_view!("learning_notice_scope", scope::learning_notice_scope()),
    built_view!(
        "learning_notice_workspace_facts",
        workspace::learning_notice_workspace_facts()
    ),
    built_view!("learning_notice_recipients", learning_notice_recipients()),
];

fn learning_notice_recipients() -> SelectStatement {
    recipients::workspace()
        .union(UnionType::All, extra::weighted())
        .union(UnionType::All, extra::exam())
        .union(UnionType::All, extra::enrolled())
        .union(UnionType::All, extra::assigned())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let scope = Query::select()
        .expr(1)
        .from(("private", "learning_notice_scope"))
        .take();
    let recipients = Query::select()
        .columns(["user_id", "kind", "resource_id"])
        .from(("private", "learning_notice_recipients"))
        .take();
    c.install_built(
        "learning_notice_",
        Expr::exists(scope),
        &[(
            "write",
            "user_id,kind,resource_id,created_at,read_at",
            "public.notifications",
            Expr::tuple([
                Expr::col("user_id"),
                Expr::col("kind"),
                Expr::col("resource_id"),
            ])
            .in_subquery(recipients),
            "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
        )],
    )
}

#[test]
fn notice_recipients_deduplicate_workspace_groups_and_keep_exact_row_gates() {
    use sea_query::PostgresQueryBuilder;
    let recipients = learning_notice_recipients().to_string(PostgresQueryBuilder);
    assert_eq!(recipients.matches(" UNION ALL ").count(), 4);
    assert_eq!(recipients.matches(" UNION ").count(), 7);
    assert!(recipients.contains("LIMIT 1 OFFSET 1"));
    assert!(recipients.contains(r#""t"."released_by" = "a"."actor""#));
    assert!(recipients.contains(r#""pref"."job_updates""#));
    let workspace = workspace::learning_notice_workspace_facts().to_string(PostgresQueryBuilder);
    assert_eq!(workspace.matches(" UNION ALL ").count(), 5);
    assert!(workspace.contains(r#""r"."version_id" = "a"."row_id""#));
    assert!(workspace.contains(r#""r"."audience" = "a"."qualifier""#));
}
