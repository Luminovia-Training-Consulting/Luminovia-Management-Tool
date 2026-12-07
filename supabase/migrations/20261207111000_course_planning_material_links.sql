begin;

-- A material share is scoped to one course run and one immutable file
-- version. Only its per-course catalogue metadata leaves with it. Incoming
-- attendance evidence and learner acknowledgements remain deletion blockers.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.deletion_scope(text,uuid)'::regprocedure);
  anchor constant text := '  for dependency in select * from private.deletion_course_owned_relations() loop';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the current internal course deletion registry';
  end if;
  execute replace(definition,anchor,$scope$
  scope := private.deletion_add_scope(scope, 'private.course_resources',
    format('x.run_id=%L::uuid and x.category=''material''', p_id));
  scope := private.deletion_add_scope(scope, 'private.course_material_metadata_revisions',
    format('x.resource_id in (select id from private.course_resources where run_id=%L::uuid and category=''material'')', p_id));
$scope$ || anchor);
end;
$migration$;

create trigger permanent_deletion_fence before insert or update or delete on private.course_material_metadata_revisions
for each row execute function private.guard_permanent_deletion();

commit;
