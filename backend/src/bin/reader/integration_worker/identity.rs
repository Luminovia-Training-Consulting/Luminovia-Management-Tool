use crate::commands::{setting, setting_uuid};
use crate::worker_login::worker_session;
use sea_query::JoinType::{CrossJoin, InnerJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn source(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}
pub(super) fn identity(login: &str) -> SelectStatement {
    let now = || Func::cust("statement_timestamp");
    let licence = source("private", "installation_verified_licence", "l")
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "a",
            c("a", "installation_id").equals(("l", "installation_id")),
        )
        .and_where(c("l", "installation_id").equals(("i", "installation_id")))
        .and_where(c("l", "starts_at").lte(now()))
        .and_where(c("l", "expires_at").gt(now()))
        .and_where(
            c("l", "terms")
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(c("a", "release_commit")),
        )
        .take();
    Query::select()
        .columns([("i", "installation_id"), ("i", "edition")])
        .from_as(("private", "installation_identity"), "i")
        .and_where(c("i", "singleton"))
        .and_where(worker_session(login))
        .and_where(c("i", "installation_id").eq(setting_uuid("luminovia.ciw_installation")))
        .and_where(c("i", "edition").eq("internal").or(Expr::exists(licence)))
        .take()
}
pub(super) fn proof() -> Expr {
    // The local setting contains a second digest, never the reusable RPC hash.
    let encoded = Func::cust("encode").arg(c("k", "secret_hash")).arg("hex");
    let digest: Expr = Func::cust("sha256")
        .arg(Func::cust("convert_to").arg(encoded).arg("UTF8"))
        .into();
    let provided = Func::cust("nullif")
        .arg(setting("luminovia.ciw_proof"))
        .arg("");
    digest.eq(Func::cust("decode").arg(provided).arg("hex"))
}
fn permitted(permission: &'static str) -> Expr {
    Expr::exists(
        source("public", "role_permissions", "r")
            .and_where(c("r", "role").equals(("u", "role")))
            .and_where(c("r", "permission").eq(permission))
            .take(),
    )
}
pub(super) fn credential() -> SelectStatement {
    let membership = source("public", "client_organisation_memberships", "m")
        .and_where(c("m", "user_id").equals(("p", "id")))
        .and_where(c("m", "organisation_id").equals(("k", "organisation_id")))
        .and_where(c("m", "removed_at").is_null())
        .take();
    let verified = source("auth", "users", "a")
        .and_where(c("a", "id").equals(("p", "id")))
        .and_where(c("a", "email_confirmed_at").is_not_null())
        .take();
    let role = c("u", "role");
    let internal = c("i", "edition").eq("internal").and(
        role.clone()
            .is_in(["owner", "admin"])
            .or(role
                .clone()
                .eq("management")
                .and(permitted("organisations.manage")))
            .or(role.clone().eq("client").and(Expr::exists(membership))),
    );
    let external = c("i", "edition")
        .ne("internal")
        .and(role.eq("admin"))
        .and(Expr::exists(verified))
        .and(permitted("courses.manage"));
    let authorized = source("public", "user_roles", "u")
        .and_where(c("u", "user_id").equals(("p", "id")))
        .and_where(internal.or(external))
        .take();
    Query::select()
        .columns([
            ("k", "id"),
            ("k", "organisation_id"),
            ("k", "issued_by"),
            ("k", "purpose"),
            ("i", "edition"),
        ])
        .from_as(("private", "company_integration_keys"), "k")
        .join_as(CrossJoin, ("private", "ciw_identity"), "i", Expr::val(true))
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id")
                .equals(("k", "issued_by"))
                .and(c("p", "active")),
        )
        .and_where(c("k", "id").eq(setting_uuid("luminovia.ciw_key")))
        .and_where(c("k", "purpose").eq(setting("luminovia.ciw_purpose")))
        .and_where(c("k", "purpose").is_in(["course-index", "course-report", "course-enrolment"]))
        .and_where(proof())
        .and_where(c("k", "revoked_at").is_null())
        .and_where(c("k", "expires_at").gt(Func::cust("clock_timestamp")))
        .and_where(Expr::exists(authorized))
        .take()
}
