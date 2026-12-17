//! Notification ownership is independent of permission to open a target.
//! Read-state changes can touch only this actor's rows.
use super::{Projection, commands::Commands};
#[path = "inbox/general.rs"]
mod general;
pub(super) use general::GENERAL;
#[path = "inbox/replacement.rs"]
mod replacement;
pub(super) use replacement::REPLACEMENTS;
#[path = "inbox/assignments.rs"]
mod assignments;
pub(super) use assignments::ASSIGNMENTS;
#[path = "inbox/learning.rs"]
mod learning;
use crate::{
    commands::{scalar_field, uid},
    reader_scope::grant as permission,
};
pub(super) use learning::LEARNING;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("notice_actor", actor()),
    built_view!("notice_items", items()),
];

fn actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "participant"),
            ("i", "edition"),
            ("p", "locale"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .take()
}
fn items() -> SelectStatement {
    Query::select()
        .columns(["id", "kind", "resource_id", "created_at", "read_at"])
        .from(("public", "notifications"))
        .and_where(Expr::col("user_id").eq(scalar_field("notice_actor", "id")))
        .take()
}
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let scope = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "notice_actor"))
            .take(),
    );
    access.install_built(
        "notice_write_",
        scope,
        &[
            (
                "items",
                "id,read_at",
                "public.notifications",
                Expr::col("user_id").eq(uid()),
                "select,update(read_at)",
            ),
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
        ],
    )
}

#[test]
fn notice_writes_expose_only_read_state() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("writer"))).unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(
        sql.contains(
            "grant select,update(read_at) on private.notice_write_items to authenticated;"
        )
    );
    assert!(sql.contains(r#""user_id" = auth.uid()"#));
    assert!(!sql.contains("resource_id"));
}
