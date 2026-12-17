use super::col;
use crate::commands::{path, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn actor() -> SelectStatement {
    let has = |table: &'static str, condition: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(condition)
                .take(),
        )
    };
    let deletion = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "p",
            col("p", "role").equals(("u", "role")),
        )
        .and_where(col("u", "user_id").equals(("a", "id")))
        .and_where(col("u", "role").is_in(["owner", "admin"]))
        .and_where(col("p", "permission").eq("users.manage"))
        .take();
    Query::select()
        .columns([("a", "id"), ("i", "installation_id")])
        .expr_as(has("reader_roles", Expr::col("role").eq("admin")), "admin")
        .expr_as(
            has(
                "reader_grants",
                Expr::col("permission").eq("organisations.manage"),
            ),
            "companies",
        )
        .expr_as(
            has("reader_grants", Expr::col("permission").eq("jobs.manage")),
            "jobs",
        )
        .expr_as(
            has(
                "reader_roles",
                Expr::col("role").is_in(["lecturer", "senior_lecturer"]),
            ),
            "teacher",
        )
        .expr_as(Expr::exists(deletion), "deletion_admin")
        .expr_as(setting_uuid("luminovia.organisation_target"), "target")
        .from_as(("private", "reader_identity"), "a")
        .from_as(("private", "installation_identity"), "i")
        .and_where(col("a", "operational"))
        .and_where(col("i", "singleton"))
        .and_where(col("i", "edition").eq("internal"))
        .and_where(path().is_in([
            "/rpc/company_course_assignments",
            "/rpc/platform_lms_settings",
            "/rpc/set_platform_lms_enabled",
            "/rpc/retained_company_lms",
            "/rpc/create_account_organisation",
            "/rpc/deletion_contact_choices",
        ]))
        .take()
}
pub(super) fn platform() -> SelectStatement {
    Query::select()
        .columns([("s", "enabled"), ("s", "version")])
        .from_as(("private", "platform_lms_settings"), "s")
        .from_as(("private", "organisation_action_actor"), "a")
        .and_where(col("s", "singleton"))
        .and_where(col("a", "admin"))
        .and_where(path().eq("/rpc/platform_lms_settings"))
        .take()
}
pub(super) fn plan() -> SelectStatement {
    let confirmed = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(col("op", "plan_id").equals(("p", "id")))
        .take();
    Query::select()
        .columns([("p", "id"), ("p", "target_id")])
        .expr_as(col("c", "id"), "source_id")
        .column(("c", "organisation_id"))
        .expr_as(
            col("a", "companies").or(col("a", "deletion_admin")),
            "authorised",
        )
        .expr_as(
            col("p", "snapshot").binary(PgBinOper::GetJsonField, "contact_reassignment"),
            "reassignment",
        )
        .expr_as(Expr::exists(confirmed), "confirmed")
        .from_as(("private", "organisation_action_actor"), "a")
        .join_as(
            InnerJoin,
            ("private", "deletion_plans"),
            "p",
            col("p", "actor_id")
                .equals(("a", "id"))
                .and(col("p", "kind").eq("organisation_contact")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisation_contacts"),
            "c",
            col("c", "id").equals(("p", "target_id")),
        )
        .and_where(col("p", "id").eq(setting_uuid("luminovia.organisation_deletion_plan")))
        .and_where(col("p", "expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
        .and_where(path().eq("/rpc/deletion_contact_choices"))
        .take()
}
pub(super) fn options() -> SelectStatement {
    let field = |k: &'static str| col("p", "reassignment").binary(PgBinOper::CastJsonField, k);
    Query::select()
        .columns([("c", "id"), ("c", "name")])
        .expr_as(Func::lower(col("c", "name")), "sort_name")
        .from_as(("private", "organisation_contact_plan"), "p")
        .join_as(
            InnerJoin,
            ("public", "organisation_contacts"),
            "c",
            col("c", "organisation_id")
                .equals(("p", "organisation_id"))
                .and(col("c", "archived_at").is_null())
                .and(col("c", "id").ne(col("p", "target_id"))),
        )
        .and_where(col("p", "authorised"))
        .and_where(col("p", "confirmed").not())
        .and_where(field("compatible").cast_as("boolean"))
        .and_where(
            field("course_count")
                .cast_as("bigint")
                .gt(0)
                .or(field("company_default_count").cast_as("bigint").gt(0)),
        )
        .take()
}
