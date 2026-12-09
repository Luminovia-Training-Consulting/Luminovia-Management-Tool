begin;

-- A portable net-only offer intentionally has no customer gross amount or
-- commission ledger. Keep that mode private to the checked package flow;
-- the form/API creator still determines pricing from its existing authority.
do $migration$
declare
  definition text := pg_get_functiondef('private.create_course_run_job(uuid,jsonb,numeric,uuid)'::regprocedure);
  signature constant text := 'FUNCTION private.create_course_run_job(p_course_run_id uuid, p_payload jsonb, p_platform_percent numeric DEFAULT NULL::numeric, p_client_id uuid DEFAULT NULL::uuid)';
  gross constant text := $anchor$gross boolean:=private.has_permission('finance.gross.read') or
      (private.can_price_owned_course_offers() and p_platform_percent is not null
       and (p_payload?'gross_amount' or p_payload?'gross_total_amount'));$anchor$;
  guard constant text := $anchor$ if p_course_run_id is null or p_client_id is null or p_payload is null or jsonb_typeof(p_payload)<>'object'$anchor$;
begin
  if cardinality(string_to_array(definition,signature)) <> 2
    or cardinality(string_to_array(definition,gross)) <> 2
    or cardinality(string_to_array(definition,guard)) <> 2 then
    raise exception 'Expected the native course-offer pricing and validation guards';
  end if;
  definition := replace(definition,signature,
    'FUNCTION private.create_course_run_job_priced(p_course_run_id uuid, p_payload jsonb, p_platform_percent numeric, p_client_id uuid, p_portable_net boolean)');
  definition := replace(definition,gross,
    $branch$gross boolean:=not p_portable_net and (private.has_permission('finance.gross.read') or
      (private.can_price_owned_course_offers() and p_platform_percent is not null
       and (p_payload?'gross_amount' or p_payload?'gross_total_amount')));$branch$);
  execute replace(definition,guard,$validation$ if p_portable_net is null or (p_portable_net and (
   p_platform_percent is not null or (p_payload ?| array['gross_amount','gross_total_amount','own_lecturers_only'])
   or not coalesce(p_payload ?& array['amount','total_amount'],false)
 )) then raise exception 'Portable net offers require net amounts and no commission' using errcode='22023';end if;
$validation$ || guard);
end;
$migration$;
revoke all on function private.create_course_run_job_priced(uuid,jsonb,numeric,uuid,boolean)
from public,anon,authenticated,service_role;

-- Preserve the published signature and all of the ordinary form's existing
-- commission decisions. The lower helper retains native ownership checks.
create or replace function private.create_course_run_job(
  p_course_run_id uuid,p_payload jsonb,p_platform_percent numeric default null,p_client_id uuid default null
) returns uuid language sql security definer set search_path = '' as $$
  select private.create_course_run_job_priced(p_course_run_id,p_payload,p_platform_percent,p_client_id,false);
$$;

do $migration$
declare
  definition text := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  anchor constant text := $old$    job_id := private.create_course_run_job(
      p_run_id,payload || jsonb_build_object('source_revision',private.course_run_job_defaults(p_run_id)->>'source_revision'),
      platform_percent,p_request_id
    );$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the reviewed linked offer creation path';
  end if;
  execute replace(definition,anchor,$new$    job_id := private.create_course_run_job_priced(
      p_run_id,payload || jsonb_build_object('source_revision',private.course_run_job_defaults(p_run_id)->>'source_revision'),
      platform_percent,p_request_id,not company_only and coalesce(basis = 'net',false)
    );$new$);
end;
$migration$;

commit;
