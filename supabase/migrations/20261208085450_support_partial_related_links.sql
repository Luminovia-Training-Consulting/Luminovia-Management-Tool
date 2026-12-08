begin;

-- Keep the existing request ledger, role checks and ticket lock in charge of
-- link mutations. An explicit opt-in gives omitted and null fields distinct
-- meanings without changing the historical full-replacement payload.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.update_support_ticket(uuid,text,jsonb,integer,uuid)'::regprocedure);
  previous_links constant text := $previous$
 elsif p_action='links' then
  if exists(select 1 from jsonb_object_keys(p_payload) k where k not in ('course_run_id','claim_id','organisation_id')) then raise exception 'Invalid support links' using errcode='22023'; end if;
  perform private.support_validate_links(nullif(p_payload->>'course_run_id','')::uuid,nullif(p_payload->>'claim_id','')::uuid,nullif(p_payload->>'organisation_id','')::uuid);
  update private.support_tickets set course_run_id=nullif(p_payload->>'course_run_id','')::uuid,claim_id=nullif(p_payload->>'claim_id','')::uuid,organisation_id=nullif(p_payload->>'organisation_id','')::uuid where id=ticket.id;
  internal:=true;
$previous$;
  partial_links constant text := $replacement$
 elsif p_action='links' then
  declare
   partial_mode constant boolean := p_payload ? 'partial';
   next_course uuid;
   next_claim uuid;
   next_organisation uuid;
  begin
   if exists(select 1 from jsonb_object_keys(p_payload) k where k not in ('course_run_id','claim_id','organisation_id','partial'))
     or (partial_mode and p_payload->'partial' is distinct from 'true'::jsonb) then
    raise exception 'Invalid support links' using errcode='22023';
   end if;
   if partial_mode and (not (p_payload ?| array['course_run_id','claim_id','organisation_id']) or exists (
    select 1 from jsonb_each(p_payload-'partial') field
    where jsonb_typeof(field.value) not in ('string','null') or field.value = '""'::jsonb
   )) then
    raise exception 'Invalid support links' using errcode='22023';
   end if;
   next_course := case when partial_mode and not (p_payload ? 'course_run_id')
    then ticket.course_run_id else nullif(p_payload->>'course_run_id','')::uuid end;
   next_claim := case when partial_mode and not (p_payload ? 'claim_id')
    then ticket.claim_id else nullif(p_payload->>'claim_id','')::uuid end;
   next_organisation := case when partial_mode and not (p_payload ? 'organisation_id')
    then ticket.organisation_id else nullif(p_payload->>'organisation_id','')::uuid end;
   -- Check existing links being removed or replaced, including legacy callers
   -- whose omitted fields would otherwise clear an unreadable association.
   perform private.support_validate_links(
    case when next_course is distinct from ticket.course_run_id then ticket.course_run_id end,
    case when next_claim is distinct from ticket.claim_id then ticket.claim_id end,
    case when next_organisation is distinct from ticket.organisation_id then ticket.organisation_id end
   );
   perform private.support_validate_links(
    nullif(p_payload->>'course_run_id','')::uuid,
    nullif(p_payload->>'claim_id','')::uuid,
    nullif(p_payload->>'organisation_id','')::uuid
   );
   update private.support_tickets set
    course_run_id=next_course,claim_id=next_claim,organisation_id=next_organisation where id=ticket.id;
  end;
  internal:=true;
$replacement$;
begin
  if cardinality(string_to_array(definition,previous_links)) <> 2 then
    raise exception 'Expected one support link update in the locked ticket workflow';
  end if;
  execute replace(definition,previous_links,partial_links);
end;
$migration$;

commit;
