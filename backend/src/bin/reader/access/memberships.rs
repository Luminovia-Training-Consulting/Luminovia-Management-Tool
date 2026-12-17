//! Identical membership rules for the dashboard and isolated deletion preview.
//! Only the source of reader-scoped relations changes.
use crate::{commands::uid, reader_scope::Source};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn actor() -> Expr {
    Expr::from(Query::select().expr(uid()).take())
}
fn flag(source: Source, table: &'static str, column: &'static str) -> Expr {
    Expr::from(
        Query::select()
            .column(column)
            .from(source.table(table))
            .take(),
    )
}

pub(super) fn roles(source: Source) -> SelectStatement {
    Query::select()
        .column(("u", "role"))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).eq(actor()))
        .and_where(flag(source, "reader_identity", "operational"))
        .take()
}

pub(super) fn grants(source: Source) -> SelectStatement {
    Query::select()
        .column(("p", "permission"))
        .from_as(("public", "role_permissions"), "p")
        .join_as(
            JoinType::InnerJoin,
            source.table("reader_roles"),
            "r",
            Expr::col(("r", "role")).equals(("p", "role")),
        )
        .take()
}

pub(super) fn organisations(source: Source) -> SelectStatement {
    let client = Query::select()
        .expr(1)
        .from(source.table("reader_roles"))
        .and_where(Expr::col("role").eq("client"))
        .take();
    Query::select()
        .column(("m", "organisation_id"))
        .from_as(("public", "client_organisation_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("m", "organisation_id")),
        )
        .and_where(flag(source, "dashboard_reader", "authorized"))
        .and_where(Expr::exists(client))
        .and_where(Expr::col(("m", "user_id")).eq(actor()))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .take()
}

pub(super) fn clients(source: Source) -> SelectStatement {
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let another = Query::select()
        .expr(1)
        .from_as(source.table("dashboard_memberships"), "other")
        .and_where(Expr::col(("other", "organisation_id")).not_equals(("m", "organisation_id")))
        .take();
    Query::select()
        .column(("m", "organisation_id"))
        .from_as(source.table("dashboard_memberships"), "m")
        .and_where(Expr::exists(internal).not().or(Expr::exists(another).not()))
        .take()
}
