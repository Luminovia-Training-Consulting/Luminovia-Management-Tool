//! LTI tool registration and operation authorization projections.
use crate::commands::setting;
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn source(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn tool() -> SelectStatement {
    let tokens = source("private", "lti_service_tokens", "k")
        .and_where(c("k", "registration_id").equals(("t", "id")))
        .and_where(c("k", "registration_version").equals(("t", "version")))
        .and_where(c("k", "token_hash").equals(("c", "proof")))
        .and_where(c("k", "expires_at").gt(sea_query::Func::cust("statement_timestamp")))
        .and_where(
            c("c", "op")
                .eq("roster")
                .and(c("t", "nrps_enabled"))
                .and(
                    Expr::val(
                        "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly",
                    )
                    .eq(PgFunc::any(c("k", "scopes"))),
                )
                .or(c("t", "ags_enabled").and(
                    c("c", "op")
                        .is_in(["read", "list"])
                        .and(
                            Expr::val(
                                "https://purl.imsglobal.org/spec/lti-ags/scope/lineitem.readonly",
                            )
                            .eq(PgFunc::any(c("k", "scopes"))),
                        )
                        .or(c("c", "op")
                            .is_in(["create", "update", "delete", "read", "list"])
                            .and(
                                Expr::val("https://purl.imsglobal.org/spec/lti-ags/scope/lineitem")
                                    .eq(PgFunc::any(c("k", "scopes"))),
                            ))
                        .or(c("c", "op").eq("score").and(
                            Expr::val("https://purl.imsglobal.org/spec/lti-ags/scope/score")
                                .eq(PgFunc::any(c("k", "scopes"))),
                        ))
                        .or(c("c", "op").eq("results").and(
                            Expr::val(
                                "https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly",
                            )
                            .eq(PgFunc::any(c("k", "scopes"))),
                        )),
                )),
        )
        .take();
    let operation = c("c", "op");
    let deployment = c("c", "deployment");
    let matching = c("t", "id").equals(("c", "deployment"));
    let lookup = operation
        .clone()
        .eq("lookup")
        .and(c("t", "client_id").eq(setting("luminovia.lti_client")))
        .and(deployment.is_null().or(matching.clone()));
    let service = matching.and(
        operation
            .clone()
            .eq("issue")
            .or(operation
                .eq("receive")
                .and(c("t", "deep_link_uri").is_not_null()))
            .or(Expr::exists(tokens)),
    );
    let allowed = source("private", "lw_course", "c")
        .and_where(c("c", "id").equals(("t", "run_id")))
        .and_where(lookup.or(service))
        .take();
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "run_id"),
            ("t", "version"),
            ("t", "context_id"),
            ("t", "target_uri"),
            ("t", "deep_link_uri"),
            ("t", "ags_enabled"),
            ("t", "nrps_enabled"),
            ("t", "tool_public_key"),
            ("t", "registration_scopes"),
        ])
        .from_as(("private", "lti_course_registrations"), "t")
        .and_where(c("t", "active"))
        .and_where(c("t", "tool_public_key").is_not_null())
        .and_where(Expr::exists(allowed))
        .take()
}

pub(super) fn authorized() -> SelectStatement {
    Query::select()
        .column(("c", sea_query::Asterisk))
        .column(("t", "version"))
        .from_as(("private", "lw_tool"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lw_course"),
            "c",
            c("c", "id")
                .equals(("t", "run_id"))
                .and(c("c", "deployment").equals(("t", "id"))),
        )
        .and_where(c("c", "op").ne("lookup"))
        .take()
}
