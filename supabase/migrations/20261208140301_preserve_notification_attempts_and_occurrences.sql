-- A reservation does not spend a delivery attempt until work may have been sent.
begin;

create index notification_push_outbox_expired_leases
  on private.notification_push_outbox(lease_until, id)
  where state in ('leased', 'sending');

do $migration$
declare
  change record;
  definition text;
begin
  for change in select * from (values
    ('private.lease_notification_emails(integer)',
      $old$state=case when o.state='sending' then 'uncertain' when o.attempts>=5 then 'failed' else 'pending' end,$old$,
      $new$state=case when o.state='sending' then 'uncertain' else 'pending' end,
  attempts=case when o.state='leased' then greatest(0,o.attempts-1) else o.attempts end,$new$),
    ('private.lease_notification_emails(integer)',
      $old$finished_at=case when o.state='sending' or o.attempts>=5 then now() else null end,$old$,
      $new$finished_at=case when o.state='sending' then now() else null end,$new$),
    ('private.lease_notification_push(integer)',
      $old$and lease_until<=now() for update skip locked limit 100$old$,
      $new$and lease_until<=now() order by lease_until,id for update skip locked limit 100$new$),
    ('private.lease_notification_push(integer)',
      $old$state=case when state='sending' then 'uncertain' when attempts>=5 then 'failed' else 'pending' end,$old$,
      $new$state=case when o.state='sending' then 'uncertain' else 'pending' end,
 attempts=case when o.state='leased' then greatest(0,o.attempts-1) else o.attempts end,$new$),
    ('private.lease_notification_push(integer)',
      $old$finished_at=case when state='sending' or attempts>=5 then now() else null end$old$,
      $new$finished_at=case when o.state='sending' then now() else null end$new$),
    ('private.prepare_notification_email(uuid,uuid)',
      $old$if not private.notification_channel_selected(n.user_id,n.kind,'email')$old$,
      $new$if n.created_at is distinct from o.occurrence_at
 or not private.notification_channel_selected(n.user_id,n.kind,'email')$new$),
    ('private.prepare_notification_push(uuid,uuid)',
      $old$if not private.notification_channel_selected(n.user_id,n.kind,'push')$old$,
      $new$if n.created_at is distinct from o.occurrence_at
 or not private.notification_channel_selected(n.user_id,n.kind,'push')$new$)
  ) as changes(signature, before, after)
  loop
    definition := pg_catalog.pg_get_functiondef(change.signature::regprocedure);
    if cardinality(string_to_array(definition, change.before)) <> 2 then
      raise exception 'Unexpected notification lease boundary: %', change.signature;
    end if;
    execute replace(definition, change.before, change.after);
  end loop;
end;
$migration$;

commit;
