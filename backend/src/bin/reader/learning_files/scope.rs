use crate::{
    commands::{scalar_field, uid},
    reader_scope::{grant, material_learner, material_teacher, operational},
};
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

pub(super) fn learning_file_personal() -> SelectStatement {
    Query::select()
        .columns(["id", "original_name", "deleted_at", "restorable"].map(|f| ("d", f)))
        .from_as(("private", "learning_file_documents"), "d")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("d", "current_version_id"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "unfenced")))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(operational())
        .and_where(scalar_field("reader_installation", "edition").eq("internal"))
        .take()
}

fn run_in(relation: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", relation), "visible")
            .and_where(Expr::col(("visible", "id")).equals(("r", "id")))
            .take(),
    )
}
pub(super) fn learning_file_context() -> SelectStatement {
    let internal = Expr::col(("i", "edition")).eq("internal");
    let now = Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let writable = internal
        .clone()
        .or(now.clone().lt(Expr::col(("i", "expires_at"))));
    let premium = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("p", "enabled")))
            .and_where(Expr::col(("p", "activation")))
            .take(),
    );
    let modules = Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
    let client = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).equals(("o", "id")))
            .take(),
    );
    let licence = internal
        .clone()
        .not()
        .and(Expr::col(("i", "installed_release")).equals(("i", "licensed_release")))
        .and(Expr::col(("i", "starts_at")).lte(now.clone()))
        .and(now.lt(Expr::col(("i", "grace_until"))));
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("t", "title"),
            ("i", "edition"),
            ("i", "installed_release"),
        ])
        .expr_as(
            Expr::case(run_in("reader_customer_runs"), Expr::col(("o", "name"))),
            "organisation_name",
        )
        .expr_as(writable, "writable")
        .expr_as(
            Expr::case(internal.clone(), premium)
                .finally(Func::coalesce([modules, Expr::val(false)])),
            "premium",
        )
        .expr_as(grant("courses.manage"), "manager")
        .expr_as(client, "client")
        .expr_as(material_learner(), "learner")
        .expr_as(material_teacher(), "teacher")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(run_in("reader_fenced_runs").not())
        .and_where(internal.and(Expr::col(("i", "enabled"))).or(licence))
        .take()
}
