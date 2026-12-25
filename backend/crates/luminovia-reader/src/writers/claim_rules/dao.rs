//! SeaQuery builders and view DDL templates for `claim_rules`.
use crate::commands::setting_uuid;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    PostgresQueryBuilder, Query, SelectStatement, UnionType, WithClause,
};
use std::io::{self, Write};

// Keep the previous reader statements in the exact allowlists while rolling
// out the matching backend. The surrounding role, route and actor checks
// still apply to every statement.
pub(super) const LEGACY_WINDOWS_HASH: &str =
    "6d97f942477a8bde15f18f63a87f1eef0cfd1c554d7aeb56fe23a15e96660648";
pub(super) const LEGACY_JOB_LOCK_HASH: &str =
    "7745c7dff4479db7aefd2765e3a067e413c194d0a610490bd7dc4cbc9b5d30a8";

// Compare bytes independently of the database collation. Only the installer
// supplies the backend statement and the previous release's reviewed digest.
pub(super) fn pinned(statement: &str, previous: &'static str) -> io::Result<Expr> {
    if statement.is_empty()
        || previous.len() != 64
        || !previous.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(io::Error::other("invalid claim reader signature"));
    }
    let bytes = |value: Expr| -> Expr {
        Func::cust("pg_catalog.convert_to")
            .arg(value)
            .arg("UTF8")
            .into()
    };
    let current = bytes(Func::cust("pg_catalog.current_query").into());
    let digest: Expr = Func::cust("pg_catalog.sha256").arg(current.clone()).into();
    let expected = Func::cust("pg_catalog.decode").arg(previous).arg("hex");
    Ok(current
        .eq(bytes(Expr::val(statement)))
        .or(digest.eq(expected)))
}

// Preserve one row per start or previous end. The application folds these
// into time limits while streaming. An ordinary offer still needs one facts
// row when neither branch has any matching sessions.
fn bounds() -> SelectStatement {
    let absent = || Expr::val(Option::<String>::None).cast_as("timestamptz");
    let prior = Query::select()
        .expr(absent())
        .column(("s", "ends_at"))
        .from_as(("private", "training_block_imports"), "prev")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("prev", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("f", "training")))
        .and_where(Expr::col(("prev", "organisation_id")).equals(("f", "organisation_id")))
        .and_where(Expr::col(("prev", "module_key")).equals(("f", "module_key")))
        .and_where(Expr::col(("prev", "job_id")).not_equals(("f", "job")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("f", "person")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take();
    Query::select()
        .column(("s", "starts_at"))
        .expr_as(absent(), "prior_end")
        .from_as(("public", "job_sessions"), "s")
        .and_where(Expr::col(("f", "training")))
        .and_where(Expr::col(("s", "job_id")).equals(("f", "job")))
        .union(UnionType::All, prior)
        .take()
}

fn windows(pin: Expr) -> SelectStatement {
    let facts = Query::select()
        .column(sea_query::Asterisk)
        .from(("private", "claim_rule_context"))
        .and_where(pin)
        .take();
    let cte = CommonTableExpression::new()
        .table_name("facts")
        .materialized(true)
        .query(facts)
        .to_owned();
    Query::select()
        .columns(
            [
                "rejected",
                "blocked",
                "accepted",
                "internal_course",
                "own_lecturers_only",
                "direct_staffing",
                "roster",
                "status",
                "state",
                "audience",
                "selection_ends_at",
                "invited",
                "training",
                "authorized_publication",
                "provisional",
                "claim_deadline",
                "qualification",
                "self_teacher",
                "manager",
                "approved",
                "commissioned",
                "occupied",
            ]
            .map(|field| ("f", field)),
        )
        .columns([("bounds", "starts_at"), ("bounds", "prior_end")])
        .from_as("facts", "f")
        .join_lateral(LeftJoin, bounds(), "bounds", Expr::val(true))
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}

fn locked_job(pin: Expr) -> SelectStatement {
    let context = Query::select()
        .expr(Expr::val(1))
        .from(("private", "claim_rule_context"))
        .take();
    Query::select()
        .column("id")
        .from(("public", "jobs"))
        .and_where(Expr::col("id").eq(setting_uuid("luminovia.claim_job")))
        .and_where(pin)
        .and_where(Expr::exists(context))
        .take()
}

/// Emit the claim rule context, windows, and locked_job views.
pub(super) fn write_views(
    out: &mut impl Write,
    context: &str,
    windows_stmt: &str,
    job_lock_stmt: &str,
) -> io::Result<()> {
    let windows =
        windows(pinned(windows_stmt, LEGACY_WINDOWS_HASH)?).to_string(PostgresQueryBuilder);
    let job_lock =
        locked_job(pinned(job_lock_stmt, LEGACY_JOB_LOCK_HASH)?).to_string(PostgresQueryBuilder);
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        r#"create or replace view private.claim_rule_context with (security_barrier=true) as
 {context};
 revoke all on private.claim_rule_context from public,anon,service_role,authenticated;
 create or replace view private.claim_rule_windows with(security_barrier=true) as
 {windows};
 revoke all on private.claim_rule_windows from public,anon,service_role,authenticated;
 grant select on private.claim_rule_windows to authenticated;
 create or replace view private.claim_rule_locked_job with(security_barrier=true) as
 {job_lock}
 with local check option;
 revoke all on private.claim_rule_locked_job from public,anon,service_role,authenticated;
 grant select,update(id) on private.claim_rule_locked_job to authenticated;"#
    )
}
