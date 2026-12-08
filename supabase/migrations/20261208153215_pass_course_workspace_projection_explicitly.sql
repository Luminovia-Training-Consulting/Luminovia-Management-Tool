begin;

-- Keep the existing authorities and edition-specific reads. Pass the display
-- projection as a value through the reader chain so GET does not change session
-- settings or need permission to set a custom PostgreSQL parameter.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_workspace_before_premium(uuid)'::regprocedure,
      'p_run_id uuid)', 'p_run_id uuid, p_projection text)',
      'coalesce(current_setting(''portal.course_workspace_projection'', true), '''')',
      'p_projection',
      'current_setting(''portal.course_workspace_projection'', true)',
      'p_projection'),
    ('private.standard_course_workspace(uuid,jsonb)'::regprocedure,
      'p_run_id uuid, p_context jsonb)', 'p_run_id uuid, p_context jsonb, p_projection text)',
      'current_setting(''portal.course_workspace_projection'', true)',
      'p_projection', null, null),
    ('private.course_workspace(uuid)'::regprocedure,
      'p_run_id uuid)', 'p_run_id uuid, p_projection text)',
      'private.standard_course_workspace(p_run_id, context)',
      'private.standard_course_workspace(p_run_id, context, p_projection)',
      'private.course_workspace_before_premium(p_run_id)',
      'private.course_workspace_before_premium(p_run_id, p_projection)'),
    ('private.course_workspace_before_personal_register(uuid)'::regprocedure,
      'p_run_id uuid)', 'p_run_id uuid, p_projection text)',
      'private.course_workspace(p_run_id)',
      'private.course_workspace(p_run_id, p_projection)', null, null),
    ('private.course_workspace_with_meeting_link(uuid)'::regprocedure,
      'p_run_id uuid)', 'p_run_id uuid, p_projection text)',
      'private.course_workspace_before_personal_register(p_run_id)',
      'private.course_workspace_before_personal_register(p_run_id, p_projection)', null, null)
  ) as patches(routine, signature, projected_signature, source, replacement, extra_source, extra_replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.routine);
    if cardinality(string_to_array(definition, patch.signature)) <> 2
      or cardinality(string_to_array(definition, patch.source)) <> 2 then
      raise exception 'Unexpected course workspace reader %', patch.routine;
    end if;
    definition := replace(replace(definition, patch.signature, patch.projected_signature),
      patch.source, patch.replacement);
    if patch.extra_source is not null then
      if cardinality(string_to_array(definition, patch.extra_source)) <> 2 then
        raise exception 'Unexpected course workspace projection %', patch.routine;
      end if;
      definition := replace(definition, patch.extra_source, patch.extra_replacement);
    end if;
    execute definition;
  end loop;
end;
$migration$;

revoke all on function private.course_workspace_before_premium(uuid,text),
  private.standard_course_workspace(uuid,jsonb,text), private.course_workspace(uuid,text),
  private.course_workspace_before_personal_register(uuid,text),
  private.course_workspace_with_meeting_link(uuid,text)
from public, anon, authenticated, service_role;
grant execute on function private.course_workspace_with_meeting_link(uuid,text) to authenticated;

-- Route existing full reads and internal consumers through the same reader.
create or replace function private.course_workspace(p_run_id uuid)
returns jsonb language sql stable security definer set search_path = ''
as $$ select private.course_workspace(p_run_id, 'full'); $$;

create or replace function private.course_workspace_with_meeting_link(p_run_id uuid)
returns jsonb language sql stable security definer set search_path = ''
as $$ select private.course_workspace_with_meeting_link(p_run_id, 'full'); $$;

-- Existing signatures remain available; use the explicit full variant for
-- any legacy private callers and remove the old session-setting reads.
create or replace function private.course_workspace_before_premium(p_run_id uuid)
returns jsonb language sql stable security definer set search_path = ''
as $$ select private.course_workspace_before_premium(p_run_id, 'full'); $$;

create or replace function private.course_workspace_before_personal_register(p_run_id uuid)
returns jsonb language sql stable security definer set search_path = ''
as $$ select private.course_workspace_before_personal_register(p_run_id, 'full'); $$;

create or replace function private.standard_course_workspace(p_run_id uuid, p_context jsonb)
returns jsonb language sql stable security invoker set search_path = ''
as $$ select private.standard_course_workspace(p_run_id, p_context, 'full'); $$;

create or replace function public.course_workspace(p_run_id uuid, p_projection text)
returns jsonb language plpgsql stable security invoker set search_path = ''
as $$
declare
  workspace jsonb;
begin
  if p_projection is null or p_projection not in ('browser', 'browser_compact') then
    raise invalid_parameter_value using message = 'Unknown course workspace projection';
  end if;
  workspace := private.course_workspace_with_meeting_link(p_run_id, p_projection);
  if (select edition from public.installation_capability_state) = 'internal' then
    return workspace;
  end if;
  return workspace || jsonb_build_object('repeat_request', null);
end;
$$;

commit;
