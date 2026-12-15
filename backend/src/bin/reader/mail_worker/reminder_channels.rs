use std::io::{self, Write};

/// Channel preferences and current device consent for the already scoped
/// reminder rows. The due-row view is the authority for operation, worker,
/// transaction and newly-created reminder membership.
pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.relay_due_choices with (security_barrier=true) as
 select n.id,d.email_enabled,d.version,
 exists(select from public.user_roles r where r.user_id=n.user_id
        and r.role in('owner','admin','management','lecturer','senior_lecturer','client')) default_role,
 exists(select from auth.users u where u.id=n.user_id and u.email_confirmed_at is not null) verified,
 exists(select from public.profiles p where p.id=n.user_id and p.active) active,
 p.reminders,
 exists(select from private.push_configuration c where c.singleton and c.enabled) push_enabled,
 p.delivery_channels->'email'->'reminders' email_choice,
 p.delivery_channels->'push'->'reminders' push_choice,
 array(select r.role::text from public.user_roles r where r.user_id=n.user_id and d.version=1 and d.email_enabled is not true) recipient_roles
 from private.relay_due_rows n
 left join private.delivery_preferences d on d.user_id=n.user_id
 left join private.notification_preferences p on p.user_id=n.user_id;
revoke all on private.relay_due_choices from public,anon,authenticated,service_role;
grant select on private.relay_due_choices to service_role;

create or replace view private.relay_due_devices with (security_barrier=true) as
 select s.id,n.id notification_id,s.consent_generation
 from private.relay_due_rows n
 join private.push_subscriptions s on s.user_id=n.user_id and s.active and s.expires_at>now()
 join public.profiles p on p.id=n.user_id and p.active
 where exists(select from private.push_configuration c where c.singleton and c.enabled);
revoke all on private.relay_due_devices from public,anon,authenticated,service_role;
grant select on private.relay_due_devices to service_role;"#
    )
}
