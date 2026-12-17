use crate::commands::{scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn expense_actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "time_zone"),
            ("a", "personal"),
            ("a", "finance"),
        ])
        .expr_as(
            Expr::col(("a", "finance")).and(setting("luminovia.expense_mode").eq("review")),
            "staff",
        )
        .from_as(("private", "analytics_actor"), "a")
        .and_where(Expr::col(("a", "personal")).or(Expr::col(("a", "finance"))))
        .take()
}

pub(super) fn expense_selection() -> SelectStatement {
    let optional = |table, field| {
        Expr::case(Expr::col(("a", "staff")), Expr::col((table, field)))
            .finally(Expr::val(Option::<String>::None))
    };
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "claim_id"),
            ("e", "lecturer_id"),
            ("e", "session_id"),
            ("e", "session_starts_at"),
            ("e", "state"),
            ("e", "revision"),
            ("e", "category"),
            ("e", "spent_on"),
            ("e", "description"),
            ("e", "currency"),
            ("e", "requested_amount"),
            ("e", "approved_amount"),
            ("e", "receipt_version_id"),
            ("e", "review_note"),
            ("e", "invoice_id"),
            ("e", "paid_on"),
            ("e", "payment_reference"),
            ("j", "title"),
            ("j", "course_run_id"),
            ("v", "original_name"),
            ("i", "number"),
        ])
        .expr_as(Expr::col(("i", "status")), "invoice_status")
        .expr_as(optional("p", "display_name"), "lecturer_name")
        .expr_as(optional("o", "id"), "customer_id")
        .expr_as(optional("o", "name"), "customer_name")
        .expr_as(
            Expr::case(
                Expr::col(("a", "staff")).and(Expr::col(("o", "name")).is_null()),
                Expr::col(("j", "customer_name")),
            )
            .finally(Expr::val(Option::<String>::None)),
            "job_customer_name",
        )
        .from_as(("private", "lecturer_expenses"), "e")
        .join_as(
            JoinType::CrossJoin,
            ("private", "expense_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("e", "receipt_version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "lecturer_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("e", "invoice_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("e", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).eq(Func::coalesce([
                Expr::col(("l", "organisation_id")),
                Expr::col(("r", "organisation_id")),
            ])),
        )
        .and_where(Expr::col(("a", "staff")).or(
            Expr::col(("a", "personal")).and(Expr::col(("e", "lecturer_id")).equals(("a", "id"))),
        ))
        .take()
}

pub(super) fn expense_invoices() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("e", "id")), "expense_id")
        .columns([("i", "id"), ("i", "number"), ("i", "issued_on")])
        .from_as(("private", "lecturer_expenses"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoice_items"),
            "x",
            Expr::col(("x", "claim_id"))
                .equals(("e", "claim_id"))
                .and(Expr::col(("x", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id"))
                .equals(("x", "invoice_id"))
                .and(Expr::col(("i", "user_id")).equals(("e", "lecturer_id"))),
        )
        .and_where(Expr::col(("i", "currency")).equals(("e", "currency")))
        .and_where(Expr::col(("i", "status")).is_in(["approved", "paid"]))
        .and_where(Expr::col(("e", "lecturer_id")).ne(uid()))
        .and_where(scalar_field("expense_actor", "staff"))
        .take()
}

pub(super) fn expense_assignments() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "created_at"), ("j", "title")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(scalar_field("expense_actor", "personal"))
        .take()
}

pub(super) fn expense_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "claim_id")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "expense_assignments"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("s", "lecturer_id")).eq(uid()))
        .take()
}

#[test]
fn expense_scope_keeps_staff_only_identity_and_blocks_self_review() {
    use sea_query::PostgresQueryBuilder;
    let selection = expense_selection().to_string(PostgresQueryBuilder);
    assert!(selection.contains(r#"CASE WHEN ("a"."staff") THEN "p"."display_name""#));
    assert!(selection.contains(r#"CASE WHEN ("a"."staff") THEN "o"."id""#));
    let invoices = expense_invoices().to_string(PostgresQueryBuilder);
    assert!(invoices.contains(r#""e"."lecturer_id" <> auth.uid()"#));
    assert!(invoices.contains(r#"SELECT "staff" FROM "private"."expense_actor""#));
}
