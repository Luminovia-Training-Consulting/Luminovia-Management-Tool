begin;

-- A current administrator may personally accept a visible marketplace offer.
-- This exception does not grant a lecturer role, invoicing or replacement rights.
create function private.marketplace_claim_actor()
returns boolean language sql stable security invoker set search_path = '' as $$
  select private.lecturer_actor() or (
    private.takeover_admin_exempt(auth.uid())
    and private.has_permission('jobs.manage')
    and exists (select 1 from private.installation_identity where edition = 'internal')
  );
$$;
revoke all on function private.marketplace_claim_actor()
  from public, anon, authenticated, service_role;

-- Reuse the composed claim transaction and its own-calendar projection. Keep
-- the company's audience and rejection fences, negotiated pricing, idempotency,
-- profile/actor/job locks and per-session conflict detection in their owners.
do $migration$
declare
  rule record;
  definition text;
begin
  for rule in select * from (values
    ('private.claim_job(uuid,uuid,integer)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.claim_job_before_personal_compensation(uuid,uuid,integer)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.claim_job_before_company_rejection_guard(uuid,uuid,integer)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.claim_job_base(uuid,uuid,integer)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.lecturer_job_quote_before_training_components(uuid,uuid)', 'not private.lecturer_user(p_user_id)',
      'not (private.lecturer_user(p_user_id) or (p_user_id = auth.uid() and private.marketplace_claim_actor()))', 1),
    ('private.job_discovery_quote_authorized(uuid,boolean)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 3),
    ('private.job_discovery_quote_context()', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.job_offers()', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 3),
    ('private.lecturer_calendar_claim_allowed(uuid)', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.assignment_job_titles(uuid[])', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1),
    ('private.assignment_calendar_metadata(uuid[])', 'private.lecturer_actor()',
      'private.marketplace_claim_actor()', 1)
  ) as rules(signature, anchor, replacement, occurrences)
  loop
    definition := pg_catalog.pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(definition, rule.anchor)) <> rule.occurrences + 1 then
      raise exception 'Unexpected marketplace role guard in %', rule.signature;
    end if;
    execute replace(definition, rule.anchor, rule.replacement);
  end loop;
end
$migration$;

commit;
