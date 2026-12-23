//! Receipt recipient selection is private to the transaction that creates
//! the request or confirms the assignment. Never deliver addresses to the UI.
use super::commands::{Commands, filtered_member, member, setting, setting_uuid, uid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType::InnerJoin, Query, UnionType,
    WithClause, extension::postgres::PgFunc,
};
use std::io::{self, Write};

// The three paths are alternatives. Expanding the entire claim eligibility
// graph for each path multiplies planning work for every receipt recipient.
// Only reuse the result inside the same statement and transaction context.
fn eligible_company(submitted: Expr) -> Expr {
    let confirmed = CommonTableExpression::new()
        .table_name("confirmed")
        .materialized(true)
        .query(
            Query::select()
                .column("job_id")
                .from(("private", "order_claims"))
                .take(),
        )
        .to_owned();
    let has_claim = |field| {
        Expr::col(field).in_subquery(Query::select().column("job_id").from("confirmed").take())
    };
    let jobs = Query::select()
        .column("course_run_id")
        .from(("public", "jobs"))
        .and_where(has_claim("id"))
        .take();
    let commission = Query::select()
        .column("organisation_id")
        .from(("private", "job_commission_offers"))
        .and_where(has_claim("job_id"))
        .take();
    let course = Query::select()
        .column("organisation_id")
        .from(("public", "course_runs"))
        .and_where(Expr::col("id").in_subquery(jobs))
        .take();
    Expr::col("id").in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "client_course_requests"))
            .and_where(submitted.or(has_claim("job_id")))
            .union(UnionType::All, commission)
            .union(UnionType::All, course)
            .with_cte(WithClause::new().cte(confirmed).to_owned())
            .take(),
    )
}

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
    let submitted = filtered_member(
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
    ));
    let request = submitted
        .clone()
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
                    .and(eligible_company(submitted)),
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
                // Every notice requires an address from order_accounts. That
                // view already proves eligibility for the one order_company.
                // Pin the receipt to that same company without planning the
                // entire claims graph a second time for each outbox write.
                Expr::col("organisation_id")
                    .eq(setting_uuid("luminovia.order_company"))
                    .and(member("notification_id", "order_notices", "id")),
                "select,insert",
            ),
            (
                "mail",
                "notification_id,occurrence_at",
                "private.notification_email_outbox",
                member("notification_id", "order_records", "notification_id").or(filtered_member(
                    "notification_id",
                    "order_notices",
                    "id",
                    Expr::col("kind").eq("customer_order_lecturer_confirmed"),
                )),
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
    for (view, gate) in [
        ("order_mail", "order_records"),
        ("order_mail", "order_notices"),
        ("order_mail", "customer_order_lecturer_confirmed"),
        ("order_records", "luminovia.order_company"),
        ("order_records", "order_notices"),
        ("order_notices", "order_addresses"),
        ("order_addresses", "order_accounts"),
        ("order_accounts", "order_customer"),
    ] {
        let body = sql
            .split_once(&format!("create or replace view private.{view} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        assert!(body.contains(gate), "{view} must enforce {gate}");
    }
    let customer = sql
        .split_once("create or replace view private.order_customer ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert_eq!(customer.matches(r#""private"."order_claims""#).count(), 1);
    for boundary in [
        "luminovia.order_company",
        "archived_at",
        "luminovia.order_event",
        "request_write_submissions",
        "create_job_requests",
        "job_commission_offers",
        "course_runs",
        "MATERIALIZED",
    ] {
        assert!(customer.contains(boundary), "missing {boundary}");
    }
}

mod hooks {
    //! Offline installer. Preserve timing, legacy WHEN clauses and every
    //! unrelated writer. Only the exact native command family handles its event.
    use std::io::{self, Write};

    const FUNCTIONS: &[(&str, &str)] = &[
        (
            "customer_request_submitted_receipt()",
            "f8468b6c049853f7b25f13e7461557f724da63c6ff79842e080d1100fd3aa0b4",
        ),
        (
            "customer_lecturer_confirmed_receipt()",
            "9725fb9bd712c196ba1f2552bc2c2fee8bbbf5e6440f2549e42ac83b3925f36a",
        ),
        (
            "dispatch_contact(uuid)",
            "6fd1340e1b0ccd24268ff93b67bdce22919e46cf075fe85fa021194563fefe16",
        ),
        (
            "record_client_request_revision()",
            "0b6ecaac65bf6b74178a72b03a366c553c38aff8536fe3fc52839074ed2452e3",
        ),
        (
            "company_default_job_contact(uuid)",
            "6d26f2bd6510c420d5523a96430854b963d31bc35dfc278b21f6439a697fb2fa",
        ),
        (
            "customer_order_job_organisation(uuid)",
            "b67a3fd81cddd94f4eac4cf5923f30b1ad88b67e8af796cc6114bf3fc805ab9a",
        ),
        (
            "customer_order_contact_accounts(uuid)",
            "c0c90076a0af7b9d35ec2749beb3ec6dd07aab3c081a73e11400bdfa815d38f8",
        ),
        (
            "queue_customer_order_receipt(uuid,uuid,uuid,uuid)",
            "e19e3b853fa2fa6e793f3858820490d11b08e3849b87e08dd3ce18d04a6c7697",
        ),
    ];

    const JOB_PATHS: &str = "current_setting('request.path',true) in ('/rpc/training_offer_creator_draft_action','/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job','/rpc/publish_client_request','/rpc/create_course_run_job','/rpc/create_training_offer_from_preset')";
    const REQUEST_PATHS: &str = "current_setting('request.path',true) in ('/rpc/company_import_course_json','/rpc/company_import_course_json_batch_item','/rpc/create_client_request','/rpc/create_client_request_with_brief','/rpc/repeat_client_request')";
    const CLAIM: &str = r#"((starts_with(current_query(),'insert into private.allocate_claims(') or starts_with(current_query(),'with changed as (insert into private.allocate_claims('))
 and current_setting('request.path',true) in ('/rpc/claim_job','/rpc/claim_replacement','/rpc/respond_job_substitution',
 '/rpc/confirm_training_block_assignment','/rpc/manual_assign_job','/rpc/manual_assign_job_with_exception','/rpc/replace_job_lecturer')
 and new.job_id::text=lower(current_setting('luminovia.offer_id',true))
 and new.lecturer_id::text=lower(current_setting('luminovia.teacher_id',true)))
 or ((starts_with(current_query(),'insert into private.import_claims(') or starts_with(current_query(),'with changed as (insert into private.import_claims('))
 and current_setting('request.path',true) in ('/rpc/import_course_json','/rpc/import_course_json_batch_item'))
 or ((starts_with(current_query(),'insert into private.plan_cat_claims(') or starts_with(current_query(),'with changed as (insert into private.plan_cat_claims('))
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and new.job_id::text=lower(current_setting('luminovia.plan_job',true))
 and new.lecturer_id::text=lower(current_setting('luminovia.plan_lecturer',true)))"#;

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        for (signature, digest) in FUNCTIONS {
            writeln!(
                out,
                "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{signature}'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
            )?;
        }
        let submitted=format!("({JOB_PATHS} and (starts_with(current_query(),'insert into private.create_job_requests(') or starts_with(current_query(),'with changed as (insert into private.create_job_requests(')))
 or ({REQUEST_PATHS} and (starts_with(current_query(),'insert into private.request_write_submissions(') or starts_with(current_query(),'with changed as (insert into private.request_write_submissions(')))");
        let revision=format!("{submitted}
 or ({JOB_PATHS} and starts_with(current_query(),'update private.create_job_requests set job_id=') and new.status='published')
 or (current_setting('request.path',true)='/rpc/publish_client_request' and starts_with(current_query(),'update private.request_write_publication set ') and new.status='published')
 or (current_setting('request.path',true)='/rpc/cancel_client_request' and starts_with(current_query(),'update private.request_write_requests set ') and new.status='cancelled')");
        let brief=format!("({REQUEST_PATHS} or current_setting('request.path',true)='/rpc/save_client_request_brief')
 and (starts_with(current_query(),'insert into private.request_write_briefs(') or starts_with(current_query(),'update private.request_write_briefs set '))");

        for (name, table, event, function, condition, deferred, scope) in [
            (
                "client_brief_revision",
                "private.client_request_briefs",
                "AFTER INSERT OR UPDATE",
                "record_client_request_revision",
                "",
                false,
                brief.as_str(),
            ),
            (
                "client_request_revision",
                "private.client_course_requests",
                "AFTER INSERT OR UPDATE OF payload, status, job_id",
                "record_client_request_revision",
                "",
                false,
                revision.as_str(),
            ),
            (
                "customer_request_submitted_receipt",
                "private.client_course_requests",
                "AFTER INSERT",
                "customer_request_submitted_receipt",
                "(new.status = 'submitted'::text)",
                false,
                submitted.as_str(),
            ),
            (
                "customer_lecturer_confirmed_receipt",
                "public.job_claims",
                "AFTER INSERT OR UPDATE OF status",
                "customer_lecturer_confirmed_receipt",
                "(new.status = 'confirmed'::text)",
                true,
                CLAIM,
            ),
        ] {
            let scope = super::super::writers::activity_guard(scope);
            let trigger = if deferred {
                "CONSTRAINT TRIGGER"
            } else {
                "TRIGGER"
            };
            let timing = if deferred {
                " DEFERRABLE INITIALLY DEFERRED"
            } else {
                ""
            };
            let shape = format!("CREATE {trigger} {name} {event} ON {table}{timing} FOR EACH ROW");
            let call = format!("EXECUTE FUNCTION private.{function}()");
            let original = if condition.is_empty() {
                String::new()
            } else {
                format!(" WHEN ({condition})")
            };
            let v1 = format!(
                "((SESSION_USER <> '{login}'::name) OR (current_setting('luminovia.order_receipts'::text, true) IS DISTINCT FROM 'rust-v1'::text))"
            );
            let old = if condition.is_empty() {
                v1
            } else {
                format!("({condition} AND {v1})")
            };
            let extra = if condition.is_empty() {
                String::new()
            } else {
                format!("{condition} and ")
            };
            let seal = format!(
                "'Luminovia Rust {name} {login} v2 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
            );
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and (pg_get_triggerdef(t.oid)=$expected${shape}{original} {call}$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust order receipts v1'
 and pg_get_triggerdef(t.oid)=$legacy${shape} WHEN ({old}) {call}$legacy$)
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
drop trigger {name} on {table};
{shape} when ({extra}((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('luminovia.order_receipts',true)='rust-v1'
 and ({scope})) is not true))
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
            )?;
        }
        Ok(())
    }
}
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    hooks::install(out, login)
}
