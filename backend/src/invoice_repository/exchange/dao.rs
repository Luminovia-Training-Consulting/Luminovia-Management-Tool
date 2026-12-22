//! Scope and stream only records visible to the active import session.
use super::{BAD, LIMIT, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, Order, Query, extension::postgres::PgFunc};
type Rows<'a, T> = BoxStream<'a, std::result::Result<T, sqlx::Error>>;
type Candidate = (String, String, Option<String>);

fn candidates_query(
    kind: &str,
    ids: Vec<String>,
    unowned: bool,
    starts: Vec<String>,
    titles: Vec<String>,
) -> Result<Option<sea_query::SelectStatement>> {
    let (view, slots) = match kind {
        "course_template" => ("exchange_templates", None),
        "course_run" => ("exchange_runs", Some("exchange_run_slots")),
        "job" => ("exchange_jobs", Some("exchange_job_slots")),
        "client_request" => ("exchange_requests", None),
        _ => return Err(BAD),
    };
    if slots.is_none() && titles.is_empty() {
        return Ok(None);
    }
    let mut org = uuid_set("organisation_id", &ids);
    if unowned {
        org = org.or(Expr::col("organisation_id").is_null());
    }
    let mut q = Query::select();
    q.expr(text("id"))
        .column("title")
        .expr(text("organisation_id"))
        .from_as(("private", view), "m")
        .and_where(org)
        .and_where(Expr::col("title").is_not_null())
        .order_by(("m", "id"), Order::Asc);
    if let Some(slots) = slots {
        let mut first = Query::select();
        first
            .column(("s", "id"))
            .from_as(("private", slots), "s")
            .and_where(Expr::col(("s", "id")).equals(("m", "id")))
            .and_where(Expr::col(("s", "starts_at")).eq(PgFunc::any(
                Expr::val(starts).cast_as("text[]").cast_as("timestamptz[]"),
            )));
        q.and_where(Expr::exists(first));
    } else {
        q.and_where(
            Expr::from(Func::lower(
                Func::cust("pg_catalog.btrim").arg(Expr::col("title")),
            ))
            .eq(PgFunc::any(Expr::val(titles).cast_as("text[]"))),
        );
    }
    Ok(Some(q))
}

pub(super) fn candidates<'a>(
    db: &'a mut PgConnection,
    kind: &str,
    ids: Vec<String>,
    unowned: bool,
    starts: Vec<String>,
    titles: Vec<String>,
) -> Result<Option<Rows<'a, Candidate>>> {
    let Some(q) = candidates_query(kind, ids, unowned, starts, titles)? else {
        return Ok(None);
    };
    let (sql, args) = statement(&q);
    Ok(Some(sqlx::query_as_with(sql, args).fetch(db)))
}
pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[String],
    job: bool,
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from((
                "private",
                if job {
                    "exchange_job_slots"
                } else {
                    "exchange_run_slots"
                },
            ))
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc)
            .order_by("starts_at", Order::Asc)
            .order_by("ends_at", Order::Asc)
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

// Use the same hash as every other advisory-lock client, independent of server encoding.
pub(super) async fn lock_keys(db: &mut PgConnection, keys: Vec<String>) -> Result<Vec<i64>> {
    let mut unpack = Query::select();
    unpack.expr_as(
        Func::cust("unnest").arg(Expr::val(keys).cast_as("text[]")),
        "k",
    );
    let (sql, args) = statement(
        Query::select()
            .expr(
                Func::cust("pg_catalog.hashtextextended")
                    .arg(Expr::col("k"))
                    .arg(0_i64),
            )
            .from_subquery(unpack, "keys"),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn title_filter_applies_to_templates_and_requests_and_skips_empty() {
        for kind in ["course_template", "client_request"] {
            assert!(
                candidates_query(kind, vec![], true, vec![], vec![])
                    .unwrap()
                    .is_none(),
                "{kind} empty titles should skip query"
            );
            let sql = candidates_query(
                kind,
                vec![],
                true,
                vec![],
                vec!["security basics".to_owned()],
            )
            .unwrap()
            .unwrap()
            .build(PostgresQueryBuilder)
            .0;
            assert!(
                sql.contains(r#"LOWER(pg_catalog.btrim("title")) = ANY(CAST("#),
                "{kind}: {sql}"
            );
        }
    }
}
