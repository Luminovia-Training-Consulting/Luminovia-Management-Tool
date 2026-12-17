use crate::commands::setting;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn register_snapshots() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "source"),
            ("e", "invoice_ids"),
            ("e", "records"),
            ("e", "created_at"),
            ("e", "sha256"),
            ("e", "requires_gross"),
        ])
        .from_as(("private", "accounting_exports"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::col(("a", "id")).equals(("e", "actor_id")),
        )
        .and_where(
            Expr::col(("e", "requires_gross"))
                .eq(false)
                .or(Expr::col(("a", "gross"))),
        )
        .and_where(
            Expr::col(("e", "source"))
                .ne("lecturer_all")
                .or(Expr::col(("a", "finance"))),
        )
        .take()
}

pub(super) fn register_lecturer() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "currency"),
            ("i", "total_amount"),
            ("i", "status"),
            ("i", "created_at"),
            ("v", "document_id"),
        ])
        .expr_as(Expr::col(("v", "id")), "document_version_id")
        .expr_as(Expr::col(("v", "sha256")), "document_sha256")
        .from_as(("public", "invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("i", "document_version_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            setting("luminovia.register_source")
                .eq("own")
                .and(Expr::col(("i", "user_id")).equals(("a", "id")))
                .or(setting("luminovia.register_source")
                    .eq("lecturer_all")
                    .and(Expr::col(("a", "finance")))),
        )
        .take()
}

pub(super) fn register_lecturer_links() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "invoice_id"),
            ("x", "claim_id"),
            ("x", "active"),
            ("c", "job_id"),
            ("j", "title"),
            ("customer", "customer_name"),
        ])
        .from_as(("public", "invoice_items"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "register_lecturer"),
            "i",
            Expr::col(("i", "id")).equals(("x", "invoice_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("x", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "customer",
            Expr::col(("customer", "id"))
                .equals(("j", "id"))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_customer_jobs"), "x")
                        .and_where(Expr::col(("x", "id")).equals(("j", "id")))
                        .take(),
                )),
        )
        .take()
}

pub(super) fn register_lecturer_paid() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "invoice_id"),
            ("p", "id"),
            ("p", "amount"),
            ("p", "currency"),
            ("p", "paid_at"),
            ("p", "reference"),
            ("p", "voided_at"),
            ("p", "void_reason"),
            ("p", "created_at"),
        ])
        .from_as(("public", "payment_records"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "register_lecturer"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .take()
}

pub(super) fn register_customer() -> SelectStatement {
    let privileged = Query::select()
        .expr_as(
            Expr::col(("i", "accepted_charge_total"))
                .cast_as("text")
                .cast_as("numeric"),
            "accepted_charge_total",
        )
        .column(("i", "difference_reason"))
        .column(("i", "claim_references"))
        .and_where(Expr::col(("a", "gross")))
        .and_where(setting("luminovia.register_source").eq("customer"))
        .take();
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "currency"),
            ("i", "total_amount"),
            ("i", "created_at"),
            ("i", "document_id"),
            ("i", "document_version_id"),
            ("i", "document_sha256"),
            ("i", "organisation_id"),
        ])
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .expr_as(
            Expr::col(("privileged_fields", "accepted_charge_total")),
            "accepted_charge_total",
        )
        .columns([
            ("privileged_fields", "difference_reason"),
            ("privileged_fields", "claim_references"),
        ])
        .from_as(("private", "accounting_customer_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("i", "organisation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .join_lateral(
            JoinType::LeftJoin,
            privileged,
            "privileged_fields",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("i", "organisation_id")),
        )
        .and_where(
            setting("luminovia.register_source")
                .eq("company")
                .and(Expr::col(("m", "organisation_id")).is_not_null())
                .or(setting("luminovia.register_source").eq("customer").and(
                    Expr::col(("a", "gross")).or(Expr::col(("m", "organisation_id")).is_not_null()),
                )),
        )
        .take()
}

pub(super) fn register_customer_links() -> SelectStatement {
    let claim_references = Expr::col(("i", "claim_references"));
    let series = sea_query::TableRef::FunctionCall(
        Func::cust("pg_catalog.generate_series")
            .arg(1)
            .arg(Func::cust("pg_catalog.jsonb_array_length").arg(claim_references.clone())),
        "r".into(),
    );
    let item = claim_references.binary(PgBinOper::GetJsonField, Expr::col(("r", "r")).sub(1));
    let visible = Query::select()
        .expr_as(
            item.clone().binary(PgBinOper::CastJsonField, "claim_id"),
            "claim_id",
        )
        .and_where(Expr::col(("c", "claim_references")).is_not_null())
        .take();
    Query::select()
        .expr_as(Expr::col(("i", "id")), "invoice_id")
        .expr_as(Expr::col(("r", "r")).cast_as("bigint"), "pos")
        .expr_as(
            item.clone().binary(PgBinOper::CastJsonField, "job_id"),
            "job_id",
        )
        .expr_as(item.binary(PgBinOper::CastJsonField, "title"), "title")
        .column(("visible", "claim_id"))
        .from_as(("private", "accounting_customer_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "register_customer"),
            "c",
            Expr::col(("c", "id")).equals(("i", "id")),
        )
        .cross_join(series)
        .join_lateral(JoinType::LeftJoin, visible, "visible", Expr::val(true))
        .take()
}

pub(super) fn register_customer_paid() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "invoice_id"),
            ("p", "id"),
            ("p", "amount"),
            ("i", "currency"),
            ("p", "paid_at"),
            ("p", "reference"),
            ("p", "reverses_id"),
            ("p", "created_at"),
        ])
        .from_as(("private", "accounting_customer_payments"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "register_customer"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .take()
}

pub(super) fn register_notes() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "invoice_id"),
            ("c", "id"),
            ("c", "reference"),
            ("c", "issued_on"),
            ("c", "currency"),
            ("c", "amount"),
            ("c", "reason"),
            ("c", "document_id"),
            ("c", "document_version_id"),
            ("c", "document_sha256"),
            ("c", "created_at"),
        ])
        .from_as(("private", "accounting_customer_credit_notes"), "c")
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "analytics_actor"))
                .and_where(Expr::col("gross"))
                .take(),
        ))
        .take()
}
