use crate::{
    commands::{path, setting, setting_uuid},
    reader_scope::Source,
};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    UnionType, WithClause,
};

fn a(field: &'static str) -> Expr {
    Expr::col(("a", field))
}

pub(super) fn reservation_actor() -> SelectStatement {
    let now = || Func::cust("pg_catalog.statement_timestamp");
    let licensed = Expr::col(("i", "licensed_release"))
        .equals(("i", "installed_release"))
        .and(Expr::col(("i", "starts_at")).lte(now()))
        .and(Expr::col(("i", "expires_at")).gt(now()));
    let client = Query::select()
        .expr(1)
        .from("reader_roles")
        .and_where(Expr::col("role").eq("client"))
        .take();
    let mut actor = Query::select();
    actor
        .columns([("a", "id"), ("a", "operational"), ("a", "participant")])
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(Func::coalesce([licensed, Expr::val(false)]), "licensed")
        .expr_as(path(), "route")
        .expr_as(Expr::exists(client), "client")
        .expr_as(Source::Local.teaching_role(), "teacher")
        .expr_as(Expr::val(None::<i32>).cast_as("integer"), "rank")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        );
    for (permission, name) in [
        ("finance.manage", "finance"),
        ("users.manage", "users"),
        ("users.roles.manage", "roles"),
        ("contracts.manage", "contracts"),
        ("organisations.manage", "organisations"),
        ("qualifications.verify", "verify"),
        ("jobs.manage", "jobs"),
    ] {
        actor.expr_as(Source::Local.grant(permission), name);
    }
    let eligible = a("operational").or(a("participant"));
    let internal = a("internal").and(a("operational"));
    let licensed = a("internal").or(a("licensed"));
    let scope = internal
        .clone()
        .and(a("route").is_in([
            "/rpc/reserve_document",
            "/rpc/reserve_message_document",
            "/rpc/reserve_organisation_contract",
        ]))
        .or(internal
            .and(a("teacher"))
            .and(a("route").eq("/rpc/reserve_expense_receipt")))
        .or(a("internal")
            .and(eligible.clone())
            .and(a("route").eq("/rpc/reserve_course_chat_document")))
        .or(licensed
            .clone()
            .and(eligible.clone())
            .and(a("route").is_in([
                "/rpc/reserve_learning_portfolio_evidence",
                "/rpc/reserve_course_submission",
                "/rpc/reserve_course_assignment_submission",
                "/rpc/reserve_course_exam_submission",
            ])))
        .or(licensed.and(a("operational")).and(a("route").is_in([
            "/rpc/reserve_course_h5p_package",
            "/rpc/reserve_course_scorm_package",
        ])))
        .or(a("internal")
            .not()
            .and(a("licensed"))
            .and(eligible)
            .and(a("route").is_in([
                "/rpc/reserve_academy_course_material",
                "/rpc/reserve_academy_student_exam_pdf",
                "/rpc/reserve_academy_answer_key_pdf",
                "/rpc/reserve_academy_attendance_pdf",
                "/rpc/reserve_academy_course_chat_file",
            ])));
    // Both projections are already restricted to the active caller. Share
    // them within this statement only, including when a write rechecks access.
    let rights = |name: &'static str, field: &'static str| {
        CommonTableExpression::new()
            .table_name(name)
            .materialized(true)
            .query(Query::select().column(field).from(("private", name)).take())
            .to_owned()
    };
    Query::select()
        .column(("a", Asterisk))
        .from_as("actor", "a")
        .and_where(scope)
        .with_cte(
            WithClause::new()
                .cte(rights("reader_grants", "permission"))
                .cte(rights("reader_roles", "role"))
                .cte(
                    CommonTableExpression::new()
                        .table_name("actor")
                        .materialized(true)
                        .query(actor)
                        .to_owned(),
                )
                .to_owned(),
        )
        .take()
}

#[test]
fn caller_grants_are_loaded_once_without_cross_request_caching() {
    let sql = reservation_actor().to_string(sea_query::PostgresQueryBuilder);
    for relation in ["reader_grants", "reader_roles"] {
        let source = format!(r#""private"."{relation}""#);
        assert_eq!(sql.matches(&source).count(), 1);
    }
    assert_eq!(sql.matches("MATERIALIZED").count(), 3);
    assert_eq!(sql.matches(r#"FROM "reader_grants""#).count(), 7);
    assert_eq!(sql.matches(r#"FROM "reader_roles""#).count(), 2);
}

pub(super) fn reservation_request() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .expr_as(setting_uuid("luminovia.resv_owner"), "owner_id")
        .expr_as(setting("luminovia.resv_scope"), "scope")
        .expr_as(setting("luminovia.resv_kind"), "kind")
        .expr_as(setting_uuid("luminovia.resv_room"), "room_id")
        .expr_as(setting_uuid("luminovia.resv_job"), "job_id")
        .expr_as(setting_uuid("luminovia.resv_client"), "client_id")
        .expr_as(setting_uuid("luminovia.resv_replace"), "replace_id")
        .expr_as(setting_uuid("luminovia.resv_document"), "document_id")
        .expr_as(setting_uuid("luminovia.resv_version"), "new_version")
        .expr_as(
            Func::coalesce([
                setting("luminovia.resv_message_only").eq("true"),
                Expr::val(false),
            ]),
            "message_only",
        )
        .from_as(("private", "reservation_actor"), "a")
        .take()
}

pub(super) fn reservation_document_targets() -> SelectStatement {
    let replay = Query::select()
        .column(("v", "document_id"))
        .from_as(("private", "reservation_request"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "uploaded_by"))
                .equals(("a", "id"))
                .and(Expr::col(("v", "client_id")).equals(("a", "client_id"))),
        )
        .take();
    Query::select()
        .expr_as(a("replace_id"), "id")
        .from_as(("private", "reservation_request"), "a")
        .and_where(a("replace_id").is_not_null())
        .union(UnionType::Distinct, replay)
        .take()
}
