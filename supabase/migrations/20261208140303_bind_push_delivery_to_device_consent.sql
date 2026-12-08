-- A queued notification and its provider receipt belong to one device consent.
begin;

alter table private.push_subscriptions add column consent_generation bigint not null default 1;
alter table private.notification_push_outbox add column subscription_generation bigint;

-- Keep an existing unsent item only when it was queued after the latest known
-- device change. An old in-flight receipt cannot revoke a replacement device.
update private.notification_push_outbox delivery set subscription_generation = device.consent_generation
from private.push_subscriptions device
where delivery.subscription_id = device.id and delivery.state in ('pending','leased')
  and device.active and device.expires_at > now() and delivery.occurrence_at >= device.updated_at;

create function private.advance_push_device_consent()
returns trigger language plpgsql set search_path = '' as $$
begin
  if new.active is distinct from old.active or new.device_token is distinct from old.device_token
    or new.p256dh is distinct from old.p256dh or new.auth_secret is distinct from old.auth_secret
    or (old.expires_at <= now() and new.expires_at > now()) then
    new.consent_generation := old.consent_generation + 1;
  end if;
  return new;
end;
$$;
revoke all on function private.advance_push_device_consent() from public, anon, authenticated, service_role;
create trigger advance_push_device_consent
before update of active,device_token,p256dh,auth_secret,expires_at on private.push_subscriptions
for each row execute function private.advance_push_device_consent();

do $migration$
declare
  change record;
  definition text;
begin
  for change in select * from (values
    ('private.queue_notification_push()',
      $old$insert into private.notification_push_outbox(notification_id,subscription_id,occurrence_at)
 select new.id,s.id,new.created_at$old$,
      $new$insert into private.notification_push_outbox(notification_id,subscription_id,occurrence_at,subscription_generation)
 select new.id,s.id,new.created_at,s.consent_generation$new$),
    ('private.prepare_notification_push(uuid,uuid)',
      $old$or s.user_id is distinct from n.user_id$old$,
      $new$or s.user_id is distinct from n.user_id
 or o.subscription_generation is distinct from s.consent_generation$new$),
    ('private.finish_notification_push(uuid,uuid,text,text,integer)',
      $old$where id=o.subscription_id;end if;$old$,
      $new$where id=o.subscription_id and active and consent_generation=o.subscription_generation;end if;$new$)
  ) as changes(signature, before, after)
  loop
    definition := pg_catalog.pg_get_functiondef(change.signature::regprocedure);
    if cardinality(string_to_array(definition, change.before)) <> 2 then
      raise exception 'Unexpected push device consent boundary: %', change.signature;
    end if;
    execute replace(definition, change.before, change.after);
  end loop;
end;
$migration$;

commit;
