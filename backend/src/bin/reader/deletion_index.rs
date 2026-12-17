//! No mutation, scope predicates or deletion plans are granted to the reader.
//! reader_deletion_* are private intermediates for the three scoped outputs.
use super::{
    Projection,
    commands::{optional_setting, path, uid},
    reader_scope::{any_role, grant, role},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
#[path = "deletion_index/courses.rs"]
mod courses;
#[path = "deletion_index/operations.rs"]
mod operations;
#[path = "deletion_index/resources.rs"]
mod resources;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("deletion_index_actor", actor()),
    built_view!("reader_deletion_courses", courses::rows()),
    built_view!("deletion_index_resources", resources::rows()),
    built_view!("deletion_index_operations", operations::rows()),
];

fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    )
}

fn actor() -> SelectStatement {
    let manager = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["owner", "admin"]))
            .and_where(Expr::col(("p", "permission")).eq("users.manage"))
            .take(),
    );
    let rank = Expr::case(role("admin"), 3)
        .case(role("management"), 2)
        .case(
            any_role(&[
                "lecturer",
                "senior_lecturer",
                "client",
                "guest",
                "participant",
            ]),
            1,
        )
        .finally(0);
    Query::select()
        .column(("a", "id"))
        .expr_as(path(), "route")
        .expr_as(optional_setting("luminovia.deletion_kind"), "kind")
        .expr_as(manager, "manager")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(grant("contracts.manage"), "contracts")
        .expr_as(grant("contracts.read"), "read_contracts")
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("organisations.manage"), "companies")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("chat.moderate"), "moderate")
        .expr_as(role("client"), "client")
        .expr_as(rank, "authority_rank")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::col(("i", "edition")).eq("internal"),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(Expr::col(("a", "id")).eq(uid()))
        .and_where(path().is_in([
            "/rpc/deletion_access",
            "/rpc/deletion_resources",
            "/rpc/deletion_operations",
            "/rpc/deletion_status",
        ]))
        .take()
}
