begin;

-- Use the existing light-blue swatch only for accounts with no saved choices.
-- Keep the private getter identity, execute grants and saved rows unchanged.
create or replace function private.get_my_calendar_color_preferences()
returns jsonb
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  preferences private.calendar_color_preferences%rowtype;
begin
  if not private.actor_active() then
    raise exception 'Active account required' using errcode = '42501';
  end if;
  select * into preferences
  from private.calendar_color_preferences
  where user_id = auth.uid();
  if not found then
    return jsonb_build_object(
      'personal_event_color', '#DCE9F8',
      'assignment_event_color', '#DCE9F8',
      'customer_event_color', '#DCE9F8',
      'version', 0
    );
  end if;
  return jsonb_build_object(
    'personal_event_color', preferences.personal_event_color,
    'assignment_event_color', preferences.assignment_event_color,
    'customer_event_color', preferences.customer_event_color,
    'version', preferences.version
  );
end;
$$;

commit;
