//! Guarded report reads and exact reader signatures.
use super::{ReadError, Selected};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;

fn scoped<'q>(
    query: &'q mut SelectStatement,
    job: Option<&str>,
    organisation: Option<&str>,
) -> &'q mut SelectStatement {
    let optional_uuid = |value: Option<&str>| {
        Expr::val(value.map(str::to_owned))
            .cast_as("text")
            .cast_as("uuid")
    };
    let job = optional_uuid(job);
    let organisation = optional_uuid(organisation);
    query
        .and_where(job.clone().is_null().or(Expr::col("job_id").eq(job)))
        .and_where(
            organisation
                .clone()
                .is_null()
                .or(Expr::col("organisation_id").eq(organisation.clone()))
                .or(Expr::col("organisation_id")
                    .is_null()
                    .and(Expr::col("run_organisation_id").eq(organisation))),
        )
}

fn versions(job: Option<&str>, organisation: Option<&str>) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("claim_id"), "claim_id")
        .columns(["version", "financial"])
        .from(("private", "commission_versions"));
    scoped(&mut query, job, organisation);
    query
}

pub(super) async fn visit_versions(
    db: &mut PgConnection,
    job: Option<&str>,
    organisation: Option<&str>,
    mut visit: impl FnMut(String, Option<i32>, bool) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&versions(job, organisation));
    let mut rows = sqlx::query_as_with::<_, (String, Option<i32>, bool), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, version, financial) = row?;
        visit(id, version, financial)?;
    }
    Ok(())
}

pub(super) async fn can_read_gross(db: &mut PgConnection) -> Result<bool, ReadError> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.gross.read".into())))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(grant)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

// In one SELECT, PostgreSQL advances the set-returning functions together
// and NULL-pads shorter inputs, matching multi-array unnest. Empty text is
// reserved for absent integers, since the binder requires non-null arrays.
fn picked(selected: &Selected) -> SelectStatement {
    let numbers = |items: &[Option<i32>]| {
        let wire: Vec<_> = items
            .iter()
            .map(|item| item.map(|n| n.to_string()).unwrap_or_default())
            .collect();
        let unpack = Func::cust("unnest").arg(Expr::val(wire).cast_as("text[]"));
        Expr::from(Func::cust("nullif").arg(unpack).arg("")).cast_as("integer")
    };
    Query::select()
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(selected.ids.clone())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
            "k",
        )
        .expr_as(numbers(&selected.terms), "rev")
        .expr_as(numbers(&selected.prices), "price")
        .to_owned()
}

