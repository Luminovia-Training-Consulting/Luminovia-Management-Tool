//! Runtime and installer share one statement shape, including NULL revisions.
//! All values remain bound. Never vary the projection based on caller data.
use super::{INVALID, ReadError, Result, Versions};
use crate::invoice_repository::builder::uuid;
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};
use sqlx::{PgConnection, Row};
use std::sync::LazyLock;

fn revision(alias: &'static str, version: Option<i32>) -> Expr {
    let field = Expr::col((alias, "version"));
    let input = Expr::val(version).cast_as("integer");
    field
        .clone()
        .eq(input.clone())
        .or(field.is_null().and(input.is_null()))
}

pub(in crate::invoice_repository) fn own(
    actor: &str,
    claim: &str,
    version: Option<i32>,
) -> SelectStatement {
    let uid: Expr = Func::cust("auth.uid").into();
    Query::select()
        .expr_as(Expr::col(("f", "amount")).cast_as("text"), "amount")
        .expr_as(
            Expr::col(("f", "total_amount")).cast_as("text"),
            "total_amount",
        )
        .column(("f", "currency"))
        .column(("f", "terms"))
        .column(("f", "rate_unit"))
        .column(("f", "internal_total"))
        .column(("f", "revised_amount"))
        .column(("f", "revised_total"))
        .column(("f", "revised_unit"))
        .column(("f", "revised_terms"))
        .column(("f", "revised_currency"))
        .column(("c", "terms_version"))
        .expr_as(Expr::col(("c", "created_at")).cast_as("text"), "created_at")
        .from_as(("private", "discovery_owned_index"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discovery_assignment"),
            "c",
            Expr::col(("c", "id")).equals(("o", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "discovery_revision_fee"),
            "f",
            Expr::col(("f", "id")).equals(("o", "id")),
        )
        .and_where(uid.eq(uuid(actor)))
        .and_where(Expr::col(("o", "id")).eq(uuid(claim)))
        .and_where(revision("f", version))
        .to_owned()
}

pub(in crate::invoice_repository) fn confirmation(
    key: &str,
    version: Option<i32>,
) -> SelectStatement {
    Query::select()
        .column(("c", "status"))
        .expr_as(Expr::col(("c", "created_at")).cast_as("text"), "created_at")
        .expr_as(Expr::col(("c", "amended")).cast_as("text"), "amended")
        .column(("c", "display_name"))
        .column(("c", "title"))
        .column(("c", "description"))
        .column(("c", "time_zone"))
        .column(("c", "delivery_type"))
        .column(("c", "accepted_title"))
        .column(("c", "accepted_scope"))
        .column(("c", "accepted_zone"))
        .column(("c", "accepted_mode"))
        .column(("c", "terms_version"))
        .column(("c", "contract_version"))
        .column(("p", "customer_name"))
        .column(("p", "revised"))
        .column(("p", "location"))
        .expr_as(Expr::col(("f", "id")).is_not_null(), "fee_visible")
        .expr_as(Expr::col(("f", "amount")).cast_as("text"), "amount")
        .expr_as(
            Expr::col(("f", "total_amount")).cast_as("text"),
            "total_amount",
        )
        .column(("f", "currency"))
        .column(("f", "terms"))
        .column(("f", "rate_unit"))
        .column(("f", "internal_total"))
        .column(("f", "revised_amount"))
        .column(("f", "revised_total"))
        .column(("f", "revised_unit"))
        .column(("f", "revised_terms"))
        .column(("f", "revised_currency"))
        .expr_as(
            Expr::col(("f", "training_snapshot")).cast_as("text"),
            "training_snapshot",
        )
        .from_as(("private", "discovery_revision_terms"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_revision_place"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "id"))
                .and(revision("p", version)),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "discovery_revision_fee"),
            "f",
            Expr::col(("f", "id"))
                .equals(("c", "id"))
                .and(revision("f", version)),
        )
        .and_where(Expr::col(("c", "id")).eq(uuid(key)))
        .and_where(revision("c", version))
        .to_owned()
}

static QUERIES: LazyLock<[String; 2]> = LazyLock::new(|| {
    [
        own("", "", None).build(PostgresQueryBuilder).0,
        confirmation("", None).build(PostgresQueryBuilder).0,
    ]
});
pub(super) fn allowed(include_own: bool) -> &'static [&'static str] {
    static ALLOWED: LazyLock<[&str; 2]> = LazyLock::new(|| [&QUERIES[0], &QUERIES[1]]);
    if include_own {
        &ALLOWED[..]
    } else {
        &ALLOWED[1..]
    }
}

/// Stream bounded claim versions without collecting the entire revision history.
pub(in crate::invoice_repository) async fn reduce<'query>(
    db: &mut PgConnection,
    query: sqlx::query::Query<
        'query,
        sqlx::Postgres,
        impl sqlx::IntoArguments<sqlx::Postgres> + 'query,
    >,
    max_claims: usize,
) -> Result<Versions> {
    let mut rows = query.fetch(db);
    let mut selected = Versions::new();
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        count += 1;
        if count > crate::invoice_repository::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let row = row?;
        let key: &str = row.try_get(0)?;
        let version: Option<i32> = row.try_get(1)?;
        // The left join supplies a single NULL for an unamended claim.
        if let Some(current) = selected.get_mut(key) {
            if current.is_none() || version.is_none() || *current == version {
                return Err(INVALID);
            }
            *current = std::cmp::max(*current, version);
        } else {
            selected.insert(key.to_owned(), version);
            if selected.len() > max_claims {
                return Err(INVALID);
            }
        }
    }
    Ok(selected)
}

