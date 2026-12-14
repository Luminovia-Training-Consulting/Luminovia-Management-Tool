//! One installer for plain row hooks migrated to Rust. Never disable a hook
//! globally. A regular PostgREST writer still runs the original function, as
//! does the command login outside the corresponding scoped operation.
use std::io::{self, Write};

struct Hook(&'static str, &'static str, &'static str, &'static str);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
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
        "claim_ledger",
        "allocation",
        &[
            Hook(
                "public.job_claims",
                "BEFORE INSERT",
                "apply_role_claim_rate",
                "apply_role_claim_rate",
            ),
            Hook(
                "public.job_claims",
                "AFTER INSERT",
                "capture_claim_revenue",
                "capture_claim_revenue",
            ),
        ],
    ),
    (
        "offer_revision",
        "lifecycle",
        &[
            Hook(
                "public.jobs",
                "BEFORE UPDATE",
                "job_lifecycle_revision",
                "bump_job_lifecycle_version",
            ),
            Hook(
                "public.jobs",
                "BEFORE UPDATE",
                "bump_job_terms",
                "bump_terms_version",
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
        "handoff",
        "handoff",
        &[
            Hook(
                "public.job_claims",
                "AFTER UPDATE OF status",
                "close_cancelled_substitutions",
                "close_cancelled_substitutions",
            ),
            Hook(
                "public.job_claims",
                "AFTER UPDATE OF status",
                "supersede_assignment_withdrawals",
                "supersede_assignment_withdrawals",
            ),
            Hook(
                "private.job_substitutions",
                "AFTER UPDATE OF status",
                "reconcile_directed_marketplace_offer",
                "reconcile_directed_marketplace_offer_trigger",
            ),
        ],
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
    (
        "sick_day",
        "replacement day",
        &[Hook(
            "private.emergency_assignment_days",
            "AFTER INSERT",
            "retire_emergency_legacy_handover",
            "retire_new_emergency_legacy_handover",
        )],
    ),
];
