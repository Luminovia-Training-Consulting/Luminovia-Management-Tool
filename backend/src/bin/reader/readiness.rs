//! Access-filtered course and daily assignment facts. No caller-supplied SQL.
use super::{Projection, commands::Commands};
#[path = "readiness_dao.rs"]
mod dao;
#[path = "readiness_actor.rs"]
mod actor;
#[path = "readiness_allocations.rs"]
mod allocations;
#[path = "readiness_delivery.rs"]
mod delivery;
#[path = "readiness_policies.rs"]
mod policies;
#[path = "readiness_index.rs"]
mod index;
#[path = "readiness_people.rs"]
mod people;
#[path = "readiness_contacts.rs"]
mod contacts;
#[path = "readiness_meeting.rs"]
mod meeting;
#[path = "readiness_files.rs"]
mod files;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("start_actor", actor::start_actor()),
    built_view!("start_allowed", actor::start_allowed()),
    built_view!("start_run_index_v2", index::start_run_index_v2()),
    built_view!("start_run_times", dao::start_run_times()),
    built_view!("start_staff", dao::start_staff()),
    built_view!("start_policies", policies::start_policies()),
    built_view!("start_allocations", allocations::start_allocations()),
    built_view!("start_delivery", delivery::start_delivery()),
    built_view!("start_delivery_slots", crate::training_dao::Scope::Readiness.start_delivery_slots()),
    built_view!("start_settings", dao::start_settings()),
    built_view!("start_tasks", dao::start_tasks()),
    built_view!("start_people", people::start_people()),
    built_view!("start_jobs", dao::start_jobs()),
    built_view!("start_teaching", people::start_teaching()),
    built_view!("start_contacts", contacts::start_contacts()),
    built_view!("start_preparation", dao::start_preparation()),
    built_view!("start_meeting_target", meeting::start_meeting_target()),
    built_view!("start_meeting_times", meeting::start_meeting_times()),
    built_view!("start_meeting_scope", meeting::start_meeting_scope()),
    built_view!("start_job_files", files::start_job_files()),
    built_view!("start_materials", files::start_materials()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("start_lock_","exists(select from private.start_actor) and current_setting('request.path',true) in('/rpc/acknowledge_course_instructions','/rpc/save_readiness_task','/rpc/save_readiness_settings','/rpc/complete_readiness_task','/rpc/mark_course_day_prepared','/rpc/set_course_access_prepared','/rpc/set_course_meeting_link','/rpc/set_course_company_platform')",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id=(select target from private.start_actor) and ((action='course.meeting_link.updated' and resource_id in(select id from private.start_meeting_scope)) or (action in('course.preparation.settings_saved','course.preparation.task_saved','course.preparation.task_completed','course.preparation.instructions_acknowledged') and resource_id in(select id from private.start_allowed)))","insert")
 ])?;
    c.install("start_link_","current_setting('request.path',true) in('/rpc/set_course_meeting_link','/rpc/set_course_company_platform') and exists(select from private.start_meeting_scope)",&[
 ("installation","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select target from private.start_actor) and archived_at is null","select,update(id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("org","id","public.organisations","id in(select organisation_id from private.start_meeting_scope) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.start_meeting_scope) and enabled and activation","select,update(organisation_id)"),
 ("current","course_run_id,url,version,company_platform","private.course_meeting_links","course_run_id in(select id from private.start_meeting_scope) and (not company_platform or (select internal from private.start_actor))","select,insert,update(url,version,company_platform)")
 ])?;
    c.install("start_confirm_","current_setting('request.path',true) in('/rpc/mark_course_day_prepared','/rpc/set_course_access_prepared') and exists(select from private.start_actor a join private.start_allocations x on x.run_id=a.target and x.lecturer_id=a.id)",&[
 ("days","course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at","private.course_prepared_days","lecturer_id=auth.uid() and course_run_id=(select target from private.start_actor) and current_setting('request.path',true)='/rpc/mark_course_day_prepared'","select,insert(course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at),update(schedule_key,prepared_at)"),
 ("access","course_run_id,lecturer_id,access_key,confirmed_at","private.course_access_preparation","lecturer_id=auth.uid() and course_run_id=(select target from private.start_actor) and current_setting('request.path',true)='/rpc/set_course_access_prepared'","select,insert(course_run_id,lecturer_id,access_key,confirmed_at),update(access_key,confirmed_at),delete"),
 ("activity","id,actor_id,action,resource_id,created_at","private.administration_activity","actor_id=auth.uid() and resource_id=(select target from private.start_actor) and action in('course.preparation.day_confirmed','course.preparation.access_confirmed','course.preparation.access_reopened')","insert")
 ])?;
    c.install("start_teach_","current_setting('request.path',true)='/rpc/save_teaching_preparation' and (select internal from private.start_actor)",&[
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and exists(select from public.assignment_sessions s where s.claim_id=job_claims.id and s.lecturer_id=auth.uid() and s.released_at is null)","select,update(id)"),
 ("checks","claim_id,materials_ready,location_ready,contact_ready,version,updated_at","private.teaching_preparation","claim_id in(select id from private.start_teach_claims)","select,insert(claim_id),update(materials_ready,location_ready,contact_ready,version,updated_at)")
 ])?;
    c.install("start_assign_","current_setting('request.path',true)='/rpc/set_course_start_responsibility' and (select internal and manager from private.start_actor)",&[
 ("profiles","id","public.profiles","active and id in(select id from private.start_staff)","select,update(id)"),
 ("run","id","public.course_runs","id=(select target from private.start_actor) and archived_at is null","select,update(id)"),
 ("policy","course_run_id,responsible_user_id,backup_user_id,version,checked_at","private.course_start_policies","course_run_id in(select id from private.start_assign_run)","select,insert(course_run_id,responsible_user_id,backup_user_id,version),update(responsible_user_id,backup_user_id,version,checked_at)")
 ])?;
    c.install("start_task_","current_setting('request.path',true) in('/rpc/acknowledge_course_instructions','/rpc/save_readiness_task','/rpc/save_readiness_settings','/rpc/complete_readiness_task') and exists(select from private.start_actor a join private.start_allowed r on r.id=a.target)",&[
 ("run","id","public.course_runs","id=(select target from private.start_actor)","select,update(id)"),
 ("requests","actor_id,request_id,payload,result","private.course_readiness_requests","actor_id=auth.uid()","select,insert"),
 ("events","course_run_id,actor_id,action,details","private.course_readiness_events","course_run_id=(select target from private.start_actor) and actor_id=auth.uid() and action in('task_saved','settings_saved','task_completed','instructions_acknowledged')","insert")
 ])?;
    c.install("start_ack_","current_setting('request.path',true)='/rpc/acknowledge_course_instructions' and exists(select from private.start_actor a join private.start_allowed r on r.id=a.target join private.start_allocations x on x.run_id=r.id and x.lecturer_id=a.id where a.lecturer)",&[
 ("instructions","course_run_id,instruction_version,instructions","private.course_readiness_settings","course_run_id=(select target from private.start_actor)","select,update(course_run_id)"),
 ("receipts","id,course_run_id,instruction_version,user_id","private.course_instruction_receipts","course_run_id=(select target from private.start_actor) and user_id=auth.uid()","select,insert(course_run_id,instruction_version,user_id)")
 ])?;
    c.install("work_edit_", "current_setting('request.path',true) in ('/rpc/save_work_task','/rpc/escalate_training_issue') and exists(select from private.work_actor)",&[
 ("tasks","*","private.work_tasks","creator_id=auth.uid() or (scope='operations' and exists(select from private.work_actor where staff and (jobs or id=assignee_id)))","select,insert(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload),update(title,description,state,due_at,time_zone,scope,assignee_id,version,updated_at)"),
 ("history","task_id,actor_id,before_state,after_state","private.work_task_history","actor_id=auth.uid() and task_id in(select id from private.work_visible)","insert"),
 ("sources","id","public.messages","deleted_at is null and room_id in(select id from private.reader_task_rooms)","select"),
 ("people","id","public.profiles","active and (id=auth.uid() or exists(select from private.work_actor where staff)) and exists(select from public.user_roles u where u.user_id=profiles.id and u.role in ('admin','owner','management','senior_lecturer','lecturer'))","select"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("notice","user_id,kind,resource_id,created_at,read_at,id","public.notifications","kind='task_assigned' and exists(select from private.work_visible t where t.id=notifications.resource_id and t.assignee_id=notifications.user_id and t.scope='operations')","select,insert(user_id,kind,resource_id),update(created_at,read_at)")
 ])?;
    c.install("training_check_","current_setting('request.path',true) in('/rpc/acknowledge_training_issue','/rpc/escalate_training_issue') and exists(select from private.work_actor where internal and jobs and courses)",&[
 ("run","id","public.course_runs","id=(select target from private.start_actor) and archived_at is null","select,update(id)"),
 ("receipts","run_id,actor_id,issue,fingerprint,acknowledged_at","private.training_control_acknowledgements","actor_id=auth.uid() and run_id in(select id from private.training_check_run)","select,insert,update(fingerprint,acknowledged_at),delete"),
 ("tasks","run_id,issue,fingerprint,task_id","private.training_control_escalations","run_id in(select id from private.training_check_run)","select,insert,update(task_id)")
 ])?;
    c.install("start_done_","current_setting('request.path',true)='/rpc/complete_readiness_task'",&[
 ("tasks","id,course_run_id,version,archived_at,completed_at,completed_by","private.course_readiness_tasks","course_run_id in(select id from private.start_allowed) and (responsible_user_id=auth.uid() or (select manager from private.start_actor))","select,update(completed_at,completed_by,version)")
 ])?;
    c.install("start_edit_","current_setting('request.path',true)='/rpc/save_readiness_task' and (select manager and internal from private.start_actor)",&[
 ("tasks","*","private.course_readiness_tasks","course_run_id=(select target from private.start_actor)","select,insert(course_run_id,title,responsible_user_id,required,due_at),update(title,responsible_user_id,required,due_at,completed_at,completed_by,archived_at,version)"),
 ("people","id","public.profiles","active and (id=auth.uid() or id in(select lecturer_id from private.start_allocations where run_id=(select target from private.start_actor)))","select,update(id)")
 ])?;
    c.install("start_settings_","current_setting('request.path',true)='/rpc/save_readiness_settings' and (select manager and internal from private.start_actor)",&[
 ("row","*","private.course_readiness_settings","course_run_id=(select target from private.start_actor)","select,insert(course_run_id),update(version,materials_required,customer_required,contact_required,agreement_required,instructions_required,instruction_version,instructions,meeting_url,preparation_deadline,updated_at)")
 ])
}

