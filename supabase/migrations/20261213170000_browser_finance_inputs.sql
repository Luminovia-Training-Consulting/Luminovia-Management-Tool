begin;

-- Browser views need authorised monthly inputs. Skip open offers and requests
-- entirely. Keep repayments/receipts independent of the assignment window.
-- A priced fee subtotal excludes claims without gross revenue, matching
-- sum(gross - cost) even when several claims share one internal course.
do $migration$
declare
  definition text := pg_get_functiondef('private.finance_forecast(date,date,text,numeric)'::regprocedure);
  change record;
begin
  for change in select * from (values
    ($old$DECLARE result jsonb;$old$,
     $new$DECLARE browser boolean := p_projection in ('browser_confirmed','browser_payments'); result jsonb;$new$),
    ($old$p_projection NOT IN ('full', 'confirmed')$old$,
     $new$p_projection NOT IN ('full', 'confirmed', 'browser_confirmed', 'browser_payments')
     OR (browser AND p_pipeline_probability <> 0)$new$),
    ($old$sum(gross - cost) AS margin,$old$,
     $new$sum(case when browser then cost else gross - cost end)
        filter (where gross is not null) AS margin,$new$),
    ($old$WHERE p_projection = 'full' AND p.voided_at IS NULL$old$,
     $new$WHERE p_projection in ('full','browser_payments') AND p.voided_at IS NULL$new$),
    ($old$'accepted_margin_known', CASE WHEN can_gross THEN coalesce(a.margin, 0) END,$old$,
     $new$'accepted_margin_known', CASE WHEN can_gross AND NOT browser THEN coalesce(a.margin, 0) END,$new$),
    ($old$) ORDER BY calendar.month, currencies.currency$old$,
     $new$) || case when browser then jsonb_build_object('priced_lecturer_cost',
       case when can_gross then coalesce(a.margin, 0) end) else '{}'::jsonb end
       ORDER BY calendar.month, currencies.currency$new$)
  ) as changes(previous,replacement)
  loop
    if cardinality(string_to_array(definition,change.previous)) <> 2 then
      raise exception 'Unexpected finance forecast definition near %',change.previous;
    end if;
    definition := replace(definition,change.previous,change.replacement);
  end loop;
  execute definition;
end;
$migration$;

commit;
