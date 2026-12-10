begin;

-- Named assignment details use the same effective recorded split as the
-- commission report. The accepted customer gross stays fixed, and the latest
-- financial amendment can supersede the original platform share.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)'::regprocedure
  );
  projection constant text := 'revenue.gross_total_amount as gross,revenue.platform_total_amount as platform';
  ledger constant text := $anchor$    left join private.claim_revenue_ledger revenue on can_gross and revenue.claim_id = n.claim_id
      and revenue.currency = n.currency$anchor$;
begin
  if cardinality(string_to_array(definition, projection)) <> 2
    or cardinality(string_to_array(definition, ledger)) <> 2 then
    raise exception 'Unexpected lecturer assignment finance projection';
  end if;

  definition := replace(definition, projection, $replacement$revenue.gross_total_amount as gross,
      coalesce(amended.platform_total_amount,revenue.platform_total_amount) as platform$replacement$);
  execute replace(definition, ledger, ledger || $replacement$
    left join lateral (
      select financial.platform_total_amount from private.assignment_financial_amendments financial
      join private.assignment_amendments amendment on amendment.id = financial.amendment_id
      where financial.claim_id = revenue.claim_id and financial.currency = revenue.currency
      order by amendment.version desc limit 1
    ) amended on true$replacement$);
end
$migration$;

commit;
