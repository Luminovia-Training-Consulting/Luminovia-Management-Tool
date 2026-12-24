//! Staff finance reads within the caller's MFA and edition-checked transaction.
use super::{ReadError, report::Schedule, stamp};
use crate::invoice_repository::builder::statement;
use jiff::Timestamp;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

/// Read the zone and gross permission from the same scoped snapshot.
pub(super) async fn reader(db: &mut PgConnection) -> Result<Option<(String, bool)>, sqlx::Error> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.gross.read".into())))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .expr(Expr::exists(grant))
            .from(("private", "staff_finance_reader")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

/// Stream later sessions to extend lifecycle dates without retaining extra rows.
pub(super) async fn extend_sessions(
    db: &mut PgConnection,
    lecturer: &str,
    ids: &[String],
    end: Timestamp,
    schedule: &mut Schedule,
) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("claim_id").cast_as("text"), "claim_id")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .from(("private", "staff_finance_sessions"))
            .and_where(
                Expr::col("lecturer_id").eq(Expr::val(lecturer.to_owned())
                    .cast_as("text")
                    .cast_as("uuid")),
            )
            .and_where(
                Expr::col("claim_id").eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                )),
            )
            .and_where(
                Expr::col("starts_at").gte(
                    Expr::val(end.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                ),
            ),
    );
    let mut rows = sqlx::query_as_with::<_, (String, String), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, stop) = row?;
        schedule.extend_end(&id, stamp(&stop)?)?;
    }
    Ok(())
}

use super::Entry;
use crate::invoice_repository::builder::{text, uuid, uuid_set};
use crate::invoice_repository::{
    amendments,
    forecast::dao::{Projection, signature, version_signatures},
};
use jiff::civil::Date;
use sea_query::{
    Func, JoinType, PostgresQueryBuilder, SelectStatement, extension::postgres::PgFunc,
};
use std::sync::LazyLock;
const LIMIT: u64 = super::MAX_PAYMENTS as u64 + 1;

fn time(t: Timestamp) -> Expr {
    Expr::val(t.to_string())
        .cast_as("text")
        .cast_as("timestamptz")
}
fn day(d: Date) -> Expr {
    Expr::val(d.to_string()).cast_as("text").cast_as("date")
}
type Triple = (String, String, String);
pub(super) async fn sessions(
    db: &mut PgConnection,
    lecturer: &str,
    begin: Timestamp,
    end: Timestamp,
) -> Result<Vec<Triple>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "staff_finance_sessions"))
            .and_where(Expr::col("lecturer_id").eq(uuid(lecturer)))
            .and_where(Expr::col("starts_at").lt(time(end)))
            .and_where(Expr::col("ends_at").gt(time(begin)))
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn invoices(
    db: &mut PgConnection,
    lecturer: &str,
    from: Date,
    through: Date,
) -> Result<Vec<Entry>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("issued_on"))
            .column("currency")
            .expr(text("total_amount"))
            .from(("private", "book_invoices"))
            .and_where(Expr::col("user_id").eq(uuid(lecturer)))
            .and_where(Expr::col("issued_on").between(day(from), day(through)))
            .and_where(
                Expr::col("status")
                    .is_in(["submitted", "approved", "paid"].map(|v| Expr::Constant(v.into()))),
            )
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn repayments(
    db: &mut PgConnection,
    lecturer: &str,
    from: Date,
    through: Date,
) -> Result<Vec<Triple>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("received_on"))
            .column("currency")
            .expr(text("amount"))
            .from(("private", "staff_finance_repayments"))
            .and_where(Expr::col("lecturer_id").eq(uuid(lecturer)))
            .and_where(Expr::col("received_on").between(day(from), day(through)))
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn payments(
    db: &mut PgConnection,
    lecturer: &str,
    now: Timestamp,
    ids: Vec<String>,
    begin: Timestamp,
    end: Timestamp,
) -> Result<Vec<Entry>, sqlx::Error> {
    let paid = Expr::col(("p", "paid_at"));
    let linked = Expr::col(("i", "id")).eq(PgFunc::any(
        Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
    ));
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("i", "id")).cast_as("text"))
            .expr(paid.clone().cast_as("text"))
            .column(("p", "currency"))
            .expr(Expr::col(("p", "amount")).cast_as("text"))
            .from_as(("private", "book_receipts"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "book_invoices"),
                "i",
                Expr::col(("i", "id"))
                    .equals(("p", "invoice_id"))
                    .and(Expr::col(("i", "currency")).equals(("p", "currency"))),
            )
            .and_where(Expr::col(("i", "user_id")).eq(uuid(lecturer)))
            .and_where(Expr::col(("p", "voided_at")).is_null())
            .and_where(paid.clone().lte(time(now)))
            .and_where(linked.or(paid.clone().gte(time(begin)).and(paid.lt(time(end)))))
            .limit(LIMIT),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
#[derive(Clone, Copy)]
pub(super) enum Revision {
    Fee,
    Platform,
}
fn revision_query(scope: Revision, keys: &[String], lecturer: &str) -> SelectStatement {
    let mut q = Query::select();
    match scope {
        Revision::Fee => {
            q.expr(Expr::col(("v", "claim_id")).cast_as("text"))
                .column(("v", "version"))
                .from_as(("private", "forecast_versions_v2"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "staff_finance_base_v2"),
                    "c",
                    Expr::col(("c", "claim_id")).equals(("v", "claim_id")),
                )
                .and_where(Expr::col(("c", "claim_id")).eq(PgFunc::any(
                    Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                )))
                .and_where(Expr::col(("c", "lecturer_id")).eq(uuid(lecturer)));
        }
        Revision::Platform => {
            q.expr(text("claim_id"))
                .column("version")
                .from(("private", "staff_platform_versions"))
                .and_where(uuid_set("claim_id", keys))
                .and_where(Expr::col("lecturer_id").eq(uuid(lecturer)));
        }
    }
    q.limit(LIMIT).take()
}
pub(super) async fn revisions(
    db: &mut PgConnection,
    scope: Revision,
    keys: &[String],
    lecturer: &str,
) -> Result<amendments::Versions, ReadError> {
    let (sql, args) = statement(&revision_query(scope, keys, lecturer));
    amendments::reduce(db, sqlx::query_with(sql, args), keys.len()).await
}

