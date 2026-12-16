//! One installer for plain row hooks migrated to Rust. Never disable a hook
//! globally. A regular PostgREST writer still runs the original function, as
//! does the command login outside the corresponding scoped operation.
use std::io::{self, Write};

#[path = "academy_capacity.rs"]
mod academy_capacity;
pub(super) use academy_capacity::install_worker as install_capacity_worker;
#[path = "assignment_snapshot.rs"]
mod assignment_snapshot;
#[path = "authoring.rs"]
mod authoring;
#[path = "avatar.rs"]
mod avatar;
#[path = "business_activity.rs"]
mod business_activity;
mod native_zones;
pub(super) use business_activity::{activity_guard, activity_view, prior_pin_guard};
#[path = "claim_rules.rs"]
mod claim_rules;
#[path = "commission_hooks.rs"]
mod commission_hooks;
#[path = "course_hooks.rs"]
mod course_hooks;
#[path = "course_ownership.rs"]
mod course_ownership;
#[path = "invoice_authority.rs"]
mod invoice_authority;
#[path = "job_effects.rs"]
mod job_effects;
#[path = "participant_activity.rs"]
mod participant_activity;
#[path = "role_locks.rs"]
mod role_locks;
#[path = "schedule_webhooks.rs"]
mod schedule_webhooks;
#[path = "single_capacity.rs"]
mod single_capacity;
#[path = "taxonomy.rs"]
mod taxonomy;
#[path = "transition_activity.rs"]
mod transition_activity;

struct Hook(&'static str, &'static str, &'static str, &'static str);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    authoring::install(out, login)?;
    avatar::install(out, login)?;
    assignment_snapshot::install(out, login)?;
    commission_hooks::install(out, login)?;
    invoice_authority::install(out, login)?;
    job_effects::install(out, login)?;
    single_capacity::install(out, login)?;
    business_activity::install(out, login)?;
    native_zones::install(out, login)?;
    transition_activity::install(out, login)?;
    course_hooks::install(out, login)?;
    course_ownership::install(out, login)?;
    schedule_webhooks::install(out, login)?;
    taxonomy::install(out, login)?;
    claim_rules::install(out, login)?;
    academy_capacity::install(out, login)?;
    super::role_admission::account(out, login)?;
    role_locks::install(out, login)?;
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
        &[Hook(
            "private.job_commission_offers",
            "BEFORE INSERT OR UPDATE",
            "normalize_role_offer",
            "normalize_role_offer",
        )],
    ),
];

pub(super) fn trigger_pins() -> Vec<(String, String, String, String)> {
    let mut pins = job_effects::trigger_pins();
    pins.extend(course_hooks::trigger_pins());
    pins.extend(taxonomy::trigger_pins());
    pins.extend(academy_capacity::trigger_pins());
    pins.extend(single_capacity::trigger_pins());
    pins.extend(business_activity::trigger_pins());
    pins.extend(commission_hooks::trigger_pins());
    pins.extend(claim_rules::trigger_pins());
    pins
}
