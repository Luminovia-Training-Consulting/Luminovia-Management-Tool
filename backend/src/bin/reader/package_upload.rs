//! Package reservations use standard LMS access. Learner submissions use
//! premium course access and require current enrolment for uploads.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "upload_scope",
        r#"select c.id,c.organisation_id,c.edition='internal' internal,
 current_setting('request.path',true) route,
 nullif(current_setting('luminovia.upload_version',true),'')::uuid version_id,
 nullif(current_setting('luminovia.upload_client',true),'')::uuid client_id,
 c.staff,c.learner,c.premium
 from private.materials_course c where c.writable and (
 (c.staff and current_setting('request.path',true) in('/rpc/reserve_course_h5p_package','/rpc/reserve_course_scorm_package','/rpc/course_h5p_upload_status','/rpc/course_scorm_upload_status'))
 or (c.premium and c.learner and current_setting('request.path',true) in('/rpc/reserve_course_submission','/rpc/reserve_course_assignment_submission','/rpc/reserve_course_exam_submission','/rpc/course_submission_status')
 and exists(select from private.coursework_actor where id=c.id and status='enrolled')))"#,
    ),
    Projection::new(
        "upload_own",
        r#"select v.id,v.document_id,v.client_id,v.version,v.original_name,v.mime_type,v.size_bytes,v.object_path,v.status,v.sha256,
 d.owner_id=auth.uid() and d.current_version_id=v.id and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id) live,
 d.kind
 from private.upload_scope s join public.document_versions v on v.uploaded_by=auth.uid() and (v.client_id=s.client_id or v.id=s.version_id)
 join public.documents d on d.id=v.document_id"#,
    ),
    Projection::new(
        "upload_packages",
        r#"select x.version_id,x.run_id,x.expected_sha256,x.withdrawn_at from private.upload_scope s
 join private.course_h5p_packages x on x.version_id=s.version_id join private.upload_own v on v.id=x.version_id and v.live and v.kind='h5p_package'
 where s.route in('/rpc/reserve_course_h5p_package','/rpc/course_h5p_upload_status')
 union all select x.version_id,x.run_id,x.expected_sha256,x.withdrawn_at from private.upload_scope s
 join private.course_scorm_packages x on x.version_id=s.version_id join private.upload_own v on v.id=x.version_id and v.live and v.kind='scorm_package'
 where s.route in('/rpc/reserve_course_scorm_package','/rpc/course_scorm_upload_status')"#,
    ),
    Projection::new(
        "upload_package_metadata",
        r#"select d.id,d.owner_id,d.uploaded_by,d.scope,d.kind,d.room_id,d.job_id,d.original_name,d.mime_type,
 d.size_bytes,d.status,d.client_id,d.current_version_id,d.created_at,d.deleted_at,d.message_only,x.expected_sha256
 from private.upload_packages x
 join private.upload_scope s on s.id=x.run_id and s.route in('/rpc/course_h5p_upload_status','/rpc/course_scorm_upload_status')
 join public.documents d on d.current_version_id=x.version_id and d.owner_id=auth.uid() where x.withdrawn_at is null"#,
    ),
    Projection::new(
        "upload_retry",
        r#"select v.id,v.document_id,v.original_name,v.mime_type,v.size_bytes,v.object_path,v.status,
 x.expected_sha256,x.assignment_id,x.assignment_version,x.is_exam
 from private.upload_scope s join private.upload_own v on v.client_id=s.client_id
 left join private.course_submissions x on x.version_id=v.id and x.run_id=s.id and x.withdrawn_at is null
 and v.live and v.version=1 and v.kind='participant_submission'
 where s.route in('/rpc/reserve_course_submission','/rpc/reserve_course_exam_submission','/rpc/reserve_course_assignment_submission')"#,
    ),
    Projection::new(
        "upload_submission_status",
        r#"select d.id,d.owner_id,d.uploaded_by,d.scope,d.kind,d.room_id,d.job_id,d.original_name,d.mime_type,d.size_bytes,d.status,d.current_version_id,d.created_at,d.deleted_at,
 x.assignment_id,x.is_exam,v.sha256
 from private.upload_scope s join private.upload_own v on v.id=s.version_id and v.live and v.version=1 and v.kind='participant_submission'
 join public.documents d on d.id=v.document_id join private.course_submissions x on x.version_id=v.id and x.run_id=s.id and x.withdrawn_at is null
 where s.route='/rpc/course_submission_status'"#,
    ),
    Projection::new(
        "upload_exam_submitted",
        r#"select e.run_id from private.upload_scope s join private.course_exam_results e on e.run_id=s.id
 and e.participant_id=auth.uid() and e.submitted_at is not null where s.route='/rpc/reserve_course_exam_submission'"#,
    ),
    Projection::new(
        "upload_download",
        r#"select v.id version_id,v.original_name name,v.mime_type,v.size_bytes,v.sha256,c.staff or c.client review
 from private.coursework_scope c join private.course_submissions x on x.run_id=c.id and x.withdrawn_at is null
 join public.document_versions v on v.id=x.version_id and v.version=1 and v.status='clean' and v.sha256=x.expected_sha256
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.status='clean' and d.deleted_at is null
 and v.object_path=d.owner_id::text||'/'||d.id::text||'/'||v.id::text
 where current_setting('request.path',true)='/rpc/course_submission_access'
 and v.id=nullif(current_setting('luminovia.upload_version',true),'')::uuid
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (
    x.assignment_id is null or exists(
        select from private.course_assignment_attempts a
        where a.file_version_id=v.id and a.assignment_id=x.assignment_id
        and (
            c.staff or (c.learner and (
                d.owner_id=auth.uid() or exists(
                    select from private.course_assignment_team_members m
                    where m.team_id=a.team_id and m.assignment_id=a.assignment_id and m.user_id=auth.uid()
                )
            ))
        )
    )
 )
 and (not x.is_exam or ((c.staff or d.owner_id=auth.uid()) and exists(select from private.course_exam_results e where e.run_id=c.id and e.submitted_version_id=v.id)))
 and (x.assignment_id is not null or x.is_exam or d.owner_id=auth.uid() or c.manager
 or ((c.teacher or c.client) and exists(select from private.coursework_roster r where r.user_id=d.owner_id)))"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("upload_lock_","exists(select from private.upload_scope where route like '/rpc/reserve%')",&[
 ("installation","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("run","id","public.course_runs","id in(select id from private.upload_scope) and archived_at is null","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.upload_scope) and archived_at is null","select,update(id)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.upload_scope) and enabled and activation","select,update(organisation_id)"),
 ("account","id,email_confirmed_at","auth.users","id=auth.uid()","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id in(select organisation_id from private.upload_scope)","select,update(user_id)"),
 ("members","user_id","private.company_participant_memberships","user_id=auth.uid() and status='active' and organisation_id in(select organisation_id from private.upload_scope)","select,update(user_id)"),
 ("enrolled","user_id","public.course_enrolments","user_id=auth.uid() and status='enrolled' and course_run_id in(select id from private.upload_scope)","select,update(user_id)")
 ])?;
    c.install("upload_new_","exists(select from private.upload_scope s join private.upload_own v on v.id=s.version_id and v.client_id=s.client_id and v.live and v.version=1)",&[
 ("h5p","version_id,run_id,expected_sha256","private.course_h5p_packages","(run_id,version_id) in(select id,version_id from private.upload_scope where route='/rpc/reserve_course_h5p_package') and version_id in(select id from private.upload_own where kind='h5p_package')","insert"),
 ("scorm","version_id,run_id,expected_sha256","private.course_scorm_packages","(run_id,version_id) in(select id,version_id from private.upload_scope where route='/rpc/reserve_course_scorm_package') and version_id in(select id from private.upload_own where kind='scorm_package')","insert"),
 ("submission","version_id,run_id,expected_sha256,is_exam,assignment_id,assignment_version","private.course_submissions","version_id in(select id from private.upload_own where kind='participant_submission') and (run_id,version_id) in(select id,version_id from private.upload_scope where route in('/rpc/reserve_course_submission','/rpc/reserve_course_exam_submission','/rpc/reserve_course_assignment_submission')) and is_exam=(current_setting('request.path',true)='/rpc/reserve_course_exam_submission') and (assignment_id is not null)=(current_setting('request.path',true)='/rpc/reserve_course_assignment_submission') and (assignment_id is null or (assignment_id,assignment_version) in(select id,published_version from private.coursework_definitions))","insert")
 ])?;
    c.install("upload_review_","current_setting('request.path',true)='/rpc/course_submission_access'",&[
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and action='course_submissions.review_accessed' and resource_id in(select version_id from private.upload_download where review)","insert")
 ])
}
