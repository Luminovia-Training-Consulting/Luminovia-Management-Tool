//! Updatable views for locked offer transitions. Grant run duplication
//! separately so courses.manage never confers authority over the job board.
use super::commands::Commands;
use std::io::{self, Write};
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    const COURSES: &str =
        "exists(select from private.reader_grants where permission='courses.manage')";
    const MANAGE: &str = "(select manager from private.market_actor) and current_setting('request.path',true) in ('/rpc/manage_job_offer','/rpc/set_job_status','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change','/rpc/course_catalogue_json_apply','/rpc/save_course_run')";
    c.install("lifecycle_",MANAGE,&[
 ("offer","id,status,lifecycle_version,course_run_id,title,description,customer_name,delivery_type,location,time_zone,amount,currency,rate_unit,total_amount,terms,terms_version,requires_contract,claim_deadline,created_by,capacity,capacity_basis,company_internal","public.jobs","true","select,update(status,lifecycle_version,title,description,customer_name,delivery_type,location,time_zone,terms,terms_version,claim_deadline)"),
 ("slots","id,job_id,course_session_id,starts_at,ends_at","public.job_sessions","true","select,insert(job_id,course_session_id,starts_at,ends_at),delete"),
 ("subjects","job_id,topic_id","public.job_requirements","true","select,insert,delete"),
 ("company","id,name","public.organisations","archived_at is null","select,update(id)"),
 ("runs","id,organisation_id,template_id,time_zone,delivery_type","public.course_runs","true","select,update(organisation_id,template_id,time_zone,delivery_type)"),
 ("templates","id,owner_organisation_id","public.course_templates","archived_at is null","select,update(id)"),
 ("defaults","organisation_id,contact_id","private.company_dispatch_settings","contact_id is not null","select"),
 ("claims","id,job_id,status,lecturer_id","public.job_claims","true","select"),
 ("emergency","source_claim_id","private.emergency_assignment_days","true","select"),
 ("notices","user_id,kind,resource_id,created_at,read_at","public.notifications","kind='job_reopened' and exists(select from private.lifecycle_claims c where c.job_id=notifications.resource_id and c.lecturer_id=notifications.user_id and c.status='cancelled')","select,insert,update(created_at,read_at)"),
 ("events","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('job.status.published','job.status.draft','job.status.archived','job.lifecycle.edit','job.lifecycle.edit_metadata','job.lifecycle.draft','job.lifecycle.published','job.lifecycle.archived','job.lifecycle.reopen','job.lifecycle.duplicate','job.company_assigned')","insert"),
 ])?;
    c.install("lifecycle_",&format!("{MANAGE} and ({COURSES})"),&[
 ("course_slots","id,course_run_id,starts_at,ends_at","public.course_sessions","true","select,insert(course_run_id,starts_at,ends_at),update(id),delete"),
 ("new_offer","id,status,course_run_id,title,description,customer_name,delivery_type,location,time_zone,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,capacity,capacity_basis,company_internal","public.jobs","status='draft' and created_by=auth.uid()","select(id),insert"),
 ("prices","job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,training_components,training_creation_preset,platform_share_per_teaching_day,platform_share_fixed_total","private.job_commission_offers","exists(select from private.reader_grants where permission='finance.gross.read')","select,insert"),
 ])?;
    c.install("duplicate_", &format!("({COURSES}) and current_setting('request.path',true) in ('/rpc/duplicate_course_run','/rpc/manage_job_offer')"),&[
 ("source","id,template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,own_lecturers_only","public.course_runs","true","select,update(id)"),
 ("target","id,template_id,organisation_id,time_zone,delivery_type,venue,published,teaching_language,own_lecturers_only","public.course_runs","not published","select(id),insert"),
 ("times","course_run_id,starts_at,ends_at","public.course_sessions","true","select,insert"),
 ("events","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.run.duplicated'","insert"),
 ])
}
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (trigger, func) in [
        ("job_lifecycle_revision", "bump_job_lifecycle_version"),
        ("bump_job_terms", "bump_terms_version"),
    ] {
        let shape = format!("CREATE TRIGGER {trigger} BEFORE UPDATE ON public.jobs FOR EACH ROW");
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.jobs'::regclass
 and t.tgname='{trigger}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust lifecycle v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {trigger} before update on public.jobs for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.offer_revision',true) is distinct from 'rust-v1')
 execute function private.{func}();
comment on trigger {trigger} on public.jobs is 'Luminovia Rust lifecycle v1';"#
        )?;
    }
    Ok(())
}
