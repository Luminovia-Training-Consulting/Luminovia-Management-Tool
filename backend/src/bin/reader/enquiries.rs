use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
mod views {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn intake_staff() -> SelectStatement {
        let manage = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "permission")).eq("organisations.manage"))
            .take();
        Query::select()
            .expr_as(Expr::col(("p", "id")), "id")
            .expr_as(Expr::col(("p", "display_name")), "label")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(crate::commands::scalar_field(
                "catalogue_actor",
                "companies",
            ))
            .and_where(Expr::exists(manage))
            .take()
    }

    pub(super) fn intake_clients() -> SelectStatement {
        Query::select()
            .column("id")
            .expr_as(Expr::col("name"), "label")
            .from(("public", "organisations"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(crate::commands::scalar_field(
                "catalogue_actor",
                "companies",
            ))
            .take()
    }

    pub(super) fn intake_templates() -> SelectStatement {
        let catalogue_access = Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .expr(Expr::col("companies").and(Expr::col("courses")))
                    .from(("private", "catalogue_actor"))
                    .take()
                    .into(),
            ),
        );
        Query::select()
            .column("id")
            .expr_as(Expr::col("title"), "label")
            .from(("public", "course_templates"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(catalogue_access)
            .take()
    }

    pub(super) fn intake_records() -> SelectStatement {
        let course_run: Expr = Expr::case(
            Expr::col(("a", "courses")),
            Expr::col(("e", "course_run_id")),
        )
        .finally(Expr::val(None::<String>).cast_as("uuid"))
        .into();
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "payload"),
                ("e", "status"),
                ("e", "version"),
                ("e", "updated_at"),
                ("e", "received_at"),
                ("e", "responsible_id"),
            ])
            .expr_as(Expr::col(("p", "display_name")), "responsible_name")
            .column(("e", "organisation_id"))
            .expr_as(course_run, "course_run_id")
            .from_as(("private", "website_enquiries"), "e")
            .join_as(
                JoinType::CrossJoin,
                ("private", "catalogue_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "responsible_id")),
            )
            .and_where(Expr::col(("a", "companies")))
            .take()
    }

    pub(super) fn intake_history() -> SelectStatement {
        Query::select()
            .columns([
                ("h", "id"),
                ("h", "enquiry_id"),
                ("h", "action"),
                ("h", "reason"),
            ])
            .expr_as(Expr::col(("p", "display_name")), "actor_name")
            .column(("h", "created_at"))
            .from_as(("private", "website_enquiry_events"), "h")
            .join_as(
                JoinType::LeftJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("h", "actor_id")),
            )
            .and_where(crate::commands::scalar_field(
                "catalogue_actor",
                "companies",
            ))
            .take()
    }

    fn simple_fact(kind: &'static str, start: Expr, status: Expr) -> SelectStatement {
        Query::select()
            .expr_as(Expr::val(kind), "kind")
            .expr_as(start, "starts_at")
            .expr_as(status, "status")
            .take()
    }

    pub(super) fn intake_detachment() -> SelectStatement {
        let mut course = simple_fact(
            "course",
            Expr::val(None::<String>).cast_as("timestamptz"),
            Expr::val(None::<String>),
        );
        let sessions = Query::select()
            .expr_as(Expr::val("session"), "kind")
            .expr_as(Expr::col(("s", "starts_at")), "starts_at")
            .expr_as(Expr::val(None::<String>), "status")
            .from_as(("public", "course_sessions"), "s")
            .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
            .take();
        let enrolment_inner = Query::select()
            .expr_as(Expr::val("enrolment"), "kind")
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "starts_at",
            )
            .expr_as(Expr::val(None::<String>), "status")
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .limit(1)
            .take();
        let enrolments = Query::select()
            .columns(["kind", "starts_at", "status"])
            .from_subquery(enrolment_inner, "enrolment")
            .take();
        let jobs = Query::select()
            .expr_as(Expr::val("job"), "kind")
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "starts_at",
            )
            .expr_as(Expr::col(("j", "status")).cast_as("text"), "status")
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .take();
        let claim_inner = Query::select()
            .expr_as(Expr::val("claim"), "kind")
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "starts_at",
            )
            .expr_as(Expr::val(None::<String>), "status")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .limit(1)
            .take();
        let claims = Query::select()
            .columns(["kind", "starts_at", "status"])
            .from_subquery(claim_inner, "claim")
            .take();
        let lateral = course
            .union(sea_query::UnionType::All, sessions)
            .union(sea_query::UnionType::All, enrolments)
            .union(sea_query::UnionType::All, jobs)
            .union(sea_query::UnionType::All, claims)
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id"), ("r", "published")])
            .columns([("f", "kind"), ("f", "starts_at"), ("f", "status")])
            .from_as(("public", "course_runs"), "r")
            .join_lateral(JoinType::InnerJoin, lateral, "f", Expr::val(true))
            .and_where(
                Expr::col(("r", "id")).in_subquery(
                    Query::select()
                        .column("course_run_id")
                        .from(("private", "intake_records"))
                        .take(),
                ),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let permission = path()
            .is_in(["/rpc/manage_enquiry", "/rpc/course_creator_draft_action"])
            .and(scalar_field("catalogue_actor", "companies"));
        let enquiry_id = setting("luminovia.enquiry_id");
        c.install_built(
        "intake_write_",
        permission,
        &[
            (
                "rows",
                "id,payload,status,version,responsible_id,organisation_id,course_run_id,updated_at",
                "private.website_enquiries",
                Expr::col("id").cast_as("text").eq(enquiry_id.clone()),
                "select,update(status,version,responsible_id,organisation_id,course_run_id,updated_at)",
            ),
            (
                "receipts",
                "actor_id,request_id,signature,enquiry_id",
                "private.website_enquiry_requests",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
            (
                "events",
                "actor_id,enquiry_id,action,reason",
                "private.website_enquiry_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("enquiry_id").cast_as("text").eq(enquiry_id)),
                "insert",
            ),
            (
                "audit",
                "actor_id,resource_id,action",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").like("enquiry.%")),
                "insert",
            ),
            (
                "jobs",
                "id,course_run_id",
                "public.jobs",
                member("course_run_id", "intake_write_rows", "course_run_id")
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
            (
                "courses",
                "id",
                "public.course_runs",
                member("id", "intake_write_rows", "course_run_id")
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
            (
                "clients",
                "id",
                "public.organisations",
                Expr::col("archived_at").is_null(),
                "select,update(id)",
            ),
            (
                "templates",
                "id",
                "public.course_templates",
                Expr::col("archived_at").is_null()
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn intake_write_preserves_enquiry_pin_and_course_scope() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("intake_writer"));
            commands(&mut c).unwrap();
            drop(c);
            let sql = String::from_utf8(output).unwrap();
            assert!(sql.contains("/rpc/manage_enquiry"));
            assert!(sql.contains("/rpc/course_creator_draft_action"));
            assert!(sql.contains("luminovia.enquiry_id"));
            assert!(sql.contains("intake_write_rows"));
            assert!(sql.contains("intake_write_templates"));
            assert!(sql.contains("enquiry.%"));
            assert!(sql.contains("select,insert"));
            assert!(sql.contains(
                "update(status,version,responsible_id,organisation_id,course_run_id,updated_at)"
            ));
            assert!(sql.contains("grant select,update(status,version,responsible_id,organisation_id,course_run_id,updated_at)"));
        }
    }
}
use std::io::{self, Write};
// Website intake is optional on installations that only host the Academy.
pub(super) fn install(out: &mut impl Write, writer: Option<&str>) -> io::Result<()> {
    let website_relation = Query::select()
        .expr_as(
            Expr::from(Func::cust("pg_catalog.to_regclass").arg("private.website_enquiries"))
                .is_not_null(),
            "website_relation",
        )
        .to_string(PostgresQueryBuilder);
    writeln!(out, "{website_relation} \\gset\n\\if :website_relation")?;
    for view in PROJECTIONS {
        view.emit(out)?;
    }
    let mut access = Commands::new(out, writer);
    write::commands(&mut access)?;
    writeln!(out, r"\endif")
}
const PROJECTIONS: &[Projection] = &[
    built_view!("intake_staff", views::intake_staff()),
    built_view!("intake_clients", views::intake_clients()),
    built_view!("intake_templates", views::intake_templates()),
    built_view!("intake_records", views::intake_records()),
    built_view!("intake_history", views::intake_history()),
    built_view!("intake_detachment", views::intake_detachment()),
];
