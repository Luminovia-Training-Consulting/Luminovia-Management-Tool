//! Transaction-local identity and serialization for the isolated enquiry fixture.
use sea_query::{Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query};

fn uuid(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("uuid")
}

pub(super) fn claims(actor: &str, tag: &str) -> super::Statement {
    let jwt = serde_json::json!({"sub":actor, "aal":"aal1", "role":"authenticated"});
    let local = |key: &'static str, value: String| {
        Func::cust("pg_catalog.set_config")
            .arg(key)
            .arg(value)
            .arg(true)
    };
    Query::select()
        .expr(local("request.jwt.claims", jwt.to_string()))
        .expr(local("application_name", tag.to_owned()))
        .build(PostgresQueryBuilder)
}

pub(super) fn profile(actor: &str) -> super::Statement {
    Query::select()
        .column("id")
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(uuid(actor)))
        .and_where(Expr::col("active").eq(true))
        .lock(LockType::Share)
        .build(PostgresQueryBuilder)
}

pub(super) fn permission() -> super::Statement {
    Query::select()
        .expr(Func::cust("private.has_permission").arg("organisations.manage"))
        .build(PostgresQueryBuilder)
}

pub(super) fn actor_lock(actor: &str) -> super::Statement {
    // Match the canonical text of auth.uid() even for uppercase UUID inputs.
    let key = Func::cust("pg_catalog.concat")
        .arg(Expr::val("enquiry-actor:").cast_as("text"))
        .arg(uuid(actor).cast_as("text"));
    let hash = Func::cust("pg_catalog.hashtextextended")
        .arg(key)
        .arg(0_i64);
    Query::select()
        .expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(hash))
        .build(PostgresQueryBuilder)
}

pub(super) fn enquiry(id: &str) -> super::Statement {
    Query::select()
        .column("version")
        .from(("private", "website_enquiries"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .lock(LockType::Update)
        .build(PostgresQueryBuilder)
}

pub(super) fn previous(actor: &str, request: &str) -> super::Statement {
    Query::select()
        .expr(
            Func::cust("pg_catalog.jsonb_build_object")
                .arg(Expr::val("signature").cast_as("text"))
                .arg(Expr::col("signature"))
                .arg(Expr::val("attachment").cast_as("text"))
                .arg(Expr::col("attachment_id")),
        )
        .from(("private", "website_enquiry_attachment_requests"))
        .and_where(Expr::col("actor_id").eq(uuid(actor)))
        .and_where(Expr::col("request_id").eq(uuid(request)))
        .build(PostgresQueryBuilder)
}
