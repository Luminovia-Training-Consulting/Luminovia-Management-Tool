use super::{LIMIT, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Query, UnionType};
use sqlx::postgres::PgRow;

pub(super) async fn blocked(
    db: &mut PgConnection,
    key: &str,
    visited: &[String],
) -> Result<Vec<String>> {
    let mut orgs = Query::select();
    orgs.column("organisation_id")
        .from(("private", "publication_links"))
        .and_where(Expr::col("job_id").eq(uuid(key)))
        .union(
            UnionType::All,
            Query::select()
                .column("organisation_id")
                .from(("private", "publication_companies"))
                .and_where(uuid_set("job_id", visited))
                .to_owned(),
        );
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("private", "publication_blocks"))
            .and_where(Expr::col("organisation_id").in_subquery(orgs))
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
pub(super) async fn busy(
    db: &mut PgConnection,
    ids: &[String],
    first: String,
    last: String,
) -> Result<Vec<(String, String, String)>> {
    let time = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "publication_busy"))
            .and_where(uuid_set("lecturer_id", ids))
            .and_where(Expr::col("starts_at").lt(time(last)))
            .and_where(Expr::col("ends_at").gt(time(first)))
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn draft(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    q.expr(Expr::col("lifecycle_version").cast_as("bigint"))
        .columns([
            "company_internal",
            "own_lecturers_only",
            "description",
            "template_description",
            "syllabus",
            "time_zone",
            "currency",
        ])
        .expr(Expr::col("capacity").cast_as("int"))
        .expr_as(Expr::col("archived_at").is_not_null(), "archived")
        .expr_as(
            Expr::col("building_block_id")
                .is_not_null()
                .or(Expr::col("building_block_source_id").is_not_null()),
            "block",
        );
    for col in [
        "active_company",
        "organisation_id",
        "claim_deadline",
        "creation_origin",
        "rate_unit",
        "delivery_type",
        "amount",
        "total_amount",
        "pricing_mode",
        "gross_amount",
        "gross_total_amount",
        "regular_percent",
        "senior_percent",
        "platform_percent_override",
        "platform_share_fixed_total",
        "platform_share_per_teaching_day",
        "training_components",
    ] {
        q.expr(text(col));
    }
    let (s, a) = statement(
        q.from(("private", "publication_drafts"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn member(db: &mut PgConnection, org: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column(("p", "id"))
            .from_as(("private", "publication_people"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "publication_roster"),
                "r",
                Expr::col(("r", "lecturer_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).eq(uuid(org)))
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn people(db: &mut PgConnection, org: Option<&str>) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col(("p", "id")).cast_as("text"))
            .columns(["senior", "currency", "cv", "exempt"])
            .expr(text("mode"))
            .expr(text("percent"))
            .expr(text("daily_rate"))
            .expr_as(Expr::col(("r", "lecturer_id")).is_not_null(), "member")
            .from_as(("private", "publication_people"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "publication_roster"),
                "r",
                Expr::col(("r", "lecturer_id")).equals(("p", "id")).and(
                    Expr::col(("r", "organisation_id")).eq(Expr::val(org.map(str::to_owned))
                        .cast_as("text")
                        .cast_as("uuid")),
                ),
            )
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
