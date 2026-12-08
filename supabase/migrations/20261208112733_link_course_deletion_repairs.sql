begin;

create index support_tickets_course_deletion_link
  on private.support_tickets (course_run_id,id)
  where course_run_id is not null;

-- A reviewed website enquiry may return to triage when its course was used
-- only for planning. Its submitted payload, customer and history stay intact.
create function private.enquiry_course_link_editable(p_run_id uuid, p_company_id uuid)
returns boolean language sql stable set search_path = '' as $$
  select exists (
    select from public.course_runs run
    where run.id=p_run_id and run.organisation_id=p_company_id and not run.published
      and not exists (
        select from public.course_sessions session
        where session.course_run_id=run.id and session.starts_at<=statement_timestamp()
      )
      and not exists (
        select from public.course_enrolments enrolment where enrolment.course_run_id=run.id
      )
      and not exists (
        select from public.jobs job where job.course_run_id=run.id and (
          job.status not in ('draft','archived')
          or exists(select from public.job_claims claim where claim.job_id=job.id)
        )
      )
  );
$$;

-- Supply destinations only to staff who can open the independent record.
-- Keep the scope/hash stored in the plan separate from these live affordances.
create function private.course_deletion_repair_links(p_run_id uuid)
returns jsonb language sql stable set search_path = '' as $$
  with tickets as (
    select id from private.support_tickets
    where course_run_id=p_run_id and private.has_permission('support.manage')
    order by id limit 5
  ), enquiry as (
    select id from private.website_enquiries
    where course_run_id=p_run_id and private.has_permission('organisations.manage')
  )
  select case when exists(select from tickets) or exists(select from enquiry) then
    jsonb_build_object('course_reference_links',jsonb_build_object(
      'support_ticket_ids',(select coalesce(jsonb_agg(id order by id),'[]'::jsonb) from tickets),
      'enquiry_id',(select id from enquiry)))
    else '{}'::jsonb end;
$$;

revoke all on function private.enquiry_course_link_editable(uuid,uuid),
  private.course_deletion_repair_links(uuid) from public,anon,authenticated,service_role;

do $migration$
declare
  definition text;
  patch record;
  active_signature text;
begin
  for patch in select * from (values
    ('private.deletion_preview(text,uuid)',
     $old$private.contact_reassignment_preview(p_id,snapshot->'contact_reassignment') else '{}'::jsonb end;$old$,
     $new$private.contact_reassignment_preview(p_id,snapshot->'contact_reassignment')
       when p_kind='course_run' and jsonb_array_length(snapshot->'blockers')>0
         then private.course_deletion_repair_links(p_id)
       else '{}'::jsonb end;$new$),
    ('private.enquiry_detail(uuid)',
     $old$'version',enquiry.version,$old$,
     $new$'can_unlink_course',case when private.has_permission('courses.manage') then
     enquiry.status='converted' and private.enquiry_course_link_editable(enquiry.course_run_id,enquiry.organisation_id)
     else false end,
  'version',enquiry.version,$new$),
    ('private.manage_enquiry(uuid,text,jsonb,integer,uuid)',
     $old$'create_customer','convert','note')$old$,
     $new$'create_customer','convert','note','unlink_course')$new$),
    ('private.manage_enquiry(uuid,text,jsonb,integer,uuid)',
     $old$if p_action='convert' and not private.has_permission('courses.manage')$old$,
     $new$if p_action in ('convert','unlink_course') and not private.has_permission('courses.manage')$new$),
    ('private.manage_enquiry(uuid,text,jsonb,integer,uuid)',
     $old$ elsif p_action='convert' then$old$,
     $new$ elsif p_action='unlink_course' then
  reason:=trim(coalesce(p_payload->>'reason',''));
  if p_payload-array['run_id','reason']<>'{}'::jsonb
    or jsonb_typeof(p_payload->'run_id') is distinct from 'string'
    or length(reason) not between 1 and 4000 then
    raise exception 'Reviewed course link and reason required' using errcode='22023';
  end if;
  target:=(p_payload->>'run_id')::uuid;
  if enquiry.status<>'converted' or enquiry.course_run_id is distinct from target then
    raise exception 'Enquiry course changed; reload' using errcode='PT409';
  end if;
  -- Match the job-before-course order of linked course edits. Recheck after
  -- waiting so course publication, allocations and enrolment cannot be stale.
  perform 1 from public.jobs where course_run_id=target order by id for share;
  perform 1 from public.course_runs where id=target for update;
  if not private.has_permission('courses.manage') or not private.has_permission('organisations.manage') then
    raise insufficient_privilege;
  end if;
  if not private.enquiry_course_link_editable(target,enquiry.organisation_id) then
    raise exception 'The course can no longer be detached' using errcode='PT409';
  end if;
  update private.website_enquiries set course_run_id=null,status='reviewing' where id=enquiry.id;
 elsif p_action='convert' then$new$)
  ) as changes(signature,before_code,after_code) loop
    if patch.signature is distinct from active_signature then
      if active_signature is not null then execute definition; end if;
      definition:=pg_catalog.pg_get_functiondef(patch.signature::regprocedure);
      active_signature:=patch.signature;
    end if;
    if cardinality(string_to_array(definition,patch.before_code)) <> 2 then
      raise exception 'Expected the reviewed course link in %', patch.signature;
    end if;
    definition:=replace(definition,patch.before_code,patch.after_code);
  end loop;
  execute definition;
end;
$migration$;

commit;
