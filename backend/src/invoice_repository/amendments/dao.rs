//! Runtime and installer share one statement shape, including NULL revisions.
//! All values remain bound. Never vary the projection based on caller data.
use crate::invoice_repository::builder::uuid;
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};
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
