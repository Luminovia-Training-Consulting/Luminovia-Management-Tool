//! Bounded analytics projections. All values remain scoped to the caller's connection.
use super::super::{ReadError, period::visit_limited};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn bound(value: &str, ty: &'static str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as(ty)
}

fn optional_scope(column: &'static str, value: Option<&str>) -> Expr {
    let input = Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid");
    input.clone().is_null().or(Expr::col(column).eq(input))
}

pub(super) async fn organisations(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String, String, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "time_zone"])
            .expr_as(text("membership"), "membership")
            .from(("private", "analytics_organisations"))
            .order_by("name", sea_query::Order::Asc)
            .order_by("id", sea_query::Order::Asc)
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) fn sessions(
    start: &str,
    stop: &str,
    owner: Option<&str>,
    org: Option<&str>,
    limit: i64,
) -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .from(("private", "analytics_sessions"))
        .and_where(Expr::col("starts_at").lt(bound(stop, "timestamptz")))
        .and_where(Expr::col("ends_at").gt(bound(start, "timestamptz")))
        .and_where(optional_scope("lecturer_id", owner))
        .and_where(optional_scope("organisation_id", org))
        .limit(limit as u64)
        .take()
}

#[derive(Clone, Copy)]
pub(super) enum Cash {
    Payments,
    Repayments,
    Receipts,
    Refunds,
}

fn window(column: &'static str, start: &str, stop: &str, ty: &'static str) -> Expr {
    Expr::col(column)
        .gte(bound(start, ty))
        .and(Expr::col(column).lt(bound(stop, ty)))
}

pub(super) fn cash(
    kind: Cash,
    start: &str,
    stop: &str,
    scope: Option<&str>,
    limit: i64,
) -> SelectStatement {
    let (view, date, scope_column) = match kind {
        Cash::Payments => ("analytics_payments", "paid_at", "user_id"),
        Cash::Repayments => ("analytics_repayments", "received_on", "lecturer_id"),
        Cash::Receipts => ("analytics_receipts", "paid_at", "organisation_id"),
        Cash::Refunds => ("analytics_refunds", "refunded_at", "organisation_id"),
    };
    let mut q = Query::select();
    q.expr_as(text(date), date);
    if matches!(kind, Cash::Refunds) {
        q.expr_as(text("created_at"), "created_at");
    }
    q.column("currency").expr_as(text("amount"), "amount");
    if matches!(kind, Cash::Receipts | Cash::Refunds) {
        q.expr_as(text("reverses_id"), "reverses_id");
    }
    q.from(("private", view));
    if matches!(kind, Cash::Refunds) {
        q.and_where(
            window(date, start, stop, "timestamptz").or(Expr::col(date).is_null().and(window(
                "created_at",
                start,
                stop,
                "timestamptz",
            ))),
        );
    } else {
        q.and_where(window(
            date,
            start,
            stop,
            if matches!(kind, Cash::Repayments) {
                "date"
            } else {
                "timestamptz"
            },
        ));
    }
    q.and_where(optional_scope(scope_column, scope))
        .limit(limit as u64);
    q.take()
}

pub(super) async fn rows(
    db: &mut PgConnection,
    query: SelectStatement,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&query);
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

