//! Read-only projections for the reviewed candidate upgrade witness.

use sea_query::{
    Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query, SelectStatement, UnionType,
};

const UUID_SLOTS: [(&str, &str); 5] = [
    ("__candidate_actor_uuid__", "actorId"),
    ("__candidate_contract_uuid__", "contractId"),
    ("__candidate_invoice_uuid__", "invoiceId"),
    ("__candidate_claim_one_uuid__", "claim1"),
    ("__candidate_claim_two_uuid__", "claim2"),
];

fn uuid(slot: usize) -> Expr {
    Expr::val(UUID_SLOTS[slot].0).cast_as("uuid")
}

fn empty_rows() -> Expr {
    Expr::val("[]").cast_as("jsonb")
}

fn read_only(query: SelectStatement) -> String {
    format!(
        "BEGIN READ ONLY;\n{};\nCOMMIT;",
        query.to_string(PostgresQueryBuilder)
    )
}

fn rows(schema: &'static str, table: &'static str, filter: Expr, order: &'static str) -> Expr {
    // All rows come directly from this sorted subquery; there is no intervening join.
    let ordered = Query::select()
        .expr_as(Func::cust("pg_catalog.to_jsonb").arg(Expr::col("r")), "row")
        .from_as((schema, table), "r")
        .and_where(filter)
        .order_by(("r", order), Order::Asc)
        .take();
    let aggregate = Query::select()
        .expr(Func::coalesce([
            Func::cust("pg_catalog.jsonb_agg")
                .arg(Expr::col(("witness", "row")))
                .into(),
            empty_rows(),
        ]))
        .from_subquery(ordered, "witness")
        .take();
    Expr::SubQuery(None, Box::new(aggregate.into()))
}

pub fn financial_snapshot(two_claims: bool, revenue: bool) -> String {
    let claim_ids = || (3..if two_claims { 5 } else { 4 }).map(uuid);
    let claims = |column| Expr::col(("r", column)).is_in(claim_ids());
    let by_id = |column, slot| Expr::col(("r", column)).eq(uuid(slot));
    let version = |table, slot| {
        Query::select()
            .column("document_version_id")
            .from(("public", table))
            .and_where(Expr::col("id").eq(uuid(slot)))
            .take()
    };
    let mut versions = version("contracts", 1);
    versions.union(UnionType::Distinct, version("invoices", 2));
    let payload = [
        (
            "claims",
            rows(
                "public",
                "job_claims",
                claims("id").and(by_id("lecturer_id", 0)),
                "id",
            ),
        ),
        (
            "sessions",
            rows("public", "assignment_sessions", claims("claim_id"), "id"),
        ),
        (
            "contracts",
            rows("public", "contracts", by_id("id", 1), "id"),
        ),
        (
            "receipts",
            rows(
                "public",
                "contract_acceptances",
                by_id("contract_id", 1),
                "id",
            ),
        ),
        ("invoices", rows("public", "invoices", by_id("id", 2), "id")),
        (
            "items",
            rows(
                "public",
                "invoice_items",
                by_id("invoice_id", 2),
                "claim_id",
            ),
        ),
        (
            "payments",
            rows("public", "payment_records", by_id("invoice_id", 2), "id"),
        ),
        (
            "versions",
            rows(
                "public",
                "document_versions",
                Expr::col(("r", "id")).in_subquery(versions),
                "id",
            ),
        ),
        (
            "revenue",
            if revenue {
                rows(
                    "private",
                    "claim_revenue_ledger",
                    claims("claim_id"),
                    "claim_id",
                )
            } else {
                empty_rows()
            },
        ),
    ];
    let object = Func::cust("pg_catalog.jsonb_build_object").args(
        payload
            .into_iter()
            .flat_map(|(key, value)| [Expr::val(key), value]),
    );
    let mut sql = read_only(
        Query::select()
            .expr(Expr::from(object).cast_as("text"))
            .take(),
    );
    // psql quotes these variables as SQL literals before PostgreSQL casts them to UUID.
    for (marker, variable) in UUID_SLOTS {
        sql = sql.replace(&format!("'{marker}'"), &format!(":'{variable}'"));
    }
    sql
}

pub fn capabilities() -> String {
    let probes = [
        ("invoices", "pg_catalog.to_regclass", "public.invoices"),
        (
            "commission",
            "pg_catalog.to_regclass",
            "private.claim_revenue_ledger",
        ),
        (
            "jobOffers",
            "pg_catalog.to_regprocedure",
            "public.job_offers()",
        ),
        (
            "rolePricing",
            "pg_catalog.to_regclass",
            "private.compensation_policy",
        ),
    ];
    let object = Func::cust("pg_catalog.json_build_object").args(probes.into_iter().flat_map(
        |(key, function, relation)| {
            [
                Expr::val(key),
                Expr::from(Func::cust(function).arg(relation)).is_not_null(),
            ]
        },
    ));
    read_only(Query::select().expr(object).take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_uses_quoted_uuid_slots_and_optional_ledger() {
        let baseline = financial_snapshot(false, false);
        assert!(baseline.starts_with("BEGIN READ ONLY;\n"));
        assert!(baseline.ends_with("\nCOMMIT;"));
        for slot in ["actorId", "contractId", "invoiceId", "claim1"] {
            assert!(baseline.contains(&format!("CAST(:'{slot}' AS uuid)")));
        }
        assert!(!baseline.contains("claim2"));
        assert!(!baseline.contains("claim_revenue_ledger"));
        let upgraded = financial_snapshot(true, true);
        assert!(upgraded.contains("CAST(:'claim2' AS uuid)"));
        assert!(upgraded.contains("\"private\".\"claim_revenue_ledger\""));
        assert!(upgraded.contains("UNION"));
        assert!(upgraded.contains("ORDER BY \"r\".\"claim_id\" ASC"));
    }

    #[test]
    fn capability_checks_use_catalog_lookups_without_selecting_from_optional_objects() {
        let sql = capabilities();
        assert!(sql.contains("pg_catalog.to_regprocedure('public.job_offers()') IS NOT NULL"));
        for (key, table) in [
            ("invoices", "public.invoices"),
            ("commission", "private.claim_revenue_ledger"),
            ("rolePricing", "private.compensation_policy"),
        ] {
            assert!(sql.contains(&format!(
                "'{key}', pg_catalog.to_regclass('{table}') IS NOT NULL"
            )));
        }
    }
}
