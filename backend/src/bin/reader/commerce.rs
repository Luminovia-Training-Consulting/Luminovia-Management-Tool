//! Offline writer setup. Install after the claims and integration projections.
//! Never grant a receivables writer access to key material or destinations.
use std::io::{self, Write};
#[path = "commerce_hooks.rs"]
mod hooks;
#[path = "../../commerce_source.rs"]
mod source;

const SOURCES: &[source::Source] = &[
    source::INVOICE,
    source::PAYMENT,
    source::CREDIT,
    source::REFUND,
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    hooks::install(out, login)?;
    // The actor projection includes the internal installation and role checks.
    // Bind the delivery to exactly the actor's fresh ledger row.
    writeln!(
        out,
        r#"create or replace view private.commerce_entry with (security_barrier=true) as
 with a as (select r.*,current_setting('luminovia.commerce_event',true) kind,
 nullif(current_setting('luminovia.commerce_entry',true),'')::uuid entry
 from private.receivable_actor r where session_user='{login}'::name)
 "#
    )?;
    for (i, s) in SOURCES.iter().enumerate() {
        if i > 0 {
            writeln!(out, "union all")?;
        }
        let source = if let Some(reverse) = s.reverse {
            format!("{} x join a on a.entry=x.id join private.accounting_customer_invoices i on i.id=x.invoice_id
 where x.recorded_by=a.id and x.invoice_id=a.key and a.gross and
 ((a.route='{}' and a.kind='{}' and x.reverses_id is null)
 or (a.route='{}' and a.kind='{reverse}' and x.reverses_id is not null))",s.table,s.route,s.record,s.alternate)
        } else {
            format!("{} x join a on a.entry=x.id join private.accounting_customer_invoices i on i.id=x.id
 where x.registered_by=a.id and x.document_version_id=a.version_key
 and a.route in ('{}','{}') and a.kind='{}'",s.table,s.route,s.alternate,s.record)
        };
        writeln!(
            out,
            "select i.id invoice_id,i.organisation_id,a.kind event_type from {source}
 and x.xmin=pg_current_xact_id_if_assigned()::xid
 and current_setting('luminovia.commerce_query',true)=$statement${}$statement$",
            s.query
        )?;
    }
    writeln!(
        out,
        r#";
create or replace view private.commerce_eligible with (security_barrier=true) as
 select s.id subscription_id,e.invoice_id,e.event_type
 from private.commerce_entry e
 join public.organisations o on o.id=e.organisation_id and o.archived_at is null
 join private.company_integration_keys k on k.organisation_id=o.id
 join private.company_course_webhooks s on s.integration_id=k.id and s.integration_version=k.version
 join private.integration_authorities issuer on issuer.id=k.issued_by and issuer.internal_admin
 join private.integration_authorities accountant on accountant.id=s.accounting_issuer and accountant.internal_admin and accountant.gross
 where k.revoked_at is null and k.expires_at>statement_timestamp() and k.purpose='course-index'
 and s.revoked_at is null;
create or replace view private.commerce_deliveries with (security_barrier=true) as
 select event_id,subscription_id,invoice_id,event_type from private.company_course_webhook_deliveries
 where session_user='{login}'::name
 and event_id=nullif(current_setting('luminovia.commerce_batch',true),'')::uuid
 and (subscription_id,invoice_id,event_type) in(select subscription_id,invoice_id,event_type from private.commerce_eligible)
 with local check option;
revoke all on private.commerce_entry,private.commerce_eligible,private.commerce_deliveries from public,anon,service_role,authenticated;
grant select(invoice_id,event_type) on private.commerce_entry to authenticated;
grant select(subscription_id) on private.commerce_eligible to authenticated;
grant insert(event_id,subscription_id,invoice_id,event_type) on private.commerce_deliveries to authenticated;"#
    )
}