type Access = (String, bool, bool, bool, bool, Option<String>);
pub(super) async fn actor(
    db: &mut PgConnection,
    org: Option<&str>,
) -> Result<Option<Access>, sqlx::Error> {
    let zone = Query::select()
        .column("time_zone")
        .from(("private", "analytics_organisations"))
        .and_where(
            Expr::col("membership").eq(Expr::val(org.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid")),
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .columns(["time_zone", "personal", "jobs", "finance", "gross"])
            .expr(Expr::SubQuery(None, Box::new(zone.into())))
            .from(("private", "analytics_actor")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
fn heads(ids: &[&str], owner: Option<&str>, org: Option<&str>) -> SelectStatement {
    Query::select()
        .expr(text("id"))
        .column("version")
        .from(("private", "analytics_revisions"))
        .and_where(crate::invoice_repository::builder::uuid_set("id", ids))
        .and_where(optional_scope("lecturer_id", owner))
        .and_where(optional_scope("organisation_id", org))
        .limit(50001)
        .take()
}
pub(super) async fn revisions(
    db: &mut PgConnection,
    ids: &[&str],
    owner: Option<&str>,
    org: Option<&str>,
) -> Result<crate::invoice_repository::amendments::Versions, ReadError> {
    let (sql, args) = statement(&heads(ids, owner, org));
    crate::invoice_repository::amendments::reduce(db, sqlx::query_with(sql, args), ids.len()).await
}
pub(super) fn claims(
    versions: crate::invoice_repository::amendments::Versions,
    owner: Option<&str>,
    org: Option<&str>,
    start: &str,
    limit: i64,
) -> SelectStatement {
    use sea_query::{Func, JoinType};
    let (keys, numbers): (Vec<_>, Vec<_>) = versions
        .into_iter()
        .map(|(key, n)| (key, n.map(|v| v.to_string()).unwrap_or_default()))
        .unzip();
    // Keep absent revisions aligned with their IDs. An empty string encodes
    // absence and remains distinct from every possible integer, including zero.
    let pairs = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(keys).cast_as("text[]").cast_as("uuid[]")),
            "claim_key",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(numbers).cast_as("text[]")),
            "revision_text",
        )
        .take();
    let number = Expr::from(
        Func::cust("nullif")
            .arg(Expr::col(("p", "revision_text")))
            .arg(""),
    )
    .cast_as("integer");
    let version = Expr::col(("c", "version"));
    let matches = version
        .clone()
        .eq(number.clone())
        .or(version.is_null().and(number.is_null()));
    let earlier = Query::select()
        .column(("s", "id"))
        .from_as(("private", "analytics_sessions"), "s")
        .and_where(Expr::col(("s", "id")).equals(("c", "id")))
        .and_where(Expr::col(("s", "starts_at")).lt(bound(start, "timestamptz")))
        .take();
    let mut q = Query::select();
    for field in [
        "id",
        "job_id",
        "total_amount",
        "gross_total_amount",
        "internal_amount",
        "internal_fee",
    ] {
        q.expr_as(text(field), field);
    }
    q.columns(["currency", "company_internal", "revised_total"])
        .expr_as(Expr::exists(earlier), "earlier")
        .from_as(("private", "analytics_terms"), "c")
        .join_subquery(
            JoinType::InnerJoin,
            pairs,
            "p",
            Expr::col(("c", "id"))
                .equals(("p", "claim_key"))
                .and(matches),
        )
        .and_where(optional_scope("lecturer_id", owner))
        .and_where(optional_scope("organisation_id", org))
        .limit(limit as u64)
        .take()
}
fn job_query(start: &str, stop: &str, org: Option<&str>) -> SelectStatement {
    let slots = Query::select()
        .column("job_id")
        .from(("private", "analytics_job_times"))
        .and_where(window("starts_at", start, stop, "timestamptz"))
        .take();
    Query::select()
        .expr_as(text("id"), "job_id")
        .expr_as(Expr::col("capacity").cast_as("bigint"), "capacity")
        .expr_as(text("claim_deadline"), "claim_deadline")
        .from(("private", "analytics_jobs_v2"))
        .and_where(Expr::col("id").in_subquery(slots))
        .and_where(optional_scope("organisation_id", org))
        .take()
}
pub(super) fn jobs(
    start: &str,
    stop: &str,
    org: Option<&str>,
) -> sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments> {
    use sqlx::IntoArguments;
    let (sql, args) = statement(&job_query(start, stop, org));
    sqlx::query_with(sql, args.into_arguments())
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            statement(&heads(&[], None, None)).0.0,
            statement(&claims(Default::default(), None, None, "", 1))
                .0
                .0,
            statement(&job_query("", "", None)).0.0,
        ]
    });
    static ALLOWED: LazyLock<[&str; 5]> =
        LazyLock::new(|| [super::VERSIONS, &SQL[0], super::CLAIMS, &SQL[1], &SQL[2]]);
    match view {
        "analytics_revisions" => &ALLOWED[..2],
        "analytics_terms" => &ALLOWED[2..4],
        "analytics_job_times" => &ALLOWED[4..],
        _ => &[],
    }
}
#[test]
fn report_signatures_do_not_depend_on_scope_or_page_contents() {
    let versions = [("first".into(), Some(0)), ("second".into(), None)]
        .into_iter()
        .collect();
    let (sql, _) = statement(&claims(
        versions,
        Some("owner"),
        Some("org"),
        "begin",
        50001,
    ));
    assert_eq!(sql.0, signatures("analytics_terms")[1]);
    assert!(sql.0.contains(r#""c"."version" IS NULL"#));
    assert_eq!(
        statement(&heads(&["first"], Some("owner"), None)).0.0,
        signatures("analytics_revisions")[1]
    );
    assert_eq!(
        statement(&job_query("start", "stop", Some("org"))).0.0,
        signatures("analytics_job_times")[0]
    );
}
