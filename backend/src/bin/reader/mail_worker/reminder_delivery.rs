use std::io::{self, Write};

/// Restrict reminder insertion and receipt reads to the current native refresh
/// operation. The caller supplies the single compiled service login identity.
pub(super) fn views(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"
create or replace view private.relay_reminder_insert with (security_barrier=true) as
 select user_id,kind,resource_id,id,created_at from public.notifications
 where kind in ('task_due','session_reminder','qualification_expiring','contract_expiring')
 and (user_id in(select user_id from private.relay_reminder_email)
   or user_id in(select user_id from private.relay_reminder_push))
 and exists(select from private.relay_scope where internal and operation in ('refresh_email','refresh_push'))
 with local check option;
revoke all on private.relay_reminder_insert from public,anon,authenticated,service_role;
grant insert(user_id,kind,resource_id),select(id) on private.relay_reminder_insert to service_role;
comment on view private.relay_reminder_insert is 'Luminovia Rust reminders v1 {login}';

create or replace view private.relay_due_rows with (security_barrier=true) as
 select id,user_id,created_at from public.notifications
 where xmin=pg_current_xact_id_if_assigned()::xid and created_at=transaction_timestamp()
 and session_user='{login}'::name and current_user='service_role'::name
 and exists(select from private.relay_scope where internal and operation in ('refresh_email','refresh_push'))
 and kind in ('task_due','session_reminder','qualification_expiring','contract_expiring');
revoke all on private.relay_due_rows from public,anon,authenticated,service_role;
grant select on private.relay_due_rows to service_role;
"#
    )
}
