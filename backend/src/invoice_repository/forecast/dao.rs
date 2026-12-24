//! Forecast and dashboard read the same claim revisions, under one scoped transaction.
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    amendments::{self, Versions},
    builder::{statement, text, uuid_set},
    period,
};
use jiff::Timestamp;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sqlx::{PgConnection, postgres::PgRow};
use std::{collections::HashMap, sync::LazyLock};

const LIMIT: u64 = MAX_PAYMENTS as u64 + 1;

pub(super) async fn actor(db: &mut PgConnection) -> Result<(bool, bool, String), sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["authorized", "gross", "time_zone"])
            .from(("private", "dashboard_reader"))
            .cross_join(("private", "analytics_actor")),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

pub(in crate::invoice_repository) async fn dashboard_actor(
    db: &mut PgConnection,
) -> Result<(bool, bool, Option<String>, bool), sqlx::Error> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(text("permission").eq("finance.gross.read"))
        .take();
    let lecturer = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(text("role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column(("r", "authorized"))
            .expr(Expr::exists(grant))
            .expr(Expr::col(("m", "organisation_id")).cast_as("text"))
            .expr(Expr::exists(lecturer))
            .from_as(("private", "dashboard_reader"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::val(true),
            )
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

fn window(col: &'static str, from: &str, to: &str) -> Expr {
    let time = |v: &str| {
        Expr::val(v.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    Expr::col(col)
        .gte(time(from))
        .and(Expr::col(col).lt(time(to)))
}
pub(super) async fn payments(
    db: &mut PgConnection,
    from: &str,
    to: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("paid_at"), "paid_at")
            .column("currency")
            .expr_as(text("amount"), "amount")
            .from(("private", "forecast_payment_inputs"))
            .and_where(window("paid_at", from, to))
            .limit(LIMIT),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(in crate::invoice_repository) enum Sessions<'a> {
    Window(&'a str, &'a str),
    Claims(&'a [String]),
    Jobs(&'a [&'a str]),
}
fn sessions(scope: Sessions<'_>) -> SelectStatement {
    const SOURCE: (&str, &str) = ("private", "forecast_active_sessions");
    let mut q = Query::select();
    q.expr_as(text("claim_id"), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .from(SOURCE);
    match scope {
        // Only restrict candidates by date. Retrieve every active date for those claims.
        Sessions::Window(from, to) => {
            let candidates = Query::select()
                .column("claim_id")
                .from(SOURCE)
                .and_where(window("starts_at", from, to))
                .take();
            q.and_where(Expr::col("claim_id").in_subquery(candidates));
        }
        Sessions::Claims(ids) => {
            q.and_where(uuid_set("claim_id", ids));
        }
        Sessions::Jobs(ids) => {
            q.expr_as(text("job_id"), "job_id")
                .and_where(Expr::col("company_internal"))
                .and_where(uuid_set("job_id", ids));
        }
    }
    q
}
pub(in crate::invoice_repository) async fn starts(
    db: &mut PgConnection,
    scope: Sessions<'_>,
) -> Result<HashMap<String, Timestamp>, ReadError> {
    if matches!(scope, Sessions::Claims([])) {
        return Ok(HashMap::new());
    }
    let (sql, args) = statement(&sessions(scope));
    period::claim_starts(db, sqlx::query_with(sql, args)).await
}
pub(in crate::invoice_repository) async fn visit_anchors(
    db: &mut PgConnection,
    jobs: &[&str],
    mut visit: impl FnMut(&PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&sessions(Sessions::Jobs(jobs)));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(&row?)?;
    }
    Ok(())
}

pub(in crate::invoice_repository) enum Scope<'a> {
    Forecast(&'a [&'a str]),
    Internal,
}
fn versions_query(scope: Scope<'_>) -> SelectStatement {
    let filter = match scope {
        Scope::Forecast(ids) => uuid_set("claim_id", ids),
        Scope::Internal => Expr::col("company_internal"),
    };
    Query::select()
        .expr(text("claim_id"))
        .column("version")
        .from(("private", "forecast_versions_v2"))
        .and_where(filter)
        .limit(LIMIT)
        .take()
}
pub(in crate::invoice_repository) async fn versions(
    db: &mut PgConnection,
    scope: Scope<'_>,
) -> Result<Versions, ReadError> {
    let (sql, args) = statement(&versions_query(scope));
    amendments::reduce(db, sqlx::query_with(sql, args), MAX_PAYMENTS).await
}

// Bind arrays once, zip by projection, then decode missing revisions separately from zero.
fn picked(ids: Vec<String>, numbers: Vec<Option<i32>>) -> SelectStatement {
    let wire = numbers
        .into_iter()
        .map(|n| n.map(|v| v.to_string()).unwrap_or_default())
        .collect::<Vec<_>>();
    let pairs = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(wire).cast_as("text[]")),
            "raw_version",
        )
        .take();
    Query::select()
        .column("id")
        .expr_as(
            Expr::from(Func::cust("nullif").arg(Expr::col("raw_version")).arg(""))
                .cast_as("integer"),
            "rev",
        )
        .from_subquery(pairs, "pairs")
        .take()
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::invoice_repository) enum Projection {
    Forecast,
    Internal,
    Platform,
}
fn rows_query(
    projection: Projection,
    ids: Vec<String>,
    numbers: Vec<Option<i32>>,
    limit: u64,
    with_revisions: bool,
) -> SelectStatement {
    let mut q = Query::select();
    let (base, terms, key) = match projection {
        Projection::Platform => {
            q.columns(["job_currency", "claim_currency", "ledger_currency"]);
            for name in ["ledger_total", "revised_platform", "ledger_platform"] {
                if !with_revisions && name == "revised_platform" {
                    q.expr_as(Expr::val(None::<String>).cast_as("text"), name);
                } else {
                    q.expr_as(text(name), name);
                }
            }
            ("commission_base", "commission_prices", "priced_claim")
        }
        Projection::Forecast | Projection::Internal => {
            for name in [
                "job_id",
                "claim_id",
                "total_amount",
                "gross_total_amount",
                "internal_amount",
            ] {
                q.expr_as(Expr::col(("f", name)).cast_as("text"), name);
            }
            q.columns(["company_internal", "currency"]);
            if with_revisions {
                q.column("revised_total");
            } else {
                q.expr_as(Expr::val(None::<String>).cast_as("text"), "revised_total");
            }
            q.column("internal_fee");
            if projection == Projection::Forecast {
                q.expr_as(text("course_run_id"), "course_run_id");
            } else {
                q.and_where(Expr::col("company_internal"));
            }
            ("forecast_base_v2", "forecast_terms", "claim_id")
        }
    };
    q.from_as(("private", base), "f");
    if with_revisions {
        q.join_subquery(
            JoinType::InnerJoin,
            picked(ids, numbers),
            "picked",
            Expr::col(("picked", "id")).equals(("f", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", terms),
            "m",
            Expr::col(("m", key))
                .equals(("f", "claim_id"))
                .and(Expr::col(("m", "version")).equals(("picked", "rev"))),
        )
        .and_where(
            Expr::col(("picked", "rev"))
                .is_null()
                .or(Expr::col(("m", "version")).is_not_null()),
        );
    } else {
        q.and_where(
            Expr::col(("f", "claim_id")).eq(sea_query::extension::postgres::PgFunc::any(
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
            )),
        );
    }
    q.limit(limit).take()
}
pub(in crate::invoice_repository) async fn rows(
    db: &mut PgConnection,
    projection: Projection,
    ids: Vec<String>,
    numbers: Vec<Option<i32>>,
    maximum: usize,
) -> Result<Vec<PgRow>, ReadError> {
    let count = ids.len();
    if count != numbers.len() {
        return Err(ReadError::Invalid);
    }
    if count == 0 {
        return Ok(vec![]);
    }
    let with_revisions = numbers.iter().any(Option::is_some);
    let (sql, args) = statement(&rows_query(
        projection,
        ids,
        numbers,
        maximum as u64 + 1,
        with_revisions,
    ));
    let rows = sqlx::query_with(sql, args).fetch_all(db).await?;
    if rows.len() > maximum {
        return Err(ReadError::TooLarge);
    }
    if rows.len() != count {
        return Err(ReadError::Invalid);
    }
    Ok(rows)
}
pub(in crate::invoice_repository) async fn company(
    db: &mut PgConnection,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr_as(text("organisation_id"), "organisation_id")
        .columns([
            "organisation_name",
            "currency",
            "own_only",
            "requested_total",
        ])
        .expr_as(text("gross_total_amount"), "gross_total_amount")
        .from(("private", "dashboard_company_inputs"));
    for key in ["organisation_name", "currency", "organisation_id"] {
        q.order_by(("dashboard_company_inputs", key), Order::Asc);
    }
    let (sql, args) = statement(q.limit(LIMIT));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(in crate::invoice_repository) fn session_signatures() -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            Sessions::Window("", ""),
            Sessions::Jobs(&[]),
            Sessions::Claims(&[]),
        ]
        .map(|s| sessions(s).build(PostgresQueryBuilder).0)
    });
    static S: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    &*S
}
pub(in crate::invoice_repository) fn version_signatures() -> &'static [String; 2] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [Scope::Forecast(&[]), Scope::Internal]
            .map(|s| versions_query(s).build(PostgresQueryBuilder).0)
    });
    &SQL
}
pub(in crate::invoice_repository) fn signature(p: Projection) -> &'static str {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            Projection::Forecast,
            Projection::Internal,
            Projection::Platform,
        ]
        .map(|s| {
            rows_query(s, vec![], vec![], 1, true)
                .build(PostgresQueryBuilder)
                .0
        })
    });
    &SQL[p as usize]
}

