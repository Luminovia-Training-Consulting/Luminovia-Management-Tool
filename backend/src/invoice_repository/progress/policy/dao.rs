use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn assignments(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("title")
            .from(("private", "progress_assignments"))
            .order_by("title", sea_query::Order::Asc)
            .order_by("id", sea_query::Order::Asc),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn enrolment_version(db: &mut PgConnection) -> Result<Option<Option<i32>>> {
    let (s, a) = statement(
        Query::select()
            .column("course_completion_policy_version")
            .from(("private", "progress_set_enrolment"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn has_certificate(db: &mut PgConnection) -> Result<bool> {
    let sub = Query::select()
        .column("user_id")
        .from(("private", "progress_certificates"))
        .and_where(Expr::col("revoked_at").is_null())
        .take();
    let (s, a) = statement(Query::select().expr(Expr::exists(sub)));
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
pub(super) async fn publish(
    db: &mut PgConnection,
    run: &str,
    revision: i32,
    percent: i32,
    assignment: Option<String>,
    pin: Option<i32>,
    competency: Option<String>,
    level: Option<String>,
    require: bool,
    target: Option<String>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "progress_set_policy"))
            .columns([
                "run_id",
                "version",
                "attendance_percent",
                "assignment_id",
                "competency_pin",
                "competency_id",
                "minimum_level_id",
                "lecturer_verification",
                "target_at",
                "created_by",
            ])
            .values_panic([
                uuid(run),
                Expr::val(revision),
                Expr::val(percent),
                Expr::val(assignment).cast_as("text").cast_as("uuid"),
                Expr::val(pin),
                Expr::val(competency).cast_as("text").cast_as("uuid"),
                Expr::val(level).cast_as("text").cast_as("uuid"),
                Expr::val(require),
                Expr::val(target)
                    .cast_as("text")
                    .cast_as("timestamptz"),
                sea_query::Func::cust("auth.uid").into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn decision(
    db: &mut PgConnection,
    run: &str,
    user: &str,
    policy: i32,
    kind: &str,
    revision: i32,
    accepted: bool,
    reason: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "progress_set_verification"))
            .columns([
                "run_id",
                "user_id",
                "policy_version",
                "requirement",
                "revision",
                "accepted",
                "reason",
                "actor_id",
            ])
            .values_panic([
                uuid(run),
                uuid(user),
                Expr::val(policy),
                Expr::val(kind),
                Expr::val(revision),
                Expr::val(accepted),
                Expr::val(reason),
                sea_query::Func::cust("auth.uid").into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) fn framework_revisions() -> super::super::dao::Ordered {
    use sqlx::IntoArguments;
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .from(("private", "progress_framework")),
    );
    sqlx::query_with(sql, args.into_arguments())
}

pub(super) async fn framework_body(db: &mut PgConnection, revision: i32) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("content").cast_as("text"))
            .from(("private", "progress_framework"))
            .and_where(Expr::col("revision").eq(revision)),
    );
    Ok(sqlx::query_scalar_with::<_, Option<String>, _>(sql, args)
        .fetch_optional(db)
        .await?
        .flatten())
}

pub(super) fn policy_versions() -> super::super::dao::Ordered {
    use sqlx::IntoArguments;
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "progress_policies")),
    );
    sqlx::query_with(sql, args.into_arguments())
}

pub(super) async fn head(db: &mut PgConnection) -> Result<i32> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .and_where(Expr::col("version").is_not_null())
            .order_by("version", sea_query::Order::Desc)
            .limit(1)
            .from(("private", "progress_policies")),
    );
    let version: Option<i32> = sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?;
    Ok(version.unwrap_or_default())
}

pub(super) async fn latest_decision(db: &mut PgConnection, policy: i32, kind: &str) -> Result<i32> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .and_where(Expr::col("revision").is_not_null())
            .order_by("revision", sea_query::Order::Desc)
            .limit(1)
            .from(("private", "progress_decisions"))
            .and_where(Expr::col("policy_version").eq(policy))
            .and_where(Expr::col("requirement").eq(kind)),
    );
    let revision: Option<i32> = sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?;
    Ok(revision.unwrap_or_default())
}
