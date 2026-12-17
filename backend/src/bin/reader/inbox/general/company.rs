//! Company finance and order notice projections.
use super::permission;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn notice_invoices() -> SelectStatement {
    Query::select()
        .columns([("i", "id"), ("i", "number"), ("i", "status")])
        .expr_as(Expr::col(("i", "user_id")).equals(("a", "id")), "mine")
        .from_as(("public", "invoices"), "i")
        .join_as(
            JoinType::CrossJoin,
            ("private", "notice_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "edition")).eq("internal"))
        .and_where(Expr::col(("a", "participant")).eq(false))
        .and_where(
            Expr::col(("i", "user_id"))
                .equals(("a", "id"))
                .or(Expr::col(("i", "status"))
                    .eq("submitted")
                    .and(permission("finance.manage"))),
        )
        .take()
}

pub(super) fn notice_contacts() -> SelectStatement {
    Query::select()
        .column(("m", "organisation_id"))
        .from_as(("public", "client_organisation_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("m", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notice_actor"),
            "a",
            Expr::col(("a", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("a", "edition")).eq("internal")),
        )
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("client"))
                .take(),
        ))
        .take()
}

pub(super) fn notice_orders() -> SelectStatement {
    let email_ok = Func::cust("pg_catalog.length")
        .arg(Expr::col(("u", "email")))
        .lte(254)
        .and(Expr::col(("u", "email")).binary(
            PgBinOper::Regex,
            "^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\\.[^[:space:]<>@,;]+$",
        ));
    Query::select()
        .column(("n", "id"))
        .expr_as(Expr::col(("x", "id")), "request_id")
        .expr_as(
            Expr::col(("x", "payload")).binary(PgBinOper::CastJsonField, "title"),
            "request_title",
        )
        .expr_as(Expr::col(("j", "title")), "job_title")
        .expr_as(Expr::col(("linked", "id")), "linked_id")
        .expr_as(Expr::col(("j", "status")), "job_status")
        .expr_as(Expr::col(("c", "status")), "assignment_status")
        .from_as(("private", "customer_order_receipts"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "notice_items"),
            "n",
            Expr::col(("n", "id")).equals(("r", "notification_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notice_contacts"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .eq(crate::commands::uid())
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "x",
            Expr::col(("x", "id")).equals(("r", "request_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_job_owners"),
            "owner",
            Expr::col(("owner", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "linked",
            Expr::col(("linked", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("linked", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .and_where(Expr::col(("r", "organisation_id")).eq(Func::coalesce([
            Expr::col(("x", "organisation_id")),
            Expr::col(("owner", "organisation_id")),
        ])))
        .and_where(email_ok)
        .take()
}

#[test]
fn company_notices_keep_permissions_and_confirmed_email_fences() {
    use sea_query::PostgresQueryBuilder;
    let invoices = notice_invoices().to_string(PostgresQueryBuilder);
    let contacts = notice_contacts().to_string(PostgresQueryBuilder);
    let orders = notice_orders().to_string(PostgresQueryBuilder);
    assert!(invoices.contains("finance.manage") && invoices.contains("submitted"));
    assert!(invoices.contains("participant") && invoices.contains("mine"));
    assert!(contacts.contains("client_organisation_memberships"));
    assert!(contacts.contains("archived_at") && contacts.contains("reader_roles"));
    assert!(orders.contains("email_confirmed_at") && orders.contains("length"));
    assert!(orders.contains("client_course_requests") && orders.contains("job_claims"));
    assert!(orders.contains("organisation_id") && orders.contains("request_title"));
    assert!(orders.contains(r#""j"."title" AS "job_title""#));
}
