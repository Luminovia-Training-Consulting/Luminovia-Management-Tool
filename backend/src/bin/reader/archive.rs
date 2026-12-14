//! Scope locks and writes to the reviewed set of at most 50 courses.
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("archive_write_","current_setting('request.path',true) in ('/rpc/archive_course_runs','/rpc/set_course_visibility') and exists(select from private.reader_grants where permission='courses.manage')",&[
 ("offers","id,course_run_id,status","public.jobs","course_run_id=any(nullif(current_setting('luminovia.archive_ids',true),'')::uuid[])","select,update(id)"),
 ("runs","id,organisation_id,published,archived_at","public.course_runs","id=any(nullif(current_setting('luminovia.archive_ids',true),'')::uuid[])","select,update(published,archived_at)"),
 ("company","id","public.organisations","archived_at is null and id in(select organisation_id from private.archive_write_runs)","select,update(id)"),
 ("slots","course_run_id","public.course_sessions","course_run_id in(select id from private.archive_write_runs)","select"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.visibility.changed' and resource_id in(select id from private.archive_write_runs)","insert")
 ])
}
