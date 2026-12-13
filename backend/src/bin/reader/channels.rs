//! Self-service device registration. Public configuration and device labels
//! are readable separately from endpoint and subscription key mutations.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "notice_delivery_options",
        r#"select a.edition,d.email_enabled,d.quiet_start,d.quiet_end,d.time_zone,d.version,
 u.email_confirmed_at is not null as verified from private.notice_actor a join auth.users u on u.id=a.id
 join private.delivery_preferences d on d.user_id=a.id where a.edition<>'internal' or not a.participant"#,
    ),
    Projection::new(
        "notice_push",
        r#"select enabled,public_key from private.push_configuration where singleton
 and exists(select from private.notice_actor where edition='internal' and not participant)"#,
    ),
    Projection::new(
        "notice_devices",
        r#"select id,device_token,label,created_at,expires_at,consent_generation
 from private.push_subscriptions where user_id=auth.uid() and active and exists(select from private.notice_push)"#,
    ),
    Projection::new(
        "notice_upcoming",
        r#"select s.id,s.starts_at from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id
 where c.lecturer_id=auth.uid() and c.status='confirmed' and s.released_at is null"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    access.install(
        "channel_write_",
        "exists(select from private.notice_delivery_options)",
        &[(
            "delivery",
            "user_id,email_enabled,quiet_start,quiet_end,time_zone,version,updated_at",
            "private.delivery_preferences",
            "user_id=auth.uid()",
            "select,update(email_enabled,quiet_start,quiet_end,time_zone,version,updated_at)",
        )],
    )?;
    access.install("channel_write_","exists(select from private.notice_actor where edition='internal' and not participant)",&[
 ("devices","id,user_id,endpoint,p256dh,auth_secret,device_token,label,active,expires_at,updated_at,consent_generation",
 "private.push_subscriptions","user_id=auth.uid()",
 "select(id,endpoint,active,expires_at,consent_generation,device_token,p256dh,auth_secret),insert(user_id,endpoint,p256dh,auth_secret,device_token,label,expires_at),update(p256dh,auth_secret,device_token,label,active,expires_at,updated_at,consent_generation)"),
 ("reminders","id,user_id,kind,resource_id,created_at","public.notifications",
 "user_id=auth.uid() and kind in ('task_due','session_reminder','contract_expiring','qualification_expiring')",
 "select,insert(user_id,kind,resource_id,created_at)"),
 ("email","notification_id,occurrence_at","private.notification_email_outbox",
 "exists(select from private.channel_write_reminders n where n.id=notification_id and n.created_at=occurrence_at)",
 "select,insert(notification_id,occurrence_at)"),
 ("push","notification_id,subscription_id,occurrence_at,subscription_generation","private.notification_push_outbox",
 "exists(select from private.channel_write_reminders n where n.id=notification_id and n.created_at=occurrence_at)
 and exists(select from private.notice_devices d where d.id=subscription_id and d.consent_generation=subscription_generation)",
 "select,insert(notification_id,subscription_id,occurrence_at,subscription_generation)"),
 ])
}

/// Only the four self-service reminder kinds use the new queue producer.
/// Preserve ordinary Supabase writes and all other notice sources.
pub(super) fn separate_writers(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    for (name, event, table, filter) in [
        (
            "advance_push_device_consent",
            "BEFORE UPDATE OF active, device_token, p256dh, auth_secret, expires_at",
            "private.push_subscriptions",
            false,
        ),
        (
            "filter_optional_notification",
            "BEFORE INSERT",
            "public.notifications",
            true,
        ),
        (
            "queue_notification_email",
            "AFTER INSERT OR UPDATE OF created_at",
            "public.notifications",
            true,
        ),
        (
            "queue_notification_push",
            "AFTER INSERT OR UPDATE OF created_at",
            "public.notifications",
            true,
        ),
    ] {
        let extra = if filter {
            " or new.kind not in ('task_due','session_reminder','qualification_expiring','contract_expiring')"
        } else {
            ""
        };
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let function = format!("EXECUTE FUNCTION private.{name}()");
        writeln!(
            out,
            r#"select exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {function}$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust channel split v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and t.tgfoid=to_regprocedure('private.{name}()')))) as split_channel \gset
\if :split_channel
create or replace trigger {name} {event} on {table} for each row
 when (session_user <> '{login}'::name{extra}) {function};
comment on trigger {name} on {table} is 'Luminovia Rust channel split v1';
\endif"#
        )?;
    }
    Ok(())
}
