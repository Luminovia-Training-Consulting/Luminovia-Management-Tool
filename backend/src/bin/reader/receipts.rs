//! Limited recipient data for invoice transitions. No contact details are
//! passed to the command service. Mail delivery uses the ordinary outbox.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "receipt_managers",
        r#"select p.id from public.profiles p where p.active
        and exists(select from private.case_actor)
        and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
            where u.user_id=p.id and r.permission='finance.manage')"#,
    ),
    Projection::new(
        "receipt_teachers",
        r#"select c.id,c.lecturer_id from private.case_claims c
        join public.profiles p on p.id=c.lecturer_id where p.active and exists(
            select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs:&[Definition]=&[
        ("manager","user_id,kind,resource_id,created_at,read_at,id","public.notifications",
        "exists(select from private.receipt_managers m where m.id=notifications.user_id) and (
            (kind='invoice_review_requested' and exists(select from private.case_requests r where r.id=resource_id and r.status='pending'))
            or (kind in ('invoice_correction_acknowledged','invoice_correction_disputed') and user_id<>auth.uid()
            and exists(select from private.series_write_response c where c.id=resource_id and c.accepted is not null)))",
        "select,insert(user_id,kind,resource_id),update(created_at,read_at)"),
        ("teacher","user_id,kind,resource_id,id,created_at","public.notifications",
        "(select finance from private.case_actor) and exists(select from private.receipt_teachers t where t.lecturer_id=notifications.user_id and (
           (kind in ('invoice_exception_available','invoice_exception_revoked') and exists(select from private.series_exceptions x where x.id=resource_id and x.claim_id=t.id))
           or (kind in ('invoice_series_available','invoice_series_revoked') and exists(select from private.series_approvals a where a.id=resource_id and a.claim_id=t.id))
           or (kind in ('invoice_correction_proposed','invoice_correction_withdrawn') and exists(select from private.series_corrections c where c.id=resource_id and c.claim_id=t.id))
           or (kind in ('invoice_correction_repayment_recorded','invoice_correction_repayment_voided') and exists(select from private.series_repayments p
             join private.series_corrections c on c.id=p.correction_id where p.id=resource_id and c.claim_id=t.id))))",
        "select,insert(user_id,kind,resource_id)"),
    ];
    access.install(
        "receipt_to_",
        "exists(select from private.case_actor)",
        defs,
    )
}

/// Existing Supabase callers still need the old hooks until their routes have
/// moved. Restrict each known hook to those callers. Never create a legacy
/// trigger on an installation that already removed it.
pub(super) fn separate_writers(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    for (table, name, columns, handler) in [
        (
            "invoice_review_requests",
            "invoice_review_request_receipt",
            "status",
            "notify_invoice_review_request()",
        ),
        (
            "invoice_exception_approvals",
            "invoice_exception_decision_receipt",
            "revoked_at",
            "notify_invoice_exception_decision('invoice_exception')",
        ),
        (
            "invoice_series_approvals",
            "invoice_series_decision_receipt",
            "revoked_at",
            "notify_invoice_exception_decision('invoice_series')",
        ),
        (
            "invoice_series_corrections",
            "invoice_correction_inbox",
            "accepted, withdrawn_at",
            "notify_invoice_correction()",
        ),
        (
            "invoice_series_repayments",
            "invoice_correction_repayment_inbox",
            "voided_at",
            "notify_invoice_correction_repayment()",
        ),
    ] {
        let original = format!(
            "CREATE TRIGGER {name} AFTER INSERT OR UPDATE OF {columns} ON private.{table} FOR EACH ROW"
        );
        let action = format!("EXECUTE FUNCTION private.{handler}");
        writeln!(
            out,
            r#"select exists(select from pg_trigger t
              where t.tgrelid='private.{table}'::regclass and t.tgname='{name}' and not t.tgisinternal
              and t.tgenabled='O' and regexp_replace(pg_get_triggerdef(t.oid),
                $pat$ WHEN \(\(SESSION_USER <> '[a-z_][a-z0-9_]*'::name\)\)$pat$, '') =
                $hook${original} {action}$hook$)
              as legacy_receipt \gset
\if :legacy_receipt
create or replace trigger {name} after insert or update of {columns} on private.{table}
    for each row when (session_user <> '{login}'::name) execute function private.{handler};
\endif"#
        )?;
    }
    Ok(())
}
