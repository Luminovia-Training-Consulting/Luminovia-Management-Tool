begin;

-- The full and browser workspace readers now use the same explicit projection
-- chain. These ungranted private overloads have no remaining callers.
drop function private.course_workspace_before_premium(uuid),
  private.course_workspace_before_personal_register(uuid),
  private.standard_course_workspace(uuid,jsonb);

commit;