/// Enumerate visible revision numbers under the caller's transaction and scope.
pub(in crate::invoice_repository) async fn latest(
    db: &mut sqlx::PgConnection,
    scope: super::ScopeFor<'_>,
) -> super::Result<super::Versions> {
    use super::ScopeFor;
    use crate::invoice_repository::builder::statement;

    let mut query = Query::select().to_owned();
    match scope {
        ScopeFor::OwnJobs { actor, jobs } => {
            query
                .expr(Expr::col(("v", "id")).cast_as("text"))
                .column(("v", "version"))
                .from_as(("private", "discovery_versions"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "discovery_owned_index"),
                    "o",
                    Expr::col(("o", "id")).equals(("v", "id")),
                )
                .and_where(Expr::from(Func::cust("auth.uid")).eq(uuid(actor)))
                .and_where(Expr::col(("o", "job_id")).eq(
                    sea_query::extension::postgres::PgFunc::any(
                        Expr::val(jobs.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                    ),
                ));
        }
        ScopeFor::Dashboard(ids) => {
            query
                .expr(Expr::col(("v", "id")).cast_as("text"))
                .column(("v", "version"))
                .from_as(("private", "discovery_versions"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "discovery_owned_index"),
                    "o",
                    Expr::col(("o", "id")).equals(("v", "id")),
                )
                .and_where(
                    Expr::col(("o", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                        Expr::val(ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>())
                            .cast_as("text[]")
                            .cast_as("uuid[]"),
                    )),
                );
        }
        ScopeFor::Confirmation(id) => {
            query
                .expr(Expr::col("id").cast_as("text"))
                .column("version")
                .from(("private", "discovery_versions"))
                .and_where(Expr::col("id").eq(uuid(id)));
        }
    }
    query.limit(50001);
    let (sql, args) = statement(&query);
    reduce(db, sqlx::query_with(sql, args), 250).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_reader_allowlist_is_stable_across_versions() {
        let actor = "actor-test";
        let key = "claim-test";
        for version in [None, Some(1), Some(i32::MAX)] {
            let (mine, _) =
                crate::invoice_repository::builder::statement(&own(actor, key, version));
            let (terms, _) =
                crate::invoice_repository::builder::statement(&confirmation(key, version));
            assert_eq!(allowed(true), [mine.0.as_str(), terms.0.as_str()]);
            assert_eq!(allowed(false), [terms.0.as_str()]);
            assert!(!mine.0.contains(actor));
            assert!(!terms.0.contains(key));
        }
    }
}