type Pick = (String, Option<i32>, Option<i32>);
fn claim_query(lecturer: &str, rows: Vec<Pick>) -> SelectStatement {
    // Zip by construction. The binder does not support NULL array elements,
    // so use an empty string only for a missing integer (including zero is valid).
    let mut ids = Vec::with_capacity(rows.len());
    let mut fees = Vec::with_capacity(rows.len());
    let mut prices = Vec::with_capacity(rows.len());
    for (id, fee, price) in rows {
        ids.push(id);
        fees.push(fee.map(|v| v.to_string()).unwrap_or_default());
        prices.push(price.map(|v| v.to_string()).unwrap_or_default());
    }
    let nullable = |v: Vec<String>| {
        Expr::from(
            Func::cust("nullif")
                .arg(Func::cust("unnest").arg(Expr::val(v).cast_as("text[]")))
                .arg(""),
        )
        .cast_as("integer")
    };
    let picked = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .expr_as(nullable(fees), "rev")
        .expr_as(nullable(prices), "price")
        .take();
    let term = |alias: &'static str, rev: &'static str| {
        Expr::col((alias, "claim_id"))
            .equals(("c", "claim_id"))
            .and(Expr::col((alias, "version")).equals(("picked", rev)))
    };
    let resolved = |alias: &'static str, rev: &'static str| {
        Expr::col(("picked", rev))
            .is_null()
            .or(Expr::col((alias, "version")).is_not_null())
    };
    let mut q = Query::select();
    for name in [
        "claim_id",
        "job_id",
        "total_amount",
        "gross_total_amount",
        "internal_amount",
        "platform_total_amount",
    ] {
        q.expr_as(Expr::col(("c", name)).cast_as("text"), name);
    }
    q.columns([
        ("c", "company_internal"),
        ("c", "currency"),
        ("m", "revised_total"),
        ("c", "internal_fee"),
        ("c", "title"),
        ("c", "visible"),
        ("c", "ledger_currency"),
    ])
    .expr_as(
        Expr::col(("p", "platform_total_amount")).cast_as("text"),
        "revised_platform",
    )
    .from_as(("private", "staff_finance_base_v2"), "c")
    .join_subquery(
        JoinType::InnerJoin,
        picked,
        "picked",
        Expr::col(("picked", "id")).equals(("c", "claim_id")),
    )
    .join_as(
        JoinType::LeftJoin,
        ("private", "forecast_terms"),
        "m",
        term("m", "rev"),
    )
    .join_as(
        JoinType::LeftJoin,
        ("private", "staff_platform_terms"),
        "p",
        term("p", "price").and(Expr::col(("p", "lecturer_id")).equals(("c", "lecturer_id"))),
    )
    .and_where(resolved("m", "rev"))
    .and_where(resolved("p", "price"))
    .and_where(Expr::col(("c", "lecturer_id")).eq(uuid(lecturer)))
    .limit(LIMIT)
    .take()
}
pub(super) async fn claims(
    db: &mut PgConnection,
    lecturer: &str,
    rows: Vec<Pick>,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = statement(&claim_query(lecturer, rows));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(in crate::invoice_repository) fn allowed(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            revision_query(Revision::Fee, &[], "")
                .build(PostgresQueryBuilder)
                .0,
            revision_query(Revision::Platform, &[], "")
                .build(PostgresQueryBuilder)
                .0,
            claim_query("", vec![]).build(PostgresQueryBuilder).0,
        ]
    });
    static V: LazyLock<[&str; 3]> =
        LazyLock::new(|| [&version_signatures()[0], &version_signatures()[1], &SQL[0]]);
    static T: LazyLock<[&str; 3]> = LazyLock::new(|| {
        [
            signature(Projection::Forecast),
            signature(Projection::Internal),
            &SQL[2],
        ]
    });
    static P: LazyLock<[&str; 2]> = LazyLock::new(|| [&SQL[1], &SQL[2]]);
    match view {
        "forecast_versions_v2" => &*V,
        "forecast_terms" => &*T,
        "staff_platform_versions" => &P[..1],
        "staff_platform_terms" => &P[1..],
        _ => &[],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_staff_reads_match_runtime_and_bind_all_keys() {
        let user = "lecturer-test";
        let keys = vec!["claim-test".to_string(), "other-test".to_string()];
        for (kind, view) in [
            (Revision::Fee, "forecast_versions_v2"),
            (Revision::Platform, "staff_platform_versions"),
        ] {
            let (sql, _) = statement(&revision_query(kind, &keys, user));
            assert!(allowed(view).contains(&sql.0.as_str()));
            assert!(!sql.0.contains(user) && !sql.0.contains(&keys[0]));
        }
        let (sql, _) = statement(&claim_query(
            user,
            vec![
                (keys[0].clone(), None, Some(0)),
                (keys[1].clone(), Some(7), None),
            ],
        ));
        for view in ["forecast_terms", "staff_platform_terms"] {
            assert!(allowed(view).contains(&sql.0.as_str()));
        }
        assert!(!sql.0.contains(user) && !sql.0.contains(&keys[1]));
        assert!(allowed("unknown").is_empty());
    }
}
