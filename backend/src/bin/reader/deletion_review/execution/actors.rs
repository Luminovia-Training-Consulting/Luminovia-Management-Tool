use crate::commands::{setting, setting_uuid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}

pub(super) fn review() -> [SelectStatement; 2] {
    let selected = Query::select()
        .columns([("e", "id"), ("e", "target"), ("e", "kind"), ("e", "admin")])
        .from_as(("private", "deletion_execution_context"), "e")
        .and_where(Expr::col(("e", "applied")).not())
        .and_where(Expr::col(("e", "kind")).eq(setting("luminovia.review_kind")))
        .and_where(
            Expr::col(("e", "target")).eq(Func::cust("NULLIF")
                .arg(setting("luminovia.review_id"))
                .arg("")
                .cast_as("uuid")),
        )
        .take();
    let room = Query::select()
        .expr_as(Expr::col(("e", "id")), "id")
        .expr_as(Expr::col(("e", "room_id")).cast_as("uuid"), "target")
        .expr_as(Expr::val("chat_room"), "kind")
        .column(("e", "admin"))
        .from_as(("private", "deletion_execution_context"), "e")
        .and_where(Expr::col(("e", "applied")))
        .and_where(Expr::col(("e", "kind")).eq("message"))
        .and_where(Expr::col(("e", "room_id")).eq(setting("luminovia.review_id")))
        .and_where(setting("luminovia.review_kind").eq("chat_room"))
        .take();
    [selected, room]
}

fn document_review() -> SelectStatement {
    let conflicted_paths = Query::select()
        .expr(Expr::val(1))
        .from_function(
            Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("other_op", "objects"))),
            "entry",
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "object_path"))
                .eq(Expr::col("entry").binary(PgBinOper::CastJsonField, "path")),
        )
        .and_where(Expr::col(("v", "document_id")).equals(("d", "id")))
        .take();
    let operation_fence = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "other_op")
        .and_where(Expr::col(("other_op", "id")).ne(Expr::col(("op", "id"))))
        .and_where(
            Expr::col(("other_op", "kind"))
                .eq("document")
                .and(Expr::col(("other_op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("other_op", "status")).ne("completed").and(
                    Expr::col(("other_op", "kind"))
                        .eq("account")
                        .and(Expr::col(("other_op", "target_id")).is_in([
                            Expr::col(("d", "owner_id")),
                            Expr::col(("d", "uploaded_by")),
                        ]))
                        .or(Expr::col(("other_op", "kind"))
                            .eq("job")
                            .and(Expr::col(("other_op", "target_id")).equals(("d", "job_id"))))
                        .or(Expr::col(("other_op", "kind"))
                            .eq("chat_room")
                            .and(Expr::col(("other_op", "target_id")).equals(("d", "room_id"))))
                        .or(exists(conflicted_paths)),
                )),
        )
        .take();
    Query::select()
        .columns([("e", "id"), ("e", "target"), ("e", "kind")])
        .from_as(("private", "deletion_execution_context"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_operations"),
            "op",
            Expr::col(("op", "actor_id"))
                .equals(("e", "id"))
                .and(Expr::col(("op", "kind")).equals(("e", "kind")))
                .and(Expr::col(("op", "target_id")).equals(("e", "target")))
                .and(
                    Expr::col(("op", "id")).eq(Func::cust("NULLIF")
                        .arg(setting("luminovia.removal_operation"))
                        .arg("")
                        .cast_as("uuid")),
                ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("e", "target")),
        )
        .and_where(Expr::col(("e", "applied")).not())
        .and_where(Expr::col(("e", "kind")).eq("document"))
        .and_where(Expr::col(("d", "deleted_at")).is_not_null())
        .and_where(Expr::col(("e", "kind")).eq(setting("luminovia.deletion_review_kind")))
        .and_where(Expr::col(("e", "target")).eq(setting_uuid("luminovia.deletion_review_target")))
        .and_where(
            Expr::col(("op", "authority"))
                .eq("owner")
                .and(Expr::col(("d", "owner_id")).equals(("e", "id")))
                .or(Expr::col(("op", "authority"))
                    .eq("admin")
                    .and(Expr::col(("e", "admin")))),
        )
        .and_where(exists(operation_fence).not())
        .take()
}

fn account_review() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "target"), ("e", "kind")])
        .from_as(("private", "deletion_execution_context"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "removal_operations"),
            "o",
            Expr::col(("o", "kind"))
                .eq("account")
                .and(Expr::col(("o", "actor_id")).equals(("e", "id")))
                .and(Expr::col(("o", "target_id")).equals(("e", "target"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "target"))
                .and(Expr::col(("p", "active")).not()),
        )
        .and_where(Expr::col(("e", "applied")).not())
        .and_where(Expr::col(("e", "kind")).eq("account"))
        .and_where(setting("luminovia.deletion_review_kind").eq("account"))
        .and_where(
            Expr::col(("e", "target"))
                .cast_as("text")
                .eq(setting("luminovia.deletion_review_target")),
        )
        .and_where(
            Expr::col(("e", "target"))
                .cast_as("text")
                .eq(setting("luminovia.removal_account")),
        )
        .take()
}

pub(super) fn other(accounts: bool) -> Vec<SelectStatement> {
    let mut statements = vec![document_review()];
    if accounts {
        statements.push(account_review());
    }
    statements
}

#[test]
fn document_and_account_reviews_keep_distinct_target_settings() {
    let document = document_review().to_string(sea_query::PostgresQueryBuilder);
    let account = account_review().to_string(sea_query::PostgresQueryBuilder);
    assert!(document.contains("jsonb_array_elements") && document.contains("document_versions"));
    assert!(!document.contains("'luminovia.removal_account'"));
    assert!(account.contains("'luminovia.removal_account'"));
    assert_eq!(other(false).len(), 1);
    assert_eq!(other(true).len(), 2);
}
