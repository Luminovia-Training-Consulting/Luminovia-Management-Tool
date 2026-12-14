use std::io::{self, Write};
pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    for (suffix,fields,table,restriction,permissions) in [
 ("email","user_id,last_reminder_scan_at","private.delivery_preferences",
 "exists(select from private.relay_scope where internal and operation='refresh_email')
 and exists(select from public.profiles p join auth.users u on u.id=p.id join private.notification_preferences n on n.user_id=p.id
 where p.id=delivery_preferences.user_id and p.active and u.email_confirmed_at is not null and n.reminders)
 and (email_enabled or (version=1 and exists(select from public.user_roles r where r.user_id=delivery_preferences.user_id
 and r.role in('owner','admin','management','lecturer','senior_lecturer','client'))))",
 "select,update(last_reminder_scan_at)"),
 ("push","user_id","private.notification_preferences",
 "exists(select from private.relay_scope where internal and operation='refresh_push')
 and reminders and exists(select from private.push_configuration where enabled)
 and exists(select from public.profiles p where p.id=notification_preferences.user_id and p.active)","select,update(user_id)"),
 ("devices","user_id,id,last_reminder_scan_at","private.push_subscriptions",
 "active and expires_at>now() and user_id in(select user_id from private.relay_reminder_push)","select,update(last_reminder_scan_at)"),
 ("insert","user_id,kind,resource_id","public.notifications",
 "kind in('task_due','session_reminder','qualification_expiring','contract_expiring')
 and user_id in(select user_id from private.relay_reminder_email union all select user_id from private.relay_reminder_push)",
 "insert")
 ]{
 writeln!(out,"create or replace view private.relay_reminder_{suffix} with (security_barrier=true) as
 select {fields} from {table} where {restriction} with local check option;
 revoke all on private.relay_reminder_{suffix} from public,anon,authenticated,service_role;
 grant {permissions} on private.relay_reminder_{suffix} to service_role;")?;
 }
    Ok(())
}
