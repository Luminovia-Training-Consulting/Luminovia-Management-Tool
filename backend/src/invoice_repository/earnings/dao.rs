//! Guarded report reads and exact reader signatures.
use super::{MAX_PAYMENTS, ReadError};
use crate::invoice_repository::{
    amendments,
    builder::{statement, text, uuid_set},
    period::visit_limited,
    preferences::statement as statement_report,
};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sqlx::{IntoArguments, PgConnection, postgres::PgRow};
use std::sync::LazyLock;

pub(super) async fn permitted(db: &mut PgConnection) -> Result<bool, ReadError> {
    let roles = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in([
            Expr::Constant("lecturer".into()),
            Expr::Constant("senior_lecturer".into()),
        ]))
        .to_owned();
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.manage".into())))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(roles).or(Expr::exists(grant))));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

fn version_projection(owner: Option<String>, claim: Option<String>) -> SelectStatement {
    let optional_uuid = |value| Expr::val(value).cast_as("text").cast_as("uuid");
    let owner = optional_uuid(owner);
    let claim = optional_uuid(claim);
    Query::select()
        .expr(text("claim_id"))
        .column("version")
        .from(("private", "earning_versions"))
        .and_where(
            owner
                .clone()
                .is_null()
                .or(Expr::col("lecturer_id").eq(owner)),
        )
        .and_where(claim.clone().is_null().or(Expr::col("claim_id").eq(claim)))
        .limit(MAX_PAYMENTS as u64 + 1)
        .to_owned()
}

pub(super) async fn versions(
    db: &mut PgConnection,
    owner: Option<String>,
    claim: Option<String>,
) -> Result<amendments::Versions, ReadError> {
    let (sql, args) = statement(&version_projection(owner, claim));
    amendments::reduce(
        db,
        sqlx::query_with(sql, args.into_arguments()),
        MAX_PAYMENTS,
    )
    .await
}

fn review_projection(keys: &[String]) -> SelectStatement {
    Query::select()
        .expr(text("reviewed_claim"))
        .expr(text("requested_at"))
        .expr(text("review_id"))
        .from(("private", "earning_reviews"))
        .and_where(uuid_set("reviewed_claim", keys))
        .limit(MAX_PAYMENTS as u64 + 1)
        .to_owned()
}

pub(super) async fn visit_reviews(
    db: &mut PgConnection,
    keys: &[String],
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&review_projection(keys));
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

// Use parallel set-returning projections to zip the three inputs. Empty
// strings encode absent revisions or reviews only, then become SQL NULL
// before casting. This keeps nullable elements out of the SQLx array binder.
fn picked(
    keys: &[String],
    versions: Vec<Option<i32>>,
    reviews: Vec<Option<String>>,
) -> SelectStatement {
    let nullable = |wire: Vec<String>, kind: &'static str| {
        let unpack = Func::cust("unnest").arg(Expr::val(wire).cast_as("text[]"));
        Expr::from(Func::cust("nullif").arg(unpack).arg("")).cast_as(kind)
    };
    Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "k",
        )
        .expr_as(
            nullable(
                versions
                    .into_iter()
                    .map(|n| n.map(|i| i.to_string()).unwrap_or_default())
                    .collect(),
                "integer",
            ),
            "rev",
        )
        .expr_as(
            nullable(
                reviews.into_iter().map(Option::unwrap_or_default).collect(),
                "uuid",
            ),
            "review",
        )
        .to_owned()
}

