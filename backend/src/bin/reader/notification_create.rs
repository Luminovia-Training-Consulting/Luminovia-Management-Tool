//! The queue writer sees only notices inserted by the source command, in
//! the same transaction. Device endpoints and auth secrets are never projected.
use super::commands::Commands;
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let gate = "current_user='authenticated' and current_setting('request.method',true)='POST'
 and exists(select from private.reader_installation where edition='internal')
 and nullif(current_setting('luminovia.notice_ids',true),'') is not null";
    c.install("native_notice_",gate,&[
        ("rows","id,user_id,resource_id,kind,created_at","public.notifications n",
          "n.id=any(string_to_array(nullif(current_setting('luminovia.notice_ids',true),''),',')::uuid[])
           and n.resource_id=nullif(current_setting('luminovia.notice_resource',true),'')::uuid
           and n.kind=current_setting('luminovia.notice_kind',true)
           and n.created_at=transaction_timestamp()
           and ((current_setting('luminovia.notice_origin',true)='invoice' and n.id in(select id from private.billing_notices))
             or (current_setting('luminovia.notice_origin',true)='claim' and n.id in(select id from private.allocate_notices))
             or (current_setting('luminovia.notice_origin',true)='contract' and n.id in(select id from private.contract_notice))
             or (current_setting('luminovia.notice_origin',true)='proposal' and n.id in(select id from private.proposal_notifications))
             or (current_setting('luminovia.notice_origin',true)='correction' and n.id in(select id from private.correct_notify)))","select"),
        ("preferences","user_id,case when current_setting('luminovia.notice_kind',true)='assignment_change' then events end as events,
           case when current_setting('luminovia.notice_origin',true)='invoice' then invoices end as invoices","private.notification_preferences p",
          "exists(select from private.native_notice_rows n join public.profiles a on a.id=n.user_id and a.active where n.user_id=p.user_id)","select"),
        ("delivery","user_id,email_enabled,version,exists(select from public.user_roles u where u.user_id=d.user_id
            and u.role in ('owner','admin','management','lecturer','senior_lecturer','client')) operational","private.delivery_preferences d",
          "exists(select from private.native_notice_preferences p join auth.users u on u.id=p.user_id and u.email_confirmed_at is not null where p.user_id=d.user_id)","select"),
        ("change","id,status,coalesce(proposed->'cancel'='true'::jsonb,false) cancel,
            (original->'sessions' is distinct from proposed->'sessions') changed,coalesce(proposed ? 'retire_session_id',false) retire",
            "private.assignment_change_requests","status<>'draft' and id in(select resource_id from private.native_notice_rows where kind='assignment_change')","select"),
        ("devices","id,user_id,consent_generation","private.push_subscriptions",
          "active and expires_at>now() and exists(select from private.push_configuration where singleton and enabled)
            and user_id in(select user_id from private.native_notice_preferences)","select"),
        ("email","notification_id,occurrence_at,assignment_change_state","private.notification_email_outbox o",
          "exists(select from private.native_notice_rows n join private.native_notice_delivery d on d.user_id=n.user_id
           where n.id=o.notification_id and n.created_at=o.occurrence_at
           and (o.assignment_change_state is null or n.kind='assignment_change'))",
           "insert(notification_id,occurrence_at,assignment_change_state)"),
        ("push","notification_id,occurrence_at,subscription_id,subscription_generation","private.notification_push_outbox o",
          "exists(select from private.native_notice_rows n join private.native_notice_devices s on s.user_id=n.user_id
           where n.id=o.notification_id and n.created_at=o.occurrence_at and o.subscription_id=s.id and o.subscription_generation=s.consent_generation)",
           "insert(notification_id,occurrence_at,subscription_id,subscription_generation)")
    ])
}

// Split INSERT from UPDATE so even a nested update to a native batch retains
// the original enqueue semantics. Recognize stock, reminder-only and repeated
// installations. Fail the installer transaction on an unrecognized hook.
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    for name in ["queue_notification_email", "queue_notification_push"] {
        let update = format!("{name}_on_refresh");
        let function = format!("EXECUTE FUNCTION private.{name}()");
        let original = format!(
            "CREATE TRIGGER {name} AFTER INSERT OR UPDATE OF created_at ON public.notifications FOR EACH ROW"
        );
        let insert =
            format!("CREATE TRIGGER {name} AFTER INSERT ON public.notifications FOR EACH ROW");
        let refresh = format!(
            "CREATE TRIGGER {update} AFTER UPDATE OF created_at ON public.notifications FOR EACH ROW"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.notifications'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O' and t.tgfoid=to_regprocedure('private.{name}()')
 and (pg_get_triggerdef(t.oid)=$expected${original} {function}$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust channel split v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${original} WHEN $start$))
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust notification inserts v2'
 and starts_with(pg_get_triggerdef(t.oid),$start${insert} WHEN $start$))))
 and not exists(select from pg_trigger t where t.tgrelid='public.notifications'::regclass and t.tgname='{update}'
 and (t.tgisinternal or t.tgenabled<>'O' or pg_get_triggerdef(t.oid)<>$expected${refresh} {function}$expected$))
 then '{login}' else '' end)::regrole;

{refresh_sql} {function};
{insert_sql}
 when (not coalesce(session_user='{login}'::name and current_user='authenticated' and pg_trigger_depth()=0 and
 ((current_setting('request.path',true)='/rpc/refresh_my_notifications'
 and new.kind in ('session_reminder','task_due','qualification_expiring','contract_expiring') and new.user_id=auth.uid())
 or (current_setting('luminovia.notice_insert',true)='rust-v1'
 and current_setting('request.method',true)='POST'
 and ((current_setting('luminovia.notice_origin',true)='invoice'
       and new.kind in ('invoice_approved','invoice_rejected','invoice_cancelled','invoice_paid','invoice_fully_credited','payment_received'))
   or (current_setting('luminovia.notice_origin',true)='claim' and new.kind='claim_confirmed')
   or (current_setting('luminovia.notice_origin',true)='contract' and new.kind='contract_available')
   or (current_setting('luminovia.notice_origin',true) in ('proposal','correction') and new.kind='assignment_change'))
 and new.kind=current_setting('luminovia.notice_kind',true)
 and new.resource_id::text=current_setting('luminovia.notice_resource',true))),false))
 {function};
comment on trigger {name} on public.notifications is 'Luminovia Rust notification inserts v2';"#,
            refresh_sql = refresh.replacen("CREATE TRIGGER", "CREATE OR REPLACE TRIGGER", 1),
            insert_sql = insert.replacen("CREATE TRIGGER", "CREATE OR REPLACE TRIGGER", 1)
        )?;
    }
    Ok(())
}
