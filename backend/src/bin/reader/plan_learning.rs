//! Private links and notes are available only while locking the original
//! row. A plan snapshot contains the editable fields and native revision.
use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

use crate::commands::{Commands, member, path, setting_uuid};
use crate::plan::authorized_role;
use crate::reader_scope::grant;

fn plan_learning_scope() -> SelectStatement {
    let internal = Query::select()
        .expr(Expr::col("edition").eq("internal"))
        .from(("private", "reader_installation"))
        .take();
    Query::select()
        .column(("a", "id"))
        .expr_as(setting_uuid("luminovia.plan_learning_target"), "target")
        .expr_as(grant("organisations.manage"), "contacts")
        .from_as(("private", "reader_identity"), "a")
        .and_where(Expr::col(("a", "operational")))
        .and_where(Expr::from(internal))
        .and_where(path().eq("/rpc/platform_json_plan"))
        .and_where(authorized_role())
        .take()
}

fn plan_learning_class() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "organisation_id"), ("c", "name")])
        .expr_as(Expr::col(("c", "xmin")).cast_as("text"), "revision")
        .from_as(("private", "plan_learning_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_classes"),
            "c",
            Expr::col(("c", "id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "class_directory"),
            "d",
            Expr::col(("d", "id"))
                .equals(("c", "organisation_id"))
                .and(Expr::col(("d", "enabled"))),
        )
        .take()
}

fn plan_learning_contact() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "name"),
            ("c", "position"),
            ("c", "email"),
            ("c", "phone"),
            ("c", "archived_at"),
        ])
        .expr_as(Expr::col(("c", "xmin")).cast_as("text"), "revision")
        .from_as(("private", "plan_learning_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisation_contacts"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("a", "contacts"))),
        )
        .take()
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_learning_scope", plan_learning_scope()),
    built_view!("plan_learning_class", plan_learning_class()),
    built_view!("plan_learning_contact", plan_learning_contact()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "plan_learning_lock_",
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "plan_learning_scope"))
                .take(),
        ),
        &[
            (
                "class",
                "id,organisation_id,meeting_url",
                "private.course_classes",
                member("id", "plan_learning_class", "id"),
                "select,update(id)",
            ),
            (
                "contact",
                "id,organisation_id,notes",
                "public.organisation_contacts",
                member("id", "plan_learning_contact", "id"),
                "select,update(id)",
            ),
        ],
    )
}

#[test]
fn learning_scope_preserves_scalar_edition_and_row_revision() {
    use sea_query::PostgresQueryBuilder;
    let scope = plan_learning_scope().to_string(PostgresQueryBuilder);
    assert!(
        scope.contains(r#"SELECT "edition" = 'internal' FROM "private"."reader_installation""#)
    );
    assert!(scope.contains("organisations.manage"));
    let contacts = plan_learning_contact().to_string(PostgresQueryBuilder);
    assert!(contacts.contains(r#""c"."xmin""#));
    assert!(contacts.contains(r#""a"."contacts""#));
}
