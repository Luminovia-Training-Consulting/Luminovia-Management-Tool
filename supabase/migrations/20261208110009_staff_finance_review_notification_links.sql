begin;

-- Finance staff can also teach. Resolve these receipts in the staff workspace
-- while keeping the existing current authority and actionable-state checks.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.notification_target(text,uuid)'::regprocedure);
  anchor constant text := $old$if p_kind = 'invoice_received_for_review' then
    return jsonb_build_object('href',
      case when private.invoice_submission_notice_visible(p_resource) then '/finance' end,
      'title', '');
  end if;$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected one staff invoice notification destination';
  end if;
  execute replace(definition, anchor, $new$if p_kind = 'invoice_received_for_review' then
    return jsonb_build_object('href', case when private.invoice_submission_notice_visible(p_resource)
      then '/admin/finance?reviewInvoice=' || p_resource end, 'title', '');
  elsif p_kind = 'invoice_review_requested' then
    return jsonb_build_object('href', case when private.invoice_review_receipt_available(p_kind, p_resource)
      then '/admin/finance?reviewRequest=' || p_resource end, 'title', '');
  end if;$new$);
end;
$migration$;

commit;
