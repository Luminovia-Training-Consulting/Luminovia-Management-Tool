import { quoteSql as q } from "./database.mjs";

/** Seed a pre-existing agreement proposal before exercising its current review and settlement routes. */
export const legacyAssignmentDraft = (sql, { claim, requester, reason, changes }) =>
  sql(`with source as (
    select private.assignment_change_source(${q(claim)}) as original
  )
  insert into private.assignment_change_requests (
    claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash
  )
  select ${q(claim)},${q(requester)},(original->>'lecturer_id')::uuid,${q(reason)},original,
    private.assignment_change_normalize(original,${q(JSON.stringify(changes))}::jsonb),md5(original::text)
  from source returning id`);