fn projection(
    keys: &[String],
    versions: Vec<Option<i32>>,
    limit: u64,
    reviews: Vec<Option<String>>,
) -> SelectStatement {
    Query::select()
        .expr_as(text("claim_id"), "claim_id")
        .expr_as(text("job_id"), "job_id")
        .expr_as(text("lecturer_id"), "lecturer_id")
        .column("lecturer_name")
        .column("title")
        .column("customer_name")
        .expr_as(text("status"), "status")
        .expr_as(text("amount"), "amount")
        .expr_as(text("rate_unit"), "rate_unit")
        .expr_as(text("total_amount"), "total_amount")
        .column("currency")
        .column("revised_amount")
        .column("revised_unit")
        .column("revised_total")
        .expr_as(text("invoice_id"), "invoice_id")
        .expr_as(text("invoice_status"), "invoice_status")
        .expr_as(text("invoice_total"), "invoice_total")
        .expr_as(text("series_approval_id"), "series_approval_id")
        .expr_as(text("gross_amount"), "gross_amount")
        .expr_as(text("exception_approval_id"), "exception_approval_id")
        .expr_as(text("review_status"), "review_status")
        .column("resolution_note")
        .columns([("c", "company_internal"), ("c", "internal_fee")])
        .from_as(("private", "earning_base"), "c")
        .join_subquery(
            JoinType::InnerJoin,
            picked(keys, versions, reviews),
            "picked",
            Expr::col(("c", "claim_id")).equals(("picked", "k")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "earning_terms"),
            "m",
            Expr::col(("c", "claim_id"))
                .equals(("m", "amended_claim"))
                .and(Expr::col(("m", "version")).equals(("picked", "rev"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "earning_reviews"),
            "r",
            Expr::col(("c", "claim_id"))
                .equals(("r", "reviewed_claim"))
                .and(Expr::col(("r", "review_id")).equals(("picked", "review"))),
        )
        .and_where(
            Expr::col(("picked", "rev"))
                .is_null()
                .or(Expr::col(("m", "version")).is_not_null()),
        )
        .and_where(
            Expr::col(("picked", "review"))
                .is_null()
                .or(Expr::col(("r", "review_id")).is_not_null()),
        )
        .order_by("created_at", Order::Desc)
        .order_by(("c", "claim_id"), Order::Asc)
        .limit(limit)
        .to_owned()
}

pub(super) async fn claims(
    db: &mut PgConnection,
    keys: &[String],
    versions: Vec<Option<i32>>,
    limit: i64,
    reviews: Vec<Option<String>>,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&projection(keys, versions, limit as u64, reviews));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[&str],
    limit: i64,
) -> Result<Vec<super::Slot>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .expr(text("released_at"))
            .from(("private", "earning_session_inputs"))
            .and_where(uuid_set("claim_id", ids))
            .and_where(Expr::col("superseded").is_null())
            .limit(limit as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn plan(
    db: &mut PgConnection,
    ids: &[&str],
    limit: i64,
) -> Result<Vec<String>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .from(("private", "earning_plan_inputs"))
            .and_where(uuid_set("claim_id", ids))
            .limit(limit as u64),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(in crate::invoice_repository) fn allowed(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            version_projection(None, None).build(PostgresQueryBuilder).0,
            projection(&[], vec![], 1, vec![])
                .build(PostgresQueryBuilder)
                .0,
            review_projection(&[]).build(PostgresQueryBuilder).0,
        ]
    });
    static REPORT: LazyLock<[String; 2]> = LazyLock::new(statement_report::signatures);
    static VERSIONS: LazyLock<[&'static str; 3]> =
        LazyLock::new(|| [&SQL[0], statement_report::VERSIONS, &REPORT[0]]);
    static TERMS: LazyLock<[&'static str; 3]> =
        LazyLock::new(|| [&SQL[1], statement_report::CLAIMS, &REPORT[1]]);
    static REVIEWS: LazyLock<[&'static str; 2]> = LazyLock::new(|| [&SQL[2], &SQL[1]]);
    match view {
        "earning_versions" => &*VERSIONS,
        "earning_terms" => &*TERMS,
        "earning_reviews" => &*REVIEWS,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_guards_match_the_executed_builders() {
        let id = "123e4567-e89b-12d3-a456-426614174000";
        let keys = [id.to_owned()];
        let (versions, _) = statement(&version_projection(Some(id.into()), None));
        let (reviews, _) = statement(&review_projection(&keys));
        let (report, _) = statement(&projection(&keys, vec![None], 42, vec![Some(id.into())]));
        assert_eq!(allowed("earning_versions")[0], versions.0);
        assert_eq!(allowed("earning_terms")[0], report.0);
        assert_eq!(
            allowed("earning_reviews"),
            [reviews.0.as_str(), report.0.as_str()]
        );
        assert!(report.0.contains(r#""m"."version" IS NOT NULL"#));
        assert!(report.0.contains(r#""r"."review_id" IS NOT NULL"#));
        assert!(!report.0.contains(id));
    }
}
