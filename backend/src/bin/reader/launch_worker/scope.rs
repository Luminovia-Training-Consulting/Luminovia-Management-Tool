use crate::commands::{setting, setting_uuid};
use crate::worker_login::worker_session;
use sea_query::JoinType::{CrossJoin, InnerJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Asterisk, Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn source(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", table), alias)
        .take()
}
pub(super) fn identity(login: &str) -> SelectStatement {
    Query::select()
        .columns(["installation_id", "edition"])
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(worker_session(login))
        .and_where(Expr::col("installation_id").eq(setting_uuid("luminovia.lti_installation")))
        .take()
}
pub(super) fn request() -> SelectStatement {
    let proof = Func::cust("decode")
        .arg(
            Func::cust("nullif")
                .arg(setting("luminovia.lti_proof"))
                .arg(""),
        )
        .arg("hex");
    Query::select()
        .columns([("i", "edition"), ("i", "installation_id")])
        .expr_as(setting("luminovia.lti_operation"), "op")
        .expr_as(setting_uuid("luminovia.lti_deployment"), "deployment")
        .expr_as(proof, "proof")
        .expr_as(setting_uuid("luminovia.lti_item"), "item")
        .expr_as(setting_uuid("luminovia.lti_subject"), "subject")
        .from_as(("private", "lw_identity"), "i")
        .take()
}
pub(super) fn course() -> SelectStatement {
    let edition = c("q", "edition");
    let operation = c("q", "op");
    let platform = source("platform_lms_settings", "s")
        .and_where(c("s", "singleton"))
        .and_where(c("s", "enabled"))
        .take();
    let premium = source("company_premium_settings", "p")
        .and_where(c("p", "organisation_id").equals(("o", "id")))
        .and_where(c("p", "enabled"))
        .and_where(c("p", "activation"))
        .take();
    let internal = edition
        .clone()
        .eq("internal")
        .and(Expr::exists(platform))
        .and(Expr::exists(premium));
    let now = || Func::cust("statement_timestamp");
    let terms = c("l", "terms");
    let modules = terms
        .clone()
        .binary(PgBinOper::GetJsonField, "modules")
        .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let licence = source("installation_verified_licence", "l")
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "a",
            c("a", "installation_id").equals(("l", "installation_id")),
        )
        .and_where(c("l", "installation_id").equals(("q", "installation_id")))
        .and_where(c("l", "starts_at").lte(now()))
        .and_where(c("l", "expires_at").gt(now()))
        .and_where(
            terms
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(c("a", "release_commit")),
        )
        .and_where(Expr::from(Func::coalesce([modules, Expr::val(false)])))
        .take();
    let grant = source("lti_registration_grants", "g")
        .and_where(c("g", "run_id").equals(("c", "id")))
        .and_where(c("g", "token_hash").equals(("q", "proof")))
        .and_where(c("g", "expires_at").gt(Func::cust("clock_timestamp")))
        .take();
    let deployment = c("q", "deployment");
    let matched = deployment.clone().equals(("r", "id"));
    let lookup = operation
        .clone()
        .eq("lookup")
        .and(c("r", "client_id").eq(setting("luminovia.lti_client")))
        .and(deployment.is_null().or(matched.clone()));
    let registered = source("lti_course_registrations", "r")
        .and_where(c("r", "run_id").equals(("c", "id")))
        .and_where(c("r", "active"))
        .and_where(c("r", "tool_public_key").is_not_null())
        .and_where(lookup.or(operation.clone().ne("lookup").and(matched)))
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "organisation_id")])
        .column(("q", Asterisk))
        .from_as(("private", "lw_request"), "q")
        .join_as(CrossJoin, ("public", "course_runs"), "c", Expr::val(true))
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            c("o", "id")
                .equals(("c", "organisation_id"))
                .and(c("o", "archived_at").is_null()),
        )
        .and_where(c("c", "archived_at").is_null())
        .and_where(internal.or(edition.ne("internal").and(Expr::exists(licence))))
        .and_where(
            operation
                .clone()
                .eq("register")
                .and(Expr::exists(grant))
                .or(operation.ne("register").and(Expr::exists(registered))),
        )
        .take()
}
