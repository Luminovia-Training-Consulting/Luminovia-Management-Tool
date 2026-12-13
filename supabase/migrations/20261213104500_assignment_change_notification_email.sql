begin;

-- Keep the event state recorded when the inbox occurrence queues delivery.
-- Later decisions can leave existing staff receipts valid without refreshing them.
alter table private.notification_email_outbox add column assignment_change_state text
  check (assignment_change_state in (
    'submitted','awaiting_response','accepted','rejected','withdrawn','applied','rescheduled','cancelled'
  ));

-- Assignment-change receipts already exist in the inbox. New occurrences use
-- the same existing email controls as other changes to the teaching calendar.
do $migration$
declare
  change record;
  definition text;
begin
  for change in select * from (values
    ('private.email_category_enabled(uuid,text)',
      $old$'calendar_invitation','course_schedule_changed','course_start_due','course_start_escalated'$old$,
      $new$'calendar_invitation','course_schedule_changed','course_start_due','course_start_escalated','assignment_change'$new$),
    ('private.notification_channel_category(text)',
      $old$'calendar_invitation','course_schedule_changed','course_start_due','course_start_escalated'$old$,
      $new$'calendar_invitation','course_schedule_changed','course_start_due','course_start_escalated','assignment_change'$new$),
    ('private.queue_notification_email()',
      $old$insert into private.notification_email_outbox(notification_id,occurrence_at)
   values(new.id,new.created_at) on conflict do nothing;$old$,
      $new$insert into private.notification_email_outbox(notification_id,occurrence_at,assignment_change_state)
   values(new.id,new.created_at,case when new.kind = 'assignment_change' then (
    select case
      when request.status = 'applied' and request.proposed->'cancel' = 'true'::jsonb then 'cancelled'
      when request.status = 'applied' and (
        request.original->'sessions' is distinct from request.proposed->'sessions'
        or request.proposed ? 'retire_session_id'
      ) then 'rescheduled'
      else request.status
    end
    from private.assignment_change_requests request
    where request.id = new.resource_id and request.status <> 'draft'
   ) end) on conflict do nothing;$new$),
    ('private.prepare_notification_email(uuid,uuid)',
      $old$course_heading text; course_job uuid;$old$,
      $new$course_heading text; course_job uuid; change_context jsonb;$new$),
    ('private.prepare_notification_email(uuid,uuid)',
      $old$ if n.kind in ('academy_course_enrolled','course_schedule_changed') then$old$,
      $new$ if n.kind = 'assignment_change' then
   -- The current recipient's notification target and preferences were both
   -- checked above. Only a public-facing course title and workflow state leave
   -- the database, without the proposal contents, fee or private notes.
   select job.title, jsonb_build_object('id', request.id, 'state', o.assignment_change_state)
   into course_heading,change_context
   from private.assignment_change_requests request
   join public.job_claims claim on claim.id = request.claim_id
   join public.jobs job on job.id = claim.job_id
   where request.id = n.resource_id and o.assignment_change_state is not null;
 elsif n.kind in ('academy_course_enrolled','course_schedule_changed') then$new$),
    ('private.prepare_notification_email(uuid,uuid)',
      $old$else '{}'::jsonb end;$old$,
      $new$else '{}'::jsonb end
  || case when change_context is not null then jsonb_build_object('assignment_change',change_context)
    else '{}'::jsonb end;$new$)
  ) as changes(signature, before, after)
  loop
    definition := pg_catalog.pg_get_functiondef(change.signature::regprocedure);
    if cardinality(string_to_array(definition, change.before)) <> 2 then
      raise exception 'Unexpected assignment change email boundary: %', change.signature;
    end if;
    execute replace(definition, change.before, change.after);
  end loop;
end;
$migration$;

commit;
