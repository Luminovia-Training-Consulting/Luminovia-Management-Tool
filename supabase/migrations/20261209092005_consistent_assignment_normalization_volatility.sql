begin;

-- Normalization validates JSON and compares proposed sessions to the statement timestamp.
alter function private.assignment_change_normalize(jsonb, jsonb) stable;

commit;
