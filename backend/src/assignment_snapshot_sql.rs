//! All statement bytes participate in the writer guard. The read can see the
//! effective validation URL, never meeting IDs, access codes, notes or venues.
pub(crate) const CHECK: &str =
    "select position_id::text,session_id::text,starts_at::text,ends_at::text,
 base_mode::text,slot_mode::text,base_platform::text,slot_platform::text,meeting_url::text,
 base_venue,slot_venue,company_platform,base_keys,slot_keys
 from private.assignment_snapshot_facts limit 50001";
pub(crate) const SAVE: &str = "insert into private.assignment_snapshot_write(claim_id,sessions)
 values($1::text::uuid,$2::text::jsonb)";

// Keep protected values on the storage side of one blind insert. Rust has
// already chosen *disjoint* columns for each fragment and ordered the slots.
// Only this exact INSERT can read the protected view. No RETURNING clause.
pub(crate) const COPY: &str = "with slots as materialized (
 select e.n,e.item->'slot' slot,s.position_id,
 s.base-array(select jsonb_array_elements_text(e.item->'omit_base')) base,
 s.delta-array(select jsonb_array_elements_text(e.item->'omit_delta')) delta
 from jsonb_array_elements($2::text::jsonb) with ordinality e(item,n)
 left join private.assignment_snapshot_sealed s
 on s.position_id=(e.item->>'position')::uuid and s.session_id=(e.item->'slot'->>'id')::uuid
 and s.claim_id=$1::text::uuid)
 insert into private.assignment_snapshot_write(claim_id,sessions)
 select $1::text::uuid,to_jsonb(array(
 select jsonb_set(slot,'{config}',(slot->'config')||base||coalesce(delta,'{}'::jsonb))
 from slots order by n))
 where not exists(select from slots where position_id is null)";
