//! Receipt recipient selection is private to the transaction that creates
//! the request or confirms the assignment. Never deliver addresses to the UI.
use super::commands::Commands;
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("order_","exists(select from private.reader_installation where edition='internal')",&[
 ("claims","id,job_id","public.job_claims","status='confirmed' and id=nullif(current_setting('luminovia.order_event',true),'')::uuid and (id in(select id from private.allocate_claims) or id in(select id from private.import_claims))","select"),
 ("request","id,requested_by,organisation_id,job_id","private.client_course_requests","id in(select id from private.request_write_submissions where id=nullif(current_setting('luminovia.order_event',true),'')::uuid) or id in(select id from private.create_job_requests where id=nullif(current_setting('luminovia.order_event',true),'')::uuid) or job_id in(select job_id from private.order_claims)","select"),
 ("commission","job_id,organisation_id","private.job_commission_offers","job_id in(select job_id from private.order_claims)","select"),
 ("course","id,organisation_id","public.course_runs","id in(select j.course_run_id from public.jobs j join private.order_claims c on c.job_id=j.id)","select"),
 ("revisions","request_id,actor_id,event,snapshot","private.client_request_revisions","actor_id=auth.uid() and event in ('submitted','published') and request_id in(select id from private.order_request where requested_by=auth.uid())","insert"),
 ("customer","id","public.organisations","archived_at is null and id=nullif(current_setting('luminovia.order_company',true),'')::uuid and (id in(select organisation_id from private.order_request) or id in(select organisation_id from private.order_commission) or id in(select organisation_id from private.order_course))","select"),
 ("accounts","user_id,created_at","public.client_organisation_memberships","organisation_id in(select id from private.order_customer) and removed_at is null and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role='client' where p.id=client_organisation_memberships.user_id and p.active)","select"),
 ("addresses","id,email","auth.users","email_confirmed_at is not null and id in(select user_id from private.order_accounts)","select"),
 ("settings","contact_id","private.company_dispatch_settings","organisation_id in(select id from private.order_customer)","select"),
 ("contacts","id,email,created_at","public.organisation_contacts","archived_at is null and organisation_id in(select id from private.order_customer)","select"),
 ("notices","id,user_id,kind,resource_id,created_at","public.notifications","resource_id=nullif(current_setting('luminovia.order_event',true),'')::uuid and user_id in(select id from private.order_addresses) and ((kind='customer_order_submitted' and resource_id in(select id from private.order_request)) or (kind='customer_order_lecturer_confirmed' and resource_id in(select id from private.order_claims)))","select,insert(user_id,kind,resource_id)"),
 ("records","notification_id,organisation_id,request_id,claim_id","private.customer_order_receipts","organisation_id in(select id from private.order_customer) and notification_id in(select id from private.order_notices)","select,insert"),
 ("mail","notification_id,occurrence_at","private.notification_email_outbox","notification_id in(select notification_id from private.order_records)","insert")
 ])
}

/// Restrict the original triggers to callers that have not produced their
/// own receipt. Keep the existing deferred timing for all other claim writers.
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, table, event, function, condition, deferred) in [
        (
            "client_brief_revision",
            "private.client_request_briefs",
            "AFTER INSERT OR UPDATE",
            "record_client_request_revision",
            "",
            false,
        ),
        (
            "client_request_revision",
            "private.client_course_requests",
            "AFTER INSERT OR UPDATE OF payload, status, job_id",
            "record_client_request_revision",
            "",
            false,
        ),
        (
            "customer_request_submitted_receipt",
            "private.client_course_requests",
            "AFTER INSERT",
            "customer_request_submitted_receipt",
            "(new.status = 'submitted'::text)",
            false,
        ),
        (
            "customer_lecturer_confirmed_receipt",
            "public.job_claims",
            "AFTER INSERT OR UPDATE OF status",
            "customer_lecturer_confirmed_receipt",
            "(new.status = 'confirmed'::text)",
            true,
        ),
    ] {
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
        let old = if condition.is_empty() {
            String::new()
        } else {
            format!(" WHEN ({condition})")
        };
        let extra = if condition.is_empty() {
            String::new()
        } else {
            format!("{condition} and ")
        };
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{function}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape}{old} EXECUTE FUNCTION private.{function}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust order receipts v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
drop trigger {name} on {table};
{shape} when ({extra}(session_user<>'{login}'::name or current_setting('luminovia.order_receipts',true) is distinct from 'rust-v1'))
 execute function private.{function}();
comment on trigger {name} on {table} is 'Luminovia Rust order receipts v1';"#
        )?;
    }
    Ok(())
}
