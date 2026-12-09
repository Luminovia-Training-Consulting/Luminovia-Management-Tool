begin;

-- Reference resolution uses PostgreSQL's JSON aggregation within the statement.
alter function private.platform_json_resolve(jsonb, jsonb, integer) stable;

commit;
