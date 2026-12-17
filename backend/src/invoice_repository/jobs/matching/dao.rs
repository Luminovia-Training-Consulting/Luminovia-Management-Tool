use super::{PgConnection, Preferences, Result, Value};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Query};

pub(super) type PreferenceRow = (
    i32,
    Vec<String>,
    Vec<String>,
    Vec<i16>,
    Option<String>,
    Option<String>,
    bool,
);
pub(super) type RequirementRow = (
    String,
    i32,
    Option<Vec<String>>,
    Option<Vec<String>>,
    Option<bool>,
);

pub(super) async fn preferences(db: &mut PgConnection) -> Result<Option<PreferenceRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "version",
                "delivery_formats",
                "teaching_languages",
                "teaching_days",
            ])
            .expr(text("teaching_start"))
            .expr(text("teaching_end"))
            .column("urgent_cover")
            .from(("private", "market_preferences")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_preferences(db: &mut PgConnection) -> Result<Option<i32>> {
    let uid: Expr = Func::cust("auth.uid").into();
    let hash = Func::cust("hashtextextended")
        .arg(uid.cast_as("text"))
        .arg(Expr::val(0_i64));
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "market_write_preferences"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn write_preferences(
    db: &mut PgConnection,
    exists: bool,
    next: i32,
    p: Preferences,
) -> Result<bool> {
    let table = ("private", "market_write_preferences");
    let fields = [
        ("version", Expr::val(next)),
        ("delivery_formats", Expr::val(p.delivery_formats)),
        ("teaching_languages", Expr::val(p.teaching_languages)),
        ("teaching_days", Expr::val(p.teaching_days)),
        (
            "teaching_start",
            Expr::val(p.teaching_start).cast_as("text").cast_as("time"),
        ),
        (
            "teaching_end",
            Expr::val(p.teaching_end).cast_as("text").cast_as("time"),
        ),
        ("urgent_cover", Expr::val(p.urgent_cover)),
    ];
    let (sql, args) = if exists {
        statement(
            Query::update()
                .table(table)
                .values(fields)
                .and_where(Expr::col("user_id").eq(Func::cust("auth.uid"))),
        )
    } else {
        let mut q = Query::insert();
        q.into_table(table)
            .columns(std::iter::once("user_id").chain(fields.iter().map(|(name, _)| *name)))
            .values(
                std::iter::once(Expr::from(Func::cust("auth.uid")))
                    .chain(fields.into_iter().map(|(_, value)| value)),
            )
            .map_err(|_| super::INVALID)?;
        statement(&q)
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn requirements(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<RequirementRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .column("lifecycle_version")
            .expr_as(
                Expr::col("qualification_topics").cast_as("text[]"),
                "qualification_topics",
            )
            .column("teaching_languages")
            .column("document_evidence_required")
            .from(("private", "market_requirements"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_job(db: &mut PgConnection, key: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("lifecycle_version")
            .from(("private", "market_write_jobs"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn count_topics(db: &mut PgConnection, topics: &[String]) -> Result<usize> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "market_topics"))
            .and_where(uuid_set("id", topics))
            .limit(21),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}

pub(super) async fn write_requirements(
    db: &mut PgConnection,
    key: &str,
    topics: &[String],
    languages: &[String],
    evidence: bool,
) -> Result<()> {
    let table = ("private", "market_write_requirements");
    let ids = || {
        Expr::val(topics.to_vec())
            .cast_as("text[]")
            .cast_as("uuid[]")
    };
    let (sql, args) = statement(
        Query::update()
            .table(table)
            .value("qualification_topics", ids())
            .value("teaching_languages", Expr::val(languages.to_vec()))
            .value("document_evidence_required", evidence)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let mut q = Query::insert();
        q.into_table(table)
            .columns([
                "job_id",
                "qualification_topics",
                "teaching_languages",
                "document_evidence_required",
            ])
            .values([
                uuid(key),
                ids(),
                Expr::val(languages.to_vec()),
                Expr::val(evidence),
            ])
            .map_err(|_| super::INVALID)?;
        let (sql, args) = statement(&q);
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn save_version(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    version: i32,
    capacity: i32,
) -> Result<Option<i32>> {
    Ok(crate::invoice_repository::jobs::job_revision_dao::advance(
        crate::invoice_repository::jobs::job_revision_dao::Scope::Matching,
        key,
        next,
        version,
        capacity,
    )
    .save(db)
    .await?)
}

pub(super) async fn audit(db: &mut PgConnection, key: &str, details: &Value) -> Result<()> {
    crate::invoice_repository::journal_dao::market_write_audit_job_matching_requirements_changed(
        db,
        key,
        &(details.to_string()),
    )
    .await?;
    Ok(())
}