#[test]
fn confirmation_timestamps_are_writable_only_in_writer_installations() {
    for login in [None, Some("fixture_writer")] {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, login)).unwrap();
        let generated = String::from_utf8(output).unwrap();
        for (relation, field) in [
            ("start_confirm_days", "prepared_at"),
            ("start_confirm_access", "confirmed_at"),
        ] {
            let suffix = format!(" on private.{relation} to authenticated;");
            let grant = generated
                .lines()
                .find(|line| line.trim_start().starts_with("grant ") && line.ends_with(&suffix));
            assert_eq!(grant.is_some(), login.is_some(), "{relation}");
            if let Some(grant) = grant {
                for verb in ["insert(", "update("] {
                    let columns = grant.split_once(verb).unwrap().1.split_once(')').unwrap().0;
                    assert!(columns.split(',').any(|name| name == field), "{grant}");
                }
            }
        }
    }
}

#[test]
fn readiness_and_training_only_install_built_projections() {
    for projection in PROJECTIONS.iter().chain(super::training::PROJECTIONS) {
        assert!(
            matches!(projection.source, super::ProjectionRows::Built(_)),
            "{} bypasses the typed projection builder",
            projection.name,
        );
        // Render during the test too, including the optional edition branches.
        assert!(!projection.rows().is_empty());
    }
}
