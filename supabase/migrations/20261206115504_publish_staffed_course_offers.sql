begin;

-- Keep the existing job lock, version, idempotency, dates and audit event.
-- Publishing a staffed course draft changes visibility only.
do $migration$
declare
  definition text := pg_get_functiondef('private.manage_job_offer(uuid,text,integer,uuid,jsonb)'::regprocedure);
  declaration constant text := 'deadline timestamptz;reason text';
  confirmed_guard constant text := $sql$if p_action<>'reopen' and exists(select 1 from public.job_claims where job_id=j.id and status='confirmed')$sql$;
  history_guard constant text := $sql$elsif p_action in('edit','draft','published') and exists(select 1 from public.job_claims where job_id=j.id)$sql$;
  status_write constant text := $sql$set status=case when p_action='reopen' then 'published' else p_action end$sql$;
  preview_marker constant text := 'into result';
begin
  if cardinality(string_to_array(definition, declaration)) <> 2
    or cardinality(string_to_array(definition, confirmed_guard)) <> 2
    or cardinality(string_to_array(definition, history_guard)) <> 2
    or cardinality(string_to_array(definition, status_write)) <> 2 then
    raise exception 'Unexpected job publication transaction';
  end if;
  definition := replace(definition, declaration,
    'deadline timestamptz;staffed_course_count integer := 0;staffed_company uuid;reason text');
  definition := replace(definition, confirmed_guard, $sql$
    if p_action = 'published' and j.status = 'draft' and j.course_run_id is not null then
      select count(*) into staffed_course_count from public.job_claims claim
      where claim.job_id = j.id and claim.status = 'confirmed';
      if staffed_course_count > 0 then
        select run.organisation_id into staffed_company from public.course_runs run
        where run.id = j.course_run_id and run.archived_at is null;
        if not found or not private.has_permission('courses.manage') then
          raise insufficient_privilege;
        end if;
        -- Existing publication triggers skip some transitions with retained
        -- claims, so apply the first-publication checks here as well.
        if not private.company_course_offer_content_ready(j.course_run_id, j.id, j.description) then
          raise exception 'company_offer_content_required' using errcode = '22023';
        end if;
        if j.company_internal then
          perform 1 from public.organisations where id = staffed_company and archived_at is null for share;
          if not found or not exists (select 1 from private.active_company_lecturers(staffed_company)) then
            raise exception 'course_offer_roster_required' using errcode = '22023';
          end if;
        end if;
      end if;
    end if;
    if staffed_course_count = 0 and p_action<>'reopen'
      and exists(select 1 from public.job_claims where job_id=j.id and status='confirmed')
  $sql$);
  definition := replace(definition, history_guard, $sql$
    elsif staffed_course_count = 0 and p_action in('edit','draft','published')
      and exists(select 1 from public.job_claims where job_id=j.id)
  $sql$);
  execute replace(definition, status_write, $sql$
    set status=case
      when p_action='published' and staffed_course_count >= j.capacity then 'filled'
      when p_action='reopen' then 'published'
      else p_action
    end
  $sql$);

  definition := pg_get_functiondef('private.course_offer_publication_preview(uuid)'::regprocedure);
  if cardinality(string_to_array(definition, preview_marker)) <> 2 then
    raise exception 'Unexpected course offer publication preview';
  end if;
  execute replace(definition, preview_marker, $sql$
    || case when (select count(*) from public.job_claims claim
      where claim.job_id = job.id and claim.status = 'confirmed') >= job.capacity
      then '{"fully_staffed":true}'::jsonb else '{}'::jsonb end
    into result
  $sql$);
end;
$migration$;

commit;
