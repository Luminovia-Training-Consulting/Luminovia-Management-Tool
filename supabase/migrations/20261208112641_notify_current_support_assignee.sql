begin;

-- Resolve public-activity recipients from the saved assignment and current
-- support eligibility. Keep the historical assignment when a role is revoked.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.update_support_ticket(uuid,text,jsonb,integer,uuid)'::regprocedure);
  assignment_write constant text := $anchor$update private.support_tickets set assigned_to=target where id=ticket.id;$anchor$;
  public_activity constant text := $anchor$if not internal then
  insert into public.notifications(user_id,kind,resource_id)$anchor$;
begin
  if cardinality(string_to_array(definition, assignment_write)) <> 2
    or cardinality(string_to_array(definition, public_activity)) <> 2 then
    raise exception 'Unexpected support recipient transaction';
  end if;
  definition := replace(definition, assignment_write, assignment_write || $saved$
  ticket.assigned_to := target;$saved$);
  execute replace(definition, public_activity, $recipients$if not internal then
  if ticket.assigned_to is not null and not exists (
    select 1 from public.profiles profile
    join public.user_roles member on member.user_id = profile.id
    join public.role_permissions permission on permission.role = member.role
    where profile.id = ticket.assigned_to and profile.active
      and permission.permission = 'support.manage'
  ) then
    ticket.assigned_to := null;
  end if;
  insert into public.notifications(user_id,kind,resource_id)$recipients$);
end;
$migration$;

commit;
