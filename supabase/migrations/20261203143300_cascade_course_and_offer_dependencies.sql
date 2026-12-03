begin;

alter function private.deletion_scope(text, uuid)
  rename to deletion_scope_before_course_offer_dependencies;

-- Scope course-owned operations by the exact course or session. A course's
-- creation receipt is owned even though its FK was declared ON DELETE SET NULL.
create function private.deletion_course_owned_relations()
returns table (relation regclass, key_column name, parent regclass)
language sql immutable set search_path = '' as $$
  select relation::regclass, key_column::name, parent::regclass from (values
    ('private.course_creator_drafts', 'course_run_id', 'public.course_runs'),
    ('private.academy_course_draft_requests', 'run_id', 'public.course_runs'),
    ('private.course_class_assignments', 'course_id', 'public.course_runs'),
    ('private.course_workspace_settings', 'run_id', 'public.course_runs'),
    ('private.course_preparation_items', 'run_id', 'public.course_runs'),
    ('private.academy_preparation_requests', 'course_id', 'public.course_runs'),
    ('private.course_readiness_settings', 'course_run_id', 'public.course_runs'),
    ('private.course_readiness_tasks', 'course_run_id', 'public.course_runs'),
    ('private.course_instruction_receipts', 'course_run_id', 'public.course_runs'),
    ('private.course_readiness_events', 'course_run_id', 'public.course_runs'),
    ('private.course_content_drafts', 'course_run_id', 'public.course_runs'),
    ('private.course_content_revisions', 'course_run_id', 'public.course_runs'),
    ('private.course_welcome_revisions', 'course_run_id', 'public.course_runs'),
    ('private.course_meeting_links', 'course_run_id', 'public.course_runs'),
    ('private.course_start_policies', 'course_run_id', 'public.course_runs'),
    ('private.course_start_alerts', 'course_run_id', 'public.course_runs'),
    ('private.course_closeout_reviews', 'course_run_id', 'public.course_runs'),
    ('private.course_prepared_days', 'course_run_id', 'public.course_runs'),
    ('private.training_control_acknowledgements', 'run_id', 'public.course_runs'),
    ('private.training_course_delivery', 'course_run_id', 'public.course_runs'),
    ('private.training_session_delivery', 'course_session_id', 'public.course_sessions')
  ) owned(relation, key_column, parent);
$$;

create function private.deletion_scope(p_kind text, p_id uuid)
returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_course_offer_dependencies(p_kind, p_id);
  result jsonb := '[]'::jsonb;
  dependency record;
  job_scope jsonb;
  keys text;
  identities text;
begin
  if p_kind <> 'course_run'
     or (select edition from private.installation_identity) is distinct from 'internal' then
    return scope;
  end if;

  scope := private.deletion_add_scope(scope, 'public.course_sessions',
    format('x.course_run_id=%L::uuid', p_id));
  for dependency in select * from private.deletion_course_owned_relations() loop
    scope := private.deletion_add_scope(scope, dependency.relation::text,
      case when dependency.parent = 'public.course_sessions'::regclass then
        format('x.%I in (select id from public.course_sessions where course_run_id=%L::uuid)',
          dependency.key_column, p_id)
      else format('x.%I=%L::uuid', dependency.key_column, p_id) end);
  end loop;

  -- Older course scopes used a historical copy of the job graph and missed
  -- newer publication rows and assignment dependencies. Use the same current
  -- scope as a direct deletion and retain the authority checks inside it.
  for job_scope in
    select private.deletion_scope_before_course_offer_dependencies('job', job.id)
    from public.jobs job where job.course_run_id = p_id order by job.id
  loop
    scope := scope || job_scope;
  end loop;

  -- Merge duplicate selectors and bind dependent rows to exact primary keys.
  -- Their selectors can no longer stop matching after a parent is removed.
  for dependency in
    select entry->>'table' relation,
      string_agg('(' || (entry->>'predicate') || ')', ' or ' order by position) predicate
    from jsonb_array_elements(scope) with ordinality item(entry, position)
    group by entry->>'table' order by min(position)
  loop
    select string_agg(format('x.%I', attribute.attname), ',' order by key.ordinality) into keys
    from pg_catalog.pg_constraint constraint_row
    cross join lateral unnest(constraint_row.conkey) with ordinality key(attnum, ordinality)
    join pg_catalog.pg_attribute attribute
      on attribute.attrelid = constraint_row.conrelid and attribute.attnum = key.attnum
    where constraint_row.contype = 'p' and constraint_row.conrelid = dependency.relation::regclass;
    if keys is null then
      raise exception 'Course deletion relation % requires a primary key', dependency.relation;
    end if;
    execute format('select string_agg(quote_literal(row(%1$s)::text),'','' order by row(%1$s)::text)
      from %2$s x where %3$s', keys, dependency.relation, dependency.predicate) into identities;
    -- Job notifications also have non-FK resource links. Retain their live
    -- predicates so the existing write fence can catch newly queued notices.
    if dependency.relation in ('public.notifications', 'private.notification_email_outbox',
        'private.notification_push_outbox', 'private.customer_order_receipts') then
      result := private.deletion_add_scope(result, dependency.relation,
        case when identities is null then dependency.predicate else
          format('(%s) or (row(%s)::text in (%s))', dependency.predicate, keys, identities)
        end);
    elsif identities is not null then
      result := private.deletion_add_scope(result, dependency.relation,
        format('row(%s)::text in (%s)', keys, identities));
    end if;
  end loop;

  return result;
end;
$$;

revoke all on function private.deletion_course_owned_relations(),
  private.deletion_scope_before_course_offer_dependencies(text, uuid),
  private.deletion_scope(text, uuid) from public, anon, authenticated, service_role;

-- Finance rights must still be present if a course plan includes an eligible
-- invoice owned exclusively by a linked job.
do $migration$
declare
  definition text := pg_get_functiondef('private.deletion_operation_authorized(uuid,uuid)'::regprocedure);
  marker constant text := 'o.kind = ''job'' and private.deletion_selector(o.scope, ''public.invoices'')';
  target regclass;
begin
  if cardinality(string_to_array(definition, marker)) <> 2 then
    raise exception 'Expected the current finance authorization for deletion';
  end if;
  execute replace(definition, marker,
    'o.kind in (''job'', ''course_run'') and private.deletion_selector(o.scope, ''public.invoices'')');

  for target in select relation from private.deletion_course_owned_relations() loop
    if not exists (
      select 1 from pg_catalog.pg_trigger
      where tgrelid = target and tgname = 'permanent_deletion_fence'
    ) then
      execute format('create trigger permanent_deletion_fence before insert or update or delete on %s
        for each row execute function private.guard_permanent_deletion()', target);
    end if;
  end loop;
end;
$migration$;

commit;
