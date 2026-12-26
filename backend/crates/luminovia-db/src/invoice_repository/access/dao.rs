//! Caller, installation and grants must be read from one snapshot. Both
//! invoice relations must have RLS enabled for the effective role.
use super::PgConnection;
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{auth_uid, statement, text, uuid},
    period::visit_limited,
};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{Error, postgres::PgRow};

fn actor(q: &mut SelectStatement, id: &str) {
    q.and_where(
        Expr::from(Func::cust("pg_catalog.current_user"))
            .cast_as("text")
            .eq("authenticated"),
    )
    .and_where(Expr::col(("a", "id")).eq(uuid(id)))
    .and_where(Expr::col(("a", "id")).eq(auth_uid()));
}

pub(super) async fn support(db: &mut PgConnection, id: &str) -> Result<bool, Error> {
    let mut q = Query::select();
    q.column("id")
        .from_as(("private", "academy_support_actor"), "a");
    actor(&mut q, id);
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn grant(permission: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .column("permission")
            .from(("private", "reader_grants"))
            .and_where(text("permission").eq(permission))
            .take(),
    )
}

pub(super) async fn identity(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.columns([("a", "operational"), ("a", "participant"), ("a", "guest")]);
    let installation = "reader_installation";
    q.columns([(installation, "edition"), (installation, "enabled")]);
    for name in ["modules", "starts_at", "expires_at", "grace_until"] {
        q.expr_as(Expr::col((installation, name)).cast_as("text"), name);
    }
    let staff = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(text("role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    q.columns([
        (installation, "licensed_release"),
        (installation, "installed_release"),
    ])
    .expr_as(Expr::exists(staff), "teacher")
    .expr_as(grant("jobs.manage"), "jobs")
    .expr_as(grant("finance.manage"), "finance")
    .from_as(("private", "reader_identity"), "a")
    .cross_join(("private", installation));
    protected_actor(&mut q, id);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn visit_release_inputs(
    db: &mut PgConnection,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let effective_mode: Expr = Expr::case(
        Expr::col("mode")
            .is_not_null()
            .and(Expr::col("mode").ne("inherit")),
        Expr::col("mode"),
    )
    .finally(Expr::col("default_mode"))
    .into();
    let has_hours = Expr::col("mode")
        .is_not_null()
        .and(Expr::col("mode").ne("inherit"))
        .and(Expr::col("lead_hours").is_not_null())
        .or(Expr::col("default_hours").is_not_null());
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["default_mode", "default_hours", "mode", "lead_hours"])
            .from(("private", "reader_release_inputs_v2"))
            .and_where(
                effective_mode
                    .clone()
                    .eq("on_confirmation")
                    .or(effective_mode.eq("scheduled").and(has_hours)),
            )
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

fn protected_actor(q: &mut SelectStatement, id: &str) {
    actor(q, id);
    for target in ["public.invoices", "public.payment_records"] {
        q.and_where(Expr::from(
            Func::cust("pg_catalog.row_security_active")
                .arg(Expr::val(target).cast_as("text").cast_as("regclass")),
        ));
    }
}

pub(in crate::invoice_repository) async fn sign_in(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.columns([
        "password_pending",
        "privileged",
        "admitted",
        "operational",
        "participant",
        "guest",
    ])
    .from_as(("private", "portal_sign_in"), "a");
    protected_actor(&mut q, id);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