fn projection(
    job: Option<&str>,
    organisation: Option<&str>,
    selected: &Selected,
    limit: u64,
) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("job_id"), "job_id")
        .column("title")
        .expr_as(text("status"), "status")
        .column("capacity")
        .column("time_zone")
        .expr_as(text("rate_unit"), "rate_unit")
        .column("job_currency")
        .expr_as(text("job_rate"), "job_rate")
        .expr_as(text("job_total"), "job_total")
        .expr_as(text("offer_id"), "offer_id")
        .expr_as(text("organisation_id"), "organisation_id")
        .column("organisation_name")
        .column("offer_currency")
        .expr_as(text("offer_rate"), "offer_rate")
        .expr_as(text("offer_total"), "offer_total")
        .expr_as(text("offer_percent"), "offer_percent")
        .expr_as(text("offer_platform"), "offer_platform")
        .expr_as(text("offer_net"), "offer_net")
        .expr_as(text("offer_net_total"), "offer_net_total")
        .expr_as(text("daily"), "daily")
        .expr_as(text("claim_id"), "claim_id")
        .column("claim_currency")
        .expr_as(text("claim_rate"), "claim_rate")
        .expr_as(text("claim_total"), "claim_total")
        .expr_as(text("lecturer_id"), "lecturer_id")
        .column("lecturer_name")
        .expr_as(text("accepted_at"), "accepted_at")
        .column("ledger_currency")
        .expr_as(text("ledger_rate"), "ledger_rate")
        .expr_as(text("ledger_total"), "ledger_total")
        .expr_as(text("ledger_percent"), "ledger_percent")
        .expr_as(text("ledger_platform"), "ledger_platform")
        .expr_as(text("ledger_net"), "ledger_net")
        .expr_as(text("ledger_net_total"), "ledger_net_total")
        .column("revised_rate")
        .column("revised_total")
        .expr_as(text("revised_percent"), "revised_percent")
        .expr_as(text("revised_platform"), "revised_platform")
        .expr_as(text("revised_net"), "revised_net")
        .expr_as(text("revised_net_total"), "revised_net_total")
        .expr_as(text("run_organisation_id"), "run_organisation_id")
        .column("job_customer_name")
        .expr_as(text("claim_lecturer_id"), "claim_lecturer_id")
        .expr_as(text("claimed_at"), "claimed_at")
        .from_as(("private", "commission_base"), "c")
        .join_subquery(
            JoinType::LeftJoin,
            picked(selected),
            "picked",
            Expr::col(("picked", "k")).equals(("c", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "commission_terms"),
            "t",
            Expr::col(("t", "amended_claim"))
                .equals(("c", "claim_id"))
                .and(Expr::col(("t", "version")).equals(("picked", "rev"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "commission_prices"),
            "p",
            Expr::col(("p", "priced_claim"))
                .equals(("c", "claim_id"))
                .and(Expr::col(("p", "version")).equals(("picked", "price"))),
        );
    scoped(&mut query, job, organisation)
        .and_where(
            Expr::col(("c", "claim_id"))
                .is_null()
                .or(Expr::col(("picked", "k")).is_not_null()),
        )
        .and_where(
            Expr::col(("picked", "rev"))
                .is_null()
                .or(Expr::col(("t", "version")).is_not_null()),
        )
        .and_where(
            Expr::col(("picked", "price"))
                .is_null()
                .or(Expr::col(("p", "version")).is_not_null()),
        )
        .order_by(("c", "job_id"), Order::Asc)
        .order_by(("c", "claim_id"), Order::Asc)
        .limit(limit);
    query
}

pub(super) async fn inputs(
    db: &mut PgConnection,
    job: Option<&str>,
    organisation: Option<&str>,
    selected: &Selected,
    limit: u64,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&projection(job, organisation, selected, limit));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[&str],
    limit: u64,
) -> Result<Vec<(String, String, String)>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "commission_slot_inputs"))
            .and_where(uuid_set("job_id", ids))
            .order_by(("commission_slot_inputs", "job_id"), Order::Asc)
            .order_by(("commission_slot_inputs", "starts_at"), Order::Asc)
            .order_by(("commission_slot_inputs", "id"), Order::Asc)
            .limit(limit),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(in crate::invoice_repository) fn allowed(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            versions(None, None).build(PostgresQueryBuilder).0,
            projection(None, None, &Selected::default(), 1)
                .build(PostgresQueryBuilder)
                .0,
        ]
    });
    static VERSIONS: LazyLock<[&'static str; 1]> = LazyLock::new(|| [&SQL[0]]);
    static TERMS: LazyLock<[&'static str; 1]> = LazyLock::new(|| [&SQL[1]]);
    static PRICES: LazyLock<[&'static str; 2]> = LazyLock::new(|| {
        [
            &SQL[1],
            crate::invoice_repository::forecast::dao::signature(
                crate::invoice_repository::forecast::dao::Projection::Platform,
            ),
        ]
    });
    match view {
        "commission_versions" => &*VERSIONS,
        "commission_terms" => &*TERMS,
        "commission_prices" => &*PRICES,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_guards_match_the_executed_builders() {
        let selection = Selected {
            ids: vec!["123e4567-e89b-12d3-a456-426614174000".into()],
            terms: vec![Some(3)],
            prices: vec![None],
        };
        let (versions, _) = statement(&versions(Some(&selection.ids[0]), None));
        let (report, _) = statement(&projection(None, Some(&selection.ids[0]), &selection, 25));
        assert_eq!(allowed("commission_versions"), [versions.0.as_str()]);
        assert_eq!(allowed("commission_terms"), [report.0.as_str()]);
        assert_eq!(allowed("commission_prices")[0], report.0);
        assert!(report.0.contains(r#""t"."version" IS NOT NULL"#));
        assert!(report.0.contains(r#""p"."version" IS NOT NULL"#));
        assert!(!report.0.contains(&selection.ids[0]));
    }
}
