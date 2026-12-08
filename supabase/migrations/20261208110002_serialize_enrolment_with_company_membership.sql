begin;

-- Take the learner's profile and membership locks before touching course
-- enrolments. Ending company membership takes the same membership row for
-- update before removing enrolled rows, so either order leaves a consistent roster.
create function private.lock_active_course_participant(p_user_id uuid, p_organisation_id uuid)
returns boolean language plpgsql security invoker set search_path = '' as $$
begin
  perform 1 from public.profiles where id=p_user_id for key share;
  if not found then return false; end if;
  perform 1 from private.company_participant_memberships
    where organisation_id=p_organisation_id and user_id=p_user_id and status='active' for share;
  if not found then return false; end if;
  return private.active_company_participant(p_user_id,p_organisation_id);
end;
$$;
revoke all on function private.lock_active_course_participant(uuid,uuid)
  from public,anon,authenticated,service_role;

-- Batch assignment and learning programmes already serialize membership changes
-- through the participant advisory lock and the membership row lock, respectively.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.manage_course_enrolment_before_chat_autosync(uuid,uuid,text)'::regprocedure,
      'if not private.active_company_participant(p_user_id,organisation_id) or',
      'if not private.lock_active_course_participant(p_user_id,organisation_id) or'),
    ('private.integration_course_operation(uuid,text,text,uuid,text)'::regprocedure,
      'if not found or not private.active_company_participant(participant,credential.company_id) then',
      'if not found or not private.lock_active_course_participant(participant,credential.company_id) then')
  ) changes(signature,anchor,replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition,patch.anchor)) <> 2 then
      raise exception 'Expected one reviewed course enrolment boundary in %',patch.signature;
    end if;
    execute replace(definition,patch.anchor,patch.replacement);
  end loop;
end;
$migration$;

commit;
