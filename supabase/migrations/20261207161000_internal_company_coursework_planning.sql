begin;

-- A current company contact can coordinate coursework for that company's
-- Premium course. An enrolled contact retains their existing learner view.
create function private.course_assignment_company_editor(p_context jsonb)
returns boolean language sql stable security invoker set search_path = '' as $$
  select coalesce((p_context->>'client')::boolean, false)
    and not coalesce((p_context->>'learner')::boolean, false)
    and exists (select 1 from private.installation_identity where edition = 'internal');
$$;

revoke all on function private.course_assignment_company_editor(jsonb)
  from public, anon, authenticated, service_role;

-- Extend the current versioned writer and projection without adding role
-- arguments or changing the published result shape. The course context checks
-- the current organisation and Premium access, and the writer also locks the
-- relevant current membership before checking its permissions.
do $migration$
declare
  item record;
  definition text;
begin
  for item in select * from (values
    ('private.course_assignments(uuid,uuid,integer)',
      $old$  learner boolean := coalesce((context->>'learner')::boolean, false);$old$,
      $new$  learner boolean := coalesce((context->>'learner')::boolean, false);
  company_editor boolean := private.course_assignment_company_editor(context);$new$, 1),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$if not staff and not learner then raise insufficient_privilege; end if;$old$,
      $new$if not staff and not learner and not company_editor then raise insufficient_privilege; end if;$new$, 1),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$case when staff then a.current_version else a.published_version end$old$,
      $new$case when staff or company_editor then a.current_version else a.published_version end$new$, 2),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$'extensions', case when staff then$old$,
      $new$'extensions', case when staff or company_editor then$new$, 1),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$and (staff or private.course_assignment_team_access(team.id, a.id, auth.uid()))$old$,
      $new$and (staff or (learner and private.course_assignment_team_access(team.id, a.id, auth.uid())))$new$, 1),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$where attempt.assignment_id = a.id and ($old$,
      $new$where attempt.assignment_id = a.id and (staff or learner) and ($new$, 1),
    ('private.course_assignments(uuid,uuid,integer)',
      $old$'can_manage', staff and private.course_submission_write_enabled()$old$,
      $new$'can_manage', (staff or company_editor) and private.course_submission_write_enabled()$new$, 1),
    ('private.course_assignment_action(uuid,uuid,text,jsonb,integer)',
      $old$if (context->>'staff')::boolean is not true then raise insufficient_privilege; end if;$old$,
      $new$if (context->>'staff')::boolean is not true and not (
      p_action in ('save', 'publish', 'extend') and private.course_assignment_company_editor(context)
    ) then raise insufficient_privilege; end if;$new$, 1)
  ) as patches(signature, previous, replacement, matches)
  loop
    definition := pg_catalog.pg_get_functiondef(item.signature::regprocedure);
    if cardinality(string_to_array(definition, item.previous)) <> item.matches + 1 then
      raise exception 'Unexpected coursework permission in %', item.signature;
    end if;
    execute replace(definition, item.previous, item.replacement);
  end loop;
end;
$migration$;

commit;
