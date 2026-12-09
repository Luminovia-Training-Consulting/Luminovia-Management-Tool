begin;

-- Keep the original key for the first copy. Additional identical uploads
-- use the original manifest position, even though database locks are still
-- acquired in version-ID order. Filename and SHA are the scanner's metadata.
create function private.course_json_upload_key(
  p_request_id uuid,p_audience text,p_name text,p_mime text,p_sha256 text,p_position bigint
) returns uuid language sql immutable security invoker set search_path = '' as $$
  with key_digest as (
    select extensions.digest(convert_to(case when p_position is null then 'course-json-material-v1'
        else 'course-json-material-v2' end,'UTF8')
      || decode('00','hex') || convert_to(p_request_id::text,'UTF8')
      || decode('00','hex') || convert_to(p_audience,'UTF8')
      || decode('00','hex') || convert_to(p_name,'UTF8')
      || decode('00','hex') || convert_to(p_mime,'UTF8')
      || decode('00','hex') || convert_to(p_sha256,'UTF8')
      || case when p_position is null then ''::bytea
        else decode('00','hex') || convert_to(p_position::text,'UTF8') end,'sha256') bytes
  )
  select (substr(encode(bytes,'hex'),1,12) || '8' || substr(encode(bytes,'hex'),14,3)
    || to_hex(((get_byte(bytes,8) >> 4) & 3) | 8) || substr(encode(bytes,'hex'),18,15))::uuid
  from key_digest;
$$;
revoke all on function private.course_json_upload_key(uuid,text,text,text,text,bigint)
  from public,anon,authenticated,service_role;

create or replace function private.course_json_upload_key(
  p_request_id uuid,p_audience text,p_name text,p_mime text,p_sha256 text
) returns uuid language sql immutable strict security invoker set search_path = '' as $$
  select private.course_json_upload_key(p_request_id,p_audience,p_name,p_mime,p_sha256,null::bigint);
$$;

-- Preserve the existing upload, deletion, ownership and capacity gates.
-- For a v2 attachment both the document and exact clean version must match
-- the same reviewed request and position, just as both matched the v1 key.
do $migration$
declare
  definition text := pg_get_functiondef('private.import_course_json(uuid,uuid,jsonb,boolean)'::regprocedure);
  declaration constant text := '  material jsonb;';
  original_order constant text := $old$  for material in select item from jsonb_array_elements(materials) item order by item->>'version_id'$old$;
  original_key constant text := $old$      upload_key := private.course_json_upload_key(p_request_id,material->>'audience',
        file_version.original_name,file_version.mime_type,file_version.sha256);$old$;
begin
  if cardinality(string_to_array(definition,declaration)) <> 2
    or cardinality(string_to_array(definition,original_order)) <> 2
    or cardinality(string_to_array(definition,original_key)) <> 2 then
    raise exception 'Expected the existing portable file order and staging authority';
  end if;
  definition := replace(definition,declaration,declaration || E'\n  material_position bigint;');
  definition := replace(definition,original_order,$order$
  for material, material_position in
    select item,position from jsonb_array_elements(materials) with ordinality as part(item,position)
    order by item->>'version_id',position$order$);
  execute replace(definition,original_key,original_key || $key$
      if file_version.client_id <> upload_key then
        upload_key := private.course_json_upload_key(p_request_id,material->>'audience',
          file_version.original_name,file_version.mime_type,file_version.sha256,material_position);
      end if;$key$);
end;
$migration$;

commit;
