begin;

-- Files includes the owner's pending and failed uploads. One live-name index
-- covers that list and the clean subset used by unified search.
create index documents_live_filename_trgm
  on public.documents using gin (lower(original_name) extensions.gin_trgm_ops)
  where deleted_at is null;

-- A partial expression index does not provide table-wide filename statistics.
-- Give the planner real selectivity estimates so common terms can keep using
-- the chronological cursor without sorting a large set of candidates.
create statistics public.documents_filename_stats on (lower(original_name)) from public.documents;
analyze public.documents;

create or replace function private.document_discovery(
  p_search text default '', p_tag text default '', p_folder text default null,
  p_owner uuid default null, p_kind text default '', p_job uuid default null,
  p_before_at timestamptz default null, p_before_id uuid default null, p_limit integer default 40
)
returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  literal_pattern text;
  result jsonb;
begin
  if not private.actor_active() then
    raise exception 'Active account required' using errcode = '42501';
  end if;
  if p_search is null or length(p_search) > 160 or p_tag is null or length(p_tag) > 60
    or (p_folder is not null and length(p_folder) > 80)
    or p_kind is null or p_kind not in ('', 'material', 'chat', 'cv', 'certificate', 'contract', 'invoice', 'avatar')
    or p_limit is null or p_limit not between 1 and 100 or ((p_before_at is null) <> (p_before_id is null))
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid document filter or cursor' using errcode = '22023';
  end if;

  -- The filename and search text use the database's default deterministic
  -- collation for lower(), just as before. LIKE matches the folded text
  -- literally once percent, underscore and the escape character are quoted.
  if p_search <> '' then
    literal_pattern := '%' || replace(replace(replace(lower(p_search), '!', '!!'), '%', '!%'), '_', '!_') || '%';
  end if;

  -- Plan each page with its actual filter values, so a pooled session can use
  -- the cursor index for browsing and the trigram index for a selective search.
  -- The query text is constant. Bind every request value through USING.
  execute $page$
    with page as materialized (
      select d.*, coalesce(o.tags, '{}'::text[]) as personal_tags,
        coalesce(o.folder, '') as personal_folder, coalesce(o.version, 0) as personal_version
      from public.documents d
      left join private.document_organisation o on o.document_id = d.id and o.user_id = auth.uid()
      where d.deleted_at is null and private.can_access_document(d.id)
        and ($1 is null or lower(d.original_name) like $1 escape '!')
        and ($2 = '' or exists (select 1 from unnest(o.tags) tag where lower(tag) = lower($2)))
        and ($3 is null or ($3 = '' and (o.document_id is null or o.folder = ''))
          or ($3 <> '' and lower(o.folder) = lower($3)))
        and ($4 is null or d.owner_id = $4) and ($5 = '' or d.kind = $5)
        and ($6 is null or d.job_id = $6)
        and ($7 is null or (d.created_at, d.id) < ($7, $8))
      order by d.created_at desc, d.id desc
      limit $9 + 1
    ), visible as (
      select * from page order by created_at desc, id desc limit $9
    ), page_state as (
      select count(*) > $9 as has_more from page
    )
    select jsonb_build_object(
      'items', coalesce((select jsonb_agg(to_jsonb(v) order by v.created_at desc, v.id desc) from visible v), '[]'::jsonb),
      'has_more', page_state.has_more,
      'next_cursor', case when page_state.has_more then (
        select jsonb_build_object('at', v.created_at, 'id', v.id)
        from visible v order by v.created_at, v.id limit 1
      ) end
    ) from page_state
  $page$ into result using literal_pattern, p_tag, p_folder, p_owner, p_kind, p_job, p_before_at, p_before_id, p_limit;
  return result;
end;
$$;

-- Drop the clean-only index just before commit to keep the stronger lock brief.
drop index public.documents_search_live_name_trgm;

commit;
