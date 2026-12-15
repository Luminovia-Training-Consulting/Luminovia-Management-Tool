use std::io::{self, Write};

/// Outbox grants cover only the current transaction's new reminders. Bind
/// push rows to the exact device generation selected for that notification.
pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    for (name, fields, device) in [
        ("email", "notification_id,occurrence_at", ""),
        ("push", "notification_id,occurrence_at,subscription_id,subscription_generation",
          "and exists(select from private.relay_due_devices d where d.notification_id=o.notification_id
             and d.id=o.subscription_id and d.consent_generation=o.subscription_generation)"),
    ] {
        writeln!(out, r#"create or replace view private.relay_due_{name} with (security_barrier=true) as
 select {fields} from private.notification_{name}_outbox o
 where exists(select from private.relay_due_rows n where n.id=o.notification_id and n.created_at=o.occurrence_at)
 {device} with local check option;
revoke all on private.relay_due_{name} from public,anon,authenticated,service_role;
grant insert({fields}) on private.relay_due_{name} to service_role;"#)?;
    }
    Ok(())
}
