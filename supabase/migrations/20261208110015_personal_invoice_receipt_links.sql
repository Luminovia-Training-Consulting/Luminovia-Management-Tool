begin;

-- Status and payment receipts belong to the invoice owner. Keep staff review
-- and the delivery worker on their separate authority checks.
do $migration$
declare
  target constant regprocedure := 'private.notification_target_before_premium_participant(text,uuid)'::regprocedure;
  definition text := pg_catalog.pg_get_functiondef(target);
  old_scope constant text := 'where id=p_resource and private.can_read_invoice(id)';
  old_path constant text := $old$when found then '/finance' else null end$old$;
begin
  if cardinality(string_to_array(definition, old_scope)) <> 2
    or cardinality(string_to_array(definition, old_path)) <> 2 then
    raise exception 'Expected one personal invoice receipt destination';
  end if;
  definition := replace(definition, old_scope,
    'where id=p_resource and user_id=auth.uid() and private.can_read_invoice(id)');
  execute replace(definition, old_path,
    $new$when found then '/finance?invoice=' || p_resource else null end$new$);
end;
$migration$;

commit;
