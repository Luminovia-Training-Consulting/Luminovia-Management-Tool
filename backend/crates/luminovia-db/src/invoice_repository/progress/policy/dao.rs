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
/// Fields for publishing a course completion policy revision.
pub(super) struct PublishArgs<'a> {
    pub(super) run: &'a str,
    pub(super) revision: i32,
    pub(super) percent: i32,
    pub(super) assignment: Option<String>,
    pub(super) pin: Option<i32>,
    pub(super) competency: Option<String>,
    pub(super) level: Option<String>,
    pub(super) require: bool,
    pub(super) target: Option<String>,
}

/// Fields for recording a completion verification or exception decision.
pub(super) struct DecisionArgs<'a> {
    pub(super) run: &'a str,
    pub(super) user: &'a str,
    pub(super) policy: i32,
    pub(super) kind: &'a str,
    pub(super) revision: i32,
    pub(super) accepted: bool,
    pub(super) reason: &'a str,
}

pub(super) async fn publish(db: &mut PgConnection, input: PublishArgs<'_>) -> Result<()> {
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
                uuid(input.run),
                Expr::val(input.revision),
                Expr::val(input.percent),
                Expr::val(input.assignment).cast_as("text").cast_as("uuid"),
                Expr::val(input.pin),
                Expr::val(input.competency).cast_as("text").cast_as("uuid"),
                Expr::val(input.level).cast_as("text").cast_as("uuid"),
                Expr::val(input.require),
                Expr::val(input.target)
                    .cast_as("text")
                    .cast_as("timestamptz"),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn decision(db: &mut PgConnection, input: DecisionArgs<'_>) -> Result<()> {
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
                uuid(input.run),
                uuid(input.user),
                Expr::val(input.policy),
                Expr::val(input.kind),
                Expr::val(input.revision),
                Expr::val(input.accepted),
                Expr::val(input.reason),
                crate::invoice_repository::builder::auth_uid(),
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
