use crate::commands::{Commands, distinct, member, scalar_field, setting_uuid, uid};
use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
fn actor_rows() -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(("private", "plan_cat_actor"))
        .take()
}
fn courses() -> Expr {
    Expr::col("courses")
}
fn actor(field: &'static str, filter: Option<Expr>) -> Expr {
    let mut q = Query::select();
    q.column(field).from(("private", "plan_cat_actor"));
    if let Some(filter) = filter {
        q.and_where(filter);
    }
    Expr::from(q)
}
fn actor_expr(expr: Expr) -> Expr {
    Expr::from(
        Query::select()
            .expr(expr)
            .from(("private", "plan_cat_actor"))
            .take(),
    )
}
fn receipt_col(name: &'static str) -> Expr {
    Expr::col(("course_json_import_receipts", name))
}
fn owned_receipt_link(table: &'static str, key: &'static str, owner: &'static str) -> Expr {
    receipt_col(key).is_null().or(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", table), "x")
            .and_where(Expr::col(("x", "id")).eq(receipt_col(key)))
            .and_where(Expr::col(("x", owner)).eq(scalar_field("plan_cat_actor", "company")))
            .take(),
    ))
}
fn receipt() -> Expr {
    Expr::col("actor_id")
        .eq(uid())
        .and(
            Expr::col("request_id").eq(actor(
                "request_id",
                Some(
                    courses()
                        .and(Expr::col("jobs"))
                        .and(Expr::col("management")),
                ),
            )),
        )
        .and(member("job_id", "plan_cat_job", "id"))
        .and(owned_receipt_link(
            "course_templates",
            "template_id",
            "owner_organisation_id",
        ))
        .and(owned_receipt_link(
            "course_runs",
            "course_run_id",
            "organisation_id",
        ))
}
fn draft_receipt() -> Expr {
    let run = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_runs"), "r")
        .and_where(Expr::col(("r", "id")).eq(receipt_col("course_run_id")))
        .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
        .and_where(
            distinct(
                Expr::col(("r", "organisation_id")),
                Expr::col(("a", "company")),
            )
            .not(),
        )
        .and_where(Expr::col(("r", "published")).not())
        .take();
    let template = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "plan_cat_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).eq(receipt_col("template_id")).and(
                distinct(
                    Expr::col(("t", "owner_organisation_id")),
                    Expr::col(("a", "company")),
                )
                .not(),
            ),
        )
        .and_where(Expr::col(("a", "courses")))
        .and_where(Expr::col(("a", "management")))
        .and_where(Expr::col(("a", "request_id")).eq(receipt_col("request_id")))
        .and_where(receipt_col("course_run_id").is_null().or(Expr::exists(run)))
        .take();
    Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("job_id").is_null())
        .and(Expr::col("published").binary(BinOper::Is, Expr::val(false)))
        .and(Expr::exists(template))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "plan_cat_",
        Expr::exists(actor_rows()),
        &[
            (
                "account",
                "id",
                "public.profiles",
                Expr::col("active").and(Expr::col("id").eq(uid())),
                "select,update(id)",
            ),
            (
                "roles",
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "company",
                "id,name",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").eq(actor("company", Some(courses())))),
                "select,update(id)",
            ),
            (
                "templates",
                "id,title,description",
                "public.course_templates",
                Expr::col("archived_at")
                    .is_null()
                    .and(scalar_field("plan_cat_actor", "courses")),
                "select,update(id)",
            ),
            (
                "runs",
                "id,template_id,delivery_type,venue,time_zone,published",
                "public.course_runs",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::exists(
                        actor_rows()
                            .and_where(courses())
                            .and_where(Expr::col("jobs").or(Expr::col("management")))
                            .and_where(
                                distinct(
                                    Expr::col(("course_runs", "organisation_id")),
                                    Expr::col("company"),
                                )
                                .not(),
                            )
                            .take(),
                    ))
                    .and(Expr::col("id").eq(setting_uuid("luminovia.plan_run"))),
                "select,update(id,published)",
            ),
            (
                "sessions",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                member("course_run_id", "plan_cat_runs", "id"),
                "select",
            ),
            (
                "staffing",
                "transaction_id,course_run_id,lecturer_id",
                "private.course_json_staffing_context",
                Expr::col("transaction_id")
                    .eq(Func::cust("pg_current_xact_id_if_assigned"))
                    .and(member("course_run_id", "plan_cat_runs", "id"))
                    .and(member("lecturer_id", "plan_cat_quote", "id")),
                "select,insert,delete",
            ),
            (
                "topics",
                "id,kind,label_de,label_en",
                "public.topics",
                Expr::col("archived_at").is_null().and(actor_expr(
                    courses().and(Expr::col("jobs").or(Expr::col("management"))),
                )),
                "select,update(id)",
            ),
            (
                "lecturers",
                "id,display_name",
                "public.profiles",
                Expr::col("active")
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "user_roles"), "r")
                            .and_where(Expr::col(("r", "user_id")).equals(("profiles", "id")))
                            .and_where(
                                Expr::col(("r", "role")).is_in(["lecturer", "senior_lecturer"]),
                            )
                            .take(),
                    ))
                    .and(actor_expr(courses().and(Expr::col("jobs")))),
                "select,update(id)",
            ),
            (
                "receipts",
                "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
                "private.course_json_import_receipts",
                receipt(),
                "insert",
            ),
            (
                "draft_receipts",
                "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
                "private.course_json_import_receipts",
                draft_receipt(),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.json.imported"))
                    .and(
                        Expr::col("resource_id").in_subquery(
                            Query::select()
                                .expr(Func::coalesce([
                                    Expr::col("job_id"),
                                    Expr::col("course_run_id"),
                                    Expr::col("template_id"),
                                ]))
                                .from(("private", "plan_cat_previous"))
                                .and_where(Expr::col("available"))
                                .take(),
                        ),
                    ),
                "insert",
            ),
        ],
    )
}
