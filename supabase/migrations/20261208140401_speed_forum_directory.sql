begin;

create index forum_threads_directory_order
  on public.forum_threads(pinned desc, updated_at desc, id);

-- Preserve can_read_forum's staff and archive authority checks, using the
-- rows already in this query and resolving request-level permissions once.
do $migration$
declare
  definition text := pg_get_functiondef('private.forum_threads_list(text,uuid,boolean)'::regprocedure);
  prior_check constant text := $filter$private.can_read_forum(t.id) and (not t.archived or p_include_archived)$filter$;
  scoped_check constant text := $filter$(select private.knowledge_staff()) and (
   not t.archived or (p_include_archived and (
     t.owner_id=(select auth.uid()) or (select private.has_permission('forum.moderate'))
   ))
 )$filter$;
begin
  if cardinality(string_to_array(definition, prior_check)) <> 2 then
    raise exception 'Expected the current forum directory access check';
  end if;
  execute replace(definition, prior_check, scoped_check);
end;
$migration$;

commit;
