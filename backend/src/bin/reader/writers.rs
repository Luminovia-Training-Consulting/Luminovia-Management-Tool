//! One installer for plain row hooks migrated to Rust. Never disable a hook
//! globally. A regular PostgREST writer still runs the original function, as
//! does the command login outside the corresponding scoped operation.
use std::io::{self, Write};

#[path = "authoring.rs"]
mod authoring;
#[path = "business_activity.rs"]
mod business_activity;
pub(super) use business_activity::{activity_guard, activity_view};
#[path = "claim_rules.rs"]
mod claim_rules;
#[path = "commission_hooks.rs"]
mod commission_hooks;
#[path = "course_hooks.rs"]
mod course_hooks;
#[path = "job_effects.rs"]
mod job_effects;
#[path = "schedule_webhooks.rs"]
mod schedule_webhooks;

struct Hook(&'static str, &'static str, &'static str, &'static str);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    authoring::install(out, login)?;
    commission_hooks::install(out, login)?;
    job_effects::install(out, login)?;
    business_activity::install(out, login)?;
    course_hooks::install(out, login)?;
    schedule_webhooks::install(out, login)?;
    claim_rules::install(out, login)?;
    for (flag, marker, hooks) in GROUPS {
        for Hook(table, event, name, func) in *hooks {
            let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust {marker} v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.{flag}',true) is distinct from 'rust-v1')
 execute function private.{func}();
comment on trigger {name} on {table} is 'Luminovia Rust {marker} v1';"#
            )?;
        }
    }
    Ok(())
}
// Markers persist across upgrades, including the first two price triggers
// initially installed with replacement-day commands.
const GROUPS: &[(&str, &str, &[Hook])] = &[
    (
        "billing_event",
        "invoice commands",
        &[
            Hook(
                "public.invoices",
                "AFTER INSERT OR UPDATE OF status",
                "invoice_inbox_activity",
                "notify_invoice_activity",
            ),
            Hook(
                "public.invoices",
                "AFTER INSERT OR UPDATE OF status",
                "invoice_submission_review_receipt",
                "notify_invoice_submission_review",
            ),
            Hook(
                "public.payment_records",
                "AFTER INSERT",
                "payment_inbox_activity",
                "notify_invoice_payment",
            ),
        ],
    ),
    (
        "offer_revision",
        "lifecycle",
        &[Hook(
            "public.jobs",
            "BEFORE UPDATE",
            "bump_job_terms",
            "bump_terms_version",
        )],
    ),
    (
        "financial_amendment",
        "correction",
        &[Hook(
            "private.assignment_amendments",
            "AFTER INSERT",
            "capture_assignment_financial_amendment",
            "capture_assignment_financial_amendment",
        )],
    ),
    (
        "offer_split",
        "replacement day",
        &[
            Hook(
                "private.job_commission_offers",
                "BEFORE INSERT OR UPDATE",
                "normalize_role_offer",
                "normalize_role_offer",
            ),
            Hook(
                "private.job_commission_offers",
                "AFTER INSERT OR UPDATE",
                "clear_role_offer_public_rate",
                "clear_role_offer_public_rate",
            ),
        ],
    ),
];