pub(super) async fn offers(
    db: &mut PgConnection,
    start: Timestamp,
    end: Timestamp,
    now: Timestamp,
) -> Result<Vec<crate::invoice_repository::vacancies::Offer>, ReadError> {
    use crate::invoice_repository::vacancies;
    use sqlx::IntoArguments;
    let at = |s: Timestamp| {
        Expr::val(s.to_string())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    let jobs = Query::select()
        .column("job_id")
        .from(("private", "forecast_schedule"))
        .and_where(Expr::col("starts_at").gte(at(start)))
        .and_where(Expr::col("starts_at").lt(at(end)))
        .and_where(Expr::col("starts_at").gt(at(now)))
        .take();
    let mut q = Query::select();
    q.expr_as(text("job_id"), "job_id")
        .expr_as(Expr::col("capacity").cast_as("bigint"), "capacity")
        .column("currency")
        .expr_as(text("rate_unit"), "rate_unit")
        .expr_as(text("total_amount"), "total_amount")
        .columns(["time_zone", "pricing_mode", "company_internal"]);
    for field in [
        "offer_rate",
        "offer_total",
        "fixed",
        "daily",
        "platform_percent_override",
        "regular_percent",
        "senior_percent",
        "internal_amount",
        "internal_fee",
        "claim_deadline",
    ] {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.from(("private", "forecast_offer_inputs_v2"))
            .and_where(Expr::col("job_id").in_subquery(jobs)),
    );
    vacancies::available(
        db,
        sqlx::query_with(sql, args.into_arguments()),
        vacancies::Scope::Forecast(now),
        start,
        end,
    )
    .await
}

pub(super) async fn schedules(
    db: &mut PgConnection,
    ids: Vec<String>,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "forecast_schedule"))
            .and_where(
                Expr::col("job_id").eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
                )),
            )
            .limit(LIMIT),
    );
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}
pub(super) async fn requests(db: &mut PgConnection) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .columns(["currency", "amount"])
            .expr_as(text("sessions"), "sessions")
            .from(("private", "forecast_request_inputs"))
            .limit(LIMIT),
    );
    period::bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_reader_permits_exact_runtime_queries_with_bound_inputs() {
        let ids = ["claim-probe", "other-probe"];
        let keys = ids.map(str::to_owned);
        let check = |view: &str, query: SelectStatement| {
            let (sql, _) = statement(&query);
            assert!(
                amendments::revision_statements(view).contains(&sql.0.as_str()),
                "{view}"
            );
            assert!(ids.iter().all(|id| !sql.0.contains(*id)));
        };
        for scope in [
            Sessions::Window(ids[0], ids[1]),
            Sessions::Jobs(&ids),
            Sessions::Claims(&keys),
        ] {
            check("forecast_active_sessions", sessions(scope));
        }
        for scope in [Scope::Forecast(&ids), Scope::Internal] {
            check("forecast_versions_v2", versions_query(scope));
        }
        for (projection, view) in [
            (Projection::Forecast, "forecast_terms"),
            (Projection::Internal, "forecast_terms"),
            (Projection::Platform, "commission_prices"),
        ] {
            check(
                view,
                rows_query(projection, keys.to_vec(), vec![None, Some(0)], 101, true),
            );
            let (unrevised, _) = statement(&rows_query(
                projection,
                keys.to_vec(),
                vec![None, None],
                101,
                false,
            ));
            assert!(!unrevised.0.contains("LEFT JOIN"), "{}", unrevised.0);
            assert!(!unrevised.0.contains(view), "{}", unrevised.0);
        }
    }
}
