use super::Projection;

#[path = "reconciliation/facts.rs"]
mod facts;
#[path = "reconciliation/statement.rs"]
mod statement;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("statement_invoices", statement::statement_invoices()),
    built_view!("statement_payments", statement::statement_payments()),
    built_view!("statement_time", statement::statement_time()),
    built_view!(
        "statement_reservations",
        statement::statement_reservations()
    ),
    built_view!("reconcile_base", statement::reconcile_base()),
    built_view!("reconcile_versions", statement::reconcile_versions()),
    built_view!("reconcile_prices", statement::reconcile_prices()),
    built_view!("reconcile_terms", statement::reconcile_terms()),
    built_view!("reconcile_gross", statement::reconcile_gross()),
    built_view!("reconcile_slots", facts::reconcile_slots()),
    built_view!("reconcile_time", facts::reconcile_time()),
    built_view!("reconcile_delivery", facts::reconcile_delivery()),
    built_view!("reconcile_expenses", facts::reconcile_expenses()),
    built_view!("reconcile_bills", facts::reconcile_bills()),
    built_view!("reconcile_payments", facts::reconcile_payments()),
    built_view!("reconcile_customer", facts::reconcile_customer()),
];

#[test]
fn reconciliation_preserves_finance_scope_and_statement_base_amount() {
    use sea_query::PostgresQueryBuilder;
    let invoices = statement::statement_invoices().to_string(PostgresQueryBuilder);
    assert!(invoices.contains(r#""c"."total_amount" AS "base_amount""#));
    assert!(invoices.contains(r#""i"."user_id" = "actor"."id""#));
    assert!(invoices.contains(r#""c"."lecturer_id" = "actor"."id""#));
    let base = statement::reconcile_base().to_string(PostgresQueryBuilder);
    assert!(base.contains(r#"INNER JOIN "private"."analytics_actor" AS "a" ON "a"."finance""#));
}
