//! Receipt recipient selection is private to the transaction that creates
//! the request or confirms the assignment. Never deliver addresses to the UI.
use super::commands::{Commands, filtered_member, member, setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, extension::postgres::PgFunc};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let event = || setting_uuid("luminovia.order_event");
    let customer = || member("organisation_id", "order_customer", "id");
    let writer_xid =
        Expr::from(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")).cast_as("xid");
    let pending = Expr::from(
        Func::cust("pg_catalog.string_to_array")
            .arg(setting("luminovia.order_pending"))
            .arg(","),
    )
    .cast_as("uuid[]");
    let management = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "plan_cat_actor"))
            .and_where(Expr::col("management"))
            .and_where(Expr::col("jobs"))
            .and_where(Expr::col("courses"))
            .take(),
    );
    let job = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("job_claims", "job_id")))
            .and_where(Expr::col(("j", "xmin")).eq(writer_xid.clone()))
            .and_where(Expr::col(("j", "company_internal")))
            .and_where(Expr::col(("j", "created_by")).eq(uid()))
            .and_where(Expr::col(("j", "course_run_id")).is_not_null())
            .take(),
    );
    let recorded = Expr::col("xmin")
        .eq(writer_xid)
        .and(Expr::col("id").eq(event()))
        .and(Expr::col("id").eq(PgFunc::any(pending)))
        .and(management)
        .and(job);
    let claims = Expr::col("status")
        .eq("confirmed")
        .and(Expr::col("id").eq(event()))
        .and(
            member("id", "allocate_claims", "id")
                .or(member("id", "import_claims", "id"))
                .or(member("id", "order_recorded", "id")),
        );
    let request = filtered_member(
        "id",
        "request_write_submissions",
        "id",
        Expr::col("id").eq(event()),
    )
    .or(filtered_member(
        "id",
        "create_job_requests",
        "id",
        Expr::col("id").eq(event()),
    ))
    .or(member("job_id", "order_claims", "job_id"));
    let course = Expr::col("id").in_subquery(
        Query::select()
            .column(("j", "course_run_id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("private", "order_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .take(),
    );
    let membership = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("client")),
            )
            .and_where(
                Expr::col(("p", "id")).equals(("client_organisation_memberships", "user_id")),
            )
            .and_where(Expr::col(("p", "active")))
            .take(),
    );
    let notices = Expr::col("resource_id")
        .eq(event())
        .and(member("user_id", "order_addresses", "id"))
        .and(
            Expr::col("kind")
                .eq("customer_order_submitted")
                .and(member("resource_id", "order_request", "id"))
                .or(Expr::col("kind")
                    .eq("customer_order_lecturer_confirmed")
                    .and(member("resource_id", "order_claims", "id"))),
        );
    let internal = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .take(),
    );
    c.install_built(
        "order_",
        internal,
        &[
            ("recorded", "id", "public.job_claims", recorded, "select"),
            ("claims", "id,job_id", "public.job_claims", claims, "select"),
            (
                "request",
                "id,requested_by,organisation_id,job_id",
                "private.client_course_requests",
                request,
                "select",
            ),
            (
                "commission",
                "job_id,organisation_id",
                "private.job_commission_offers",
                member("job_id", "order_claims", "job_id"),
                "select",
            ),
            (
                "course",
                "id,organisation_id",
                "public.course_runs",
                course,
                "select",
            ),
            (
                "revisions",
                "request_id,actor_id,event,snapshot",
                "private.client_request_revisions",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("event").is_in(["submitted", "published"]))
                    .and(filtered_member(
                        "request_id",
                        "order_request",
                        "id",
                        Expr::col("requested_by").eq(uid()),
                    )),
                "insert",
            ),
            (
                "customer",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").eq(setting_uuid("luminovia.order_company")))
                    .and(
                        member("id", "order_request", "organisation_id")
                            .or(member("id", "order_commission", "organisation_id"))
                            .or(member("id", "order_course", "organisation_id")),
                    ),
                "select",
            ),
            (
                "accounts",
                "user_id,created_at",
                "public.client_organisation_memberships",
                customer()
                    .and(Expr::col("removed_at").is_null())
                    .and(membership),
                "select",
            ),
            (
                "addresses",
                "id,email",
                "auth.users",
                Expr::col("email_confirmed_at").is_not_null().and(member(
                    "id",
                    "order_accounts",
                    "user_id",
                )),
                "select",
            ),
            (
                "settings",
                "contact_id",
                "private.company_dispatch_settings",
                customer(),
                "select",
            ),
            (
                "contacts",
                "id,email,created_at",
                "public.organisation_contacts",
                Expr::col("archived_at").is_null().and(customer()),
                "select",
            ),
            (
                "notices",
                "id,user_id,kind,resource_id,created_at",
                "public.notifications",
                notices,
                "select,insert(user_id,kind,resource_id)",
            ),
            (
                "records",
                "notification_id,organisation_id,request_id,claim_id",
                "private.customer_order_receipts",
                customer().and(member("notification_id", "order_notices", "id")),
                "select,insert",
            ),
            (
                "mail",
                "notification_id,occurrence_at",
                "private.notification_email_outbox",
                member("notification_id", "order_records", "notification_id"),
                "insert",
            ),
        ],
    )
}

#[test]
fn order_writer_retains_current_xid_and_recipient_scope() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("order_test"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert_eq!(sql.matches("pg_current_xact_id_if_assigned()").count(), 2);
    assert!(sql.contains("email_confirmed_at"));
    assert!(sql.contains("insert(user_id,kind,resource_id) on private.order_notices"));
}

#[path = "order_hooks.rs"]
mod hooks;

pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    hooks::install(out, login)
}
