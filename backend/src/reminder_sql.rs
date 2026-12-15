//! Exact statements shared by the scheduled reminder worker and its hook guards.
//! Only successful inserts are eligible for channel delivery.
pub const INSERT: &str = "insert into private.relay_reminder_insert(user_id,kind,resource_id)
 select r.recipient::uuid,r.kind,r.id::uuid
 from unnest($1::text[],$2::text[],$3::text[]) as r(recipient,kind,id)
 on conflict do nothing returning id::text";

pub const EMAIL: &str = "insert into private.relay_due_email(notification_id,occurrence_at)
 select n.id,n.created_at from private.relay_due_rows n
 where n.id=any($1::text[]::uuid[]) on conflict do nothing";

pub const PUSH: &str = "insert into private.relay_due_push(notification_id,occurrence_at,subscription_id,subscription_generation)
 select n.id,n.created_at,d.id,d.consent_generation from private.relay_due_rows n
 join private.relay_due_devices d on d.notification_id=n.id
 where n.id=any($1::text[]::uuid[]) on conflict do nothing";
