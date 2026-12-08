begin;

-- Assignment writers can hold a course or contact row before writing a settings
-- table. Reassignment holds both settings tables to pin the reviewed reference
-- set, so waiting for those rows would invert the ordinary writer's lock order.
-- Keep the scope locked on success and require another review when a row is busy.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.reassign_organisation_contact(uuid,uuid)'::regprocedure);
  previous constant text := $old$
  perform 1 from public.course_runs r join private.course_workspace_settings s on s.run_id=r.id
    where s.contact_id=plan.target_id order by r.id for share of r;
  perform 1 from public.organisation_contacts where id in (plan.target_id,p_replacement_id) order by id for update;
$old$;
  replacement constant text := $new$
  begin
    perform 1 from public.course_runs r join private.course_workspace_settings s on s.run_id=r.id
      where s.contact_id=plan.target_id order by r.id for share of r nowait;
    perform 1 from public.organisation_contacts where id in (plan.target_id,p_replacement_id)
      order by id for update nowait;
  exception when lock_not_available then
    raise exception 'Contact assignments are being edited; refresh the preview' using errcode='40001';
  end;
$new$;
begin
  if cardinality(string_to_array(definition,previous)) <> 2 then
    raise exception 'Unexpected reviewed contact reassignment lock sequence';
  end if;
  execute replace(definition,previous,replacement);
end;
$migration$;

commit;
