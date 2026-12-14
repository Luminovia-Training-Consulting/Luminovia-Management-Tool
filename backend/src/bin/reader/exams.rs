//! Course membership, paper ownership and result visibility are independent.
//! These projections expose no document contents, paths or storage credentials.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "timed_keys",
        r#"select a.id,a.operational,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.timed_user',true),'')::uuid person,
 nullif(current_setting('luminovia.timed_run',true),'')::uuid run_key,
 nullif(current_setting('luminovia.timed_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.timed_paper',true),'')::uuid paper_key
 from private.reader_identity a where a.operational or a.participant"#,
    ),
    Projection::new(
        "timed_scope",
        r#"select c.id,c.organisation_id,c.manager,c.teacher,c.client,c.learner,c.edition='internal' internal,
 c.writable,k.route,k.person,k.version_key,k.paper_key
 from private.learning_file_context c join private.timed_keys k on k.run_key=c.id
 where c.premium and (c.teacher or c.manager or c.client or c.learner)
 and k.route in ('/rpc/course_exam_state','/rpc/set_course_exam_extra_time','/rpc/save_course_exam_schedule',
 '/rpc/save_course_exam_grades','/rpc/import_course_exam_grades','/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf')"#,
    ),
    Projection::new(
        "timed_writer",
        r#"select * from private.timed_scope c where c.writable and
 ((c.route='/rpc/set_course_exam_extra_time' and c.manager)
 or (c.route in ('/rpc/save_course_exam_grades','/rpc/import_course_exam_grades') and (c.manager or c.teacher))
 or (c.route in ('/rpc/save_course_exam_schedule','/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf') and (c.manager or c.teacher or c.client)))"#,
    ),
    Projection::new(
        "timed_results",
        r#"select r.run_id,c.title course,c.organisation_id,t.title,r.score,t.pass_percent,t.published_at
 from private.timed_keys k join private.course_exam_results r on r.participant_id=k.person
 join private.learning_file_context c on c.id=r.run_id and c.premium
 join private.course_timed_exams t on t.run_id=r.run_id and t.published_at is not null
 join private.course_exam_settings s on s.run_id=r.run_id and s.required
 join public.course_enrolments e on e.course_run_id=r.run_id and e.user_id=r.participant_id and e.status in ('enrolled','completed')
 where k.route='/rpc/published_course_exam_results' and r.score is not null and
 (c.manager or c.teacher or (c.learner and r.participant_id=k.id)
 or (c.client and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active'
 where p.id=r.participant_id and p.active)))"#,
    ),
    Projection::new(
        "timed_schedule_facts",
        r#"select t.title,t.visible_from,t.starts_at,t.ends_at,t.pass_percent,t.version,
 coalesce(s.required,false) required,t.published_at is not null published,c.manager,c.teacher,c.client,c.learner,c.writable,r.submitted_at,
 exists(select from public.course_enrolments e where e.course_run_id=c.id and e.user_id=auth.uid() and e.status='enrolled') enrolled,
 coalesce((select x.extra_minutes from private.course_exam_time_revisions x
 where x.run_id=c.id and x.participant_id=auth.uid() order by x.revision desc limit 1),0)::integer own_extra
 from private.timed_scope c join private.course_timed_exams t on t.run_id=c.id
 left join private.course_exam_settings s on s.run_id=c.id
 left join private.course_exam_results r on r.run_id=c.id and r.participant_id=auth.uid()"#,
    ),
    Projection::new(
        "timed_allowance_facts",
        r#"select a.extra_minutes from private.timed_scope c
 join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join lateral (select x.extra_minutes from private.course_exam_time_revisions x
 where x.run_id=c.id and x.participant_id=e.user_id order by x.revision desc limit 1) a on true
 where (c.teacher or c.manager) and c.route in
 ('/rpc/course_exam_state','/rpc/save_course_exam_grades','/rpc/import_course_exam_grades')"#,
    ),
    Projection::new(
        "timed_roster",
        r#"select e.user_id participant_id,p.display_name name,e.status='enrolled' enrolled,r.submitted_at,r.score,
 case when c.manager or c.teacher then r.submitted_version_id end version_id,
 case when c.manager or c.teacher then v.original_name end file_name,
 case when c.manager or c.teacher then active.eligible end eligible,
 coalesce(a.extra_minutes,0) extra_minutes,coalesce(a.revision,0) revision
 from private.timed_scope c join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id
 join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id
 left join private.course_exam_results r on r.run_id=c.id and r.participant_id=e.user_id
 left join public.document_versions v on v.id=r.submitted_version_id
 left join lateral (select x.revision,x.extra_minutes from private.course_exam_time_revisions x
 where x.run_id=c.id and x.participant_id=e.user_id and c.manager and e.status='enrolled' order by x.revision desc limit 1) a on true
 cross join lateral (select p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active') eligible) active
 where c.manager or c.teacher or (c.client and t.published_at is not null and r.score is not null and active.eligible)"#,
    ),
    Projection::new(
        "timed_student_paper",
        r#"select x.id from private.timed_scope c
 join private.course_exam_documents x on x.run_id=c.id and x.audience='students' and x.removed_at is null
 join public.document_versions v on v.id=x.version_id and v.status='clean' and v.sha256 is not null
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 where c.learner and c.route='/rpc/course_exam_state' and not exists(select from private.learning_file_fences f where f.id=d.id)
 and not exists(select from public.document_versions next_version join private.course_exam_documents later
 on later.version_id=next_version.id and later.run_id=c.id and later.audience='students'
 where next_version.document_id=d.id and next_version.version>v.version)"#,
    ),
    Projection::new(
        "timed_draft",
        r#"select v.id version_id,v.original_name name,v.created_at
 from private.timed_scope c join private.course_submissions s on s.run_id=c.id and s.is_exam and s.withdrawn_at is null
 join public.document_versions v on v.id=s.version_id and v.uploaded_by=auth.uid() and v.status='clean' and v.sha256=s.expected_sha256
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.owner_id=auth.uid() and d.status='clean' and d.deleted_at is null
 where c.learner and c.route='/rpc/course_exam_state' and not exists(select from private.learning_file_fences f where f.id=d.id)
 and exists(select from private.timed_student_paper)"#,
    ),
    Projection::new(
        "timed_days",
        r#"select r.time_zone,s.starts_at,s.ends_at from private.timed_writer c
 join public.course_runs r on r.id=c.id join public.course_sessions s on s.course_run_id=r.id where c.route='/rpc/save_course_exam_schedule'"#,
    ),
    Projection::new(
        "timed_schedule_evidence",
        r#"select c.id from private.timed_writer c where c.route='/rpc/save_course_exam_schedule'
 and (exists(select from private.course_exam_results r where r.run_id=c.id)
 or exists(select from private.course_submissions s where s.run_id=c.id and s.is_exam and s.withdrawn_at is null))"#,
    ),
    Projection::new(
        "timed_preparation",
        r#"select r.id,s.required,
 exists(select from private.course_text_exam_versions t where t.run_id=r.id) written,
 exists(select from private.course_timed_exams t where t.run_id=r.id) timed,
 exists(select from private.course_exam_documents x join public.document_versions v on v.id=x.version_id
 join public.documents d on d.id=v.document_id where x.run_id=r.id and x.removed_at is null and x.audience='students'
 and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf' and d.deleted_at is null
 and not exists(select from public.document_versions successor join private.course_exam_documents later
 on later.version_id=successor.id and later.run_id=r.id and later.audience='students'
 where successor.document_id=v.document_id and successor.version>v.version)) paper
 from private.timed_keys k join public.course_runs r on r.id=k.run_key and r.archived_at is null
 left join private.course_exam_settings s on s.run_id=r.id
 where k.route='/rpc/confirm_course_without_exam' and k.operational and exists(select from private.reader_installation where edition='internal')
 and exists(select from public.course_sessions t where t.course_run_id=r.id and t.ends_at>now())
 and (exists(select from private.reader_grants where permission='courses.manage')
 or (exists(select from public.jobs j join public.job_claims c on c.job_id=j.id and c.lecturer_id=k.id and c.status='confirmed'
 join public.assignment_sessions a on a.claim_id=c.id and a.released_at is null where j.course_run_id=r.id and j.status<>'archived')
 and (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 or (exists(select from private.reader_roles where role='admin') and exists(select from private.reader_grants where permission='jobs.manage')))))"#,
    ),
    Projection::new(
        "timed_owned_pdf",
        r#"select x.version_id from private.timed_writer c join private.course_exam_documents x
 on x.id=c.paper_key and x.run_id=c.id and x.removed_at is null and x.created_by=auth.uid()
 join public.document_versions v on v.id=x.version_id join public.documents d on d.id=v.document_id and d.owner_id=auth.uid()
 where not c.internal and c.route='/rpc/remove_course_exam_pdf' and (c.manager or c.teacher
 or (x.audience='students' and c.client and not exists(select from private.reader_roles where role in ('management','lecturer','senior_lecturer'))))"#,
    ),
    // The installer appends the optional website attachment registry exclusion.
    Projection::new(
        "timed_exam_source",
        r#"select coalesce(s.required,false) required,coalesce(s.allow_untimed_papers,false) untimed,
 exists(select from private.course_timed_exams t where t.run_id=c.id) scheduled,
 v.sha256 ~ '^[0-9a-f]{64}$' and nullif(btrim(v.scanner_version),'') is not null scanned,
 exists(select from private.support_attachments x where x.document_id=d.id)
 or exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
 or exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id) registered,
 exists(select from private.course_resources r join public.document_versions u on u.id=r.version_id
 where u.document_id=d.id and r.removed_at is null) resource,
 exists(select from private.academy_course_material_intake x where x.version_id=v.id and (x.run_id<>c.id or x.purpose in ('exam_staff','attendance_evidence'))) other_intake,
 exists(select from private.course_exam_documents x join public.document_versions u on u.id=x.version_id
 where u.document_id=d.id and x.run_id<>c.id) other_exam,
 exists(select from private.academy_course_material_intake x where x.version_id=v.id and x.run_id=c.id and x.purpose='exam_staff') key_intake,
 exists(select from private.academy_course_material_intake x join public.document_versions u on u.id=x.version_id
 where u.document_id=d.id and (x.purpose<>'exam_staff' or x.run_id<>c.id))
 or exists(select from private.course_exam_documents x join public.document_versions u on u.id=x.version_id
 where u.document_id=d.id and x.audience<>'exam_staff') key_conflict,
 exists(select from private.course_exam_documents x join public.document_versions u on u.id=x.version_id
 where u.document_id=d.id and x.audience<>'students') student_conflict
 from private.timed_writer c join public.document_versions v on v.id=c.version_key
 join public.documents d on d.id=v.document_id left join private.course_exam_settings s on s.run_id=c.id
 where c.route='/rpc/share_course_exam_pdf' and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf'
 and d.deleted_at is null and d.kind='material' and not exists(select from private.learning_file_fences f where f.id=d.id)
 and ((d.scope='personal' and d.owner_id=auth.uid() and (c.internal or (d.uploaded_by=auth.uid() and v.uploaded_by=auth.uid())))
 or (c.internal and d.scope in ('job_before','job_after') and exists(select from public.jobs j where j.id=d.job_id and j.course_run_id=c.id)))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("timed_lock_","exists(select from private.timed_writer) or exists(select from private.timed_preparation)",&[
 ("install","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select id from private.timed_writer) and archived_at is null","select,update(id)"),
 ("org","id","public.organisations","id=(select organisation_id from private.timed_writer) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.timed_writer) and enabled and activation","select,update(organisation_id)"),
 ("auth","id","auth.users","id=auth.uid()","select,update(id)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.timed_writer)","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events",r#"actor_id=auth.uid() and exists(select from private.timed_keys k where
 (resource_id=k.run_key and ((k.route='/rpc/confirm_course_without_exam' and action='course.no_exam_confirmed')
 or (k.route='/rpc/save_course_exam_schedule' and action='course_exam.schedule_saved')
 or (k.route='/rpc/set_course_exam_extra_time' and action='course_exam.time_allowance_revised')
 or (k.route in ('/rpc/save_course_exam_grades','/rpc/import_course_exam_grades') and action='course_exam.grades_saved')
 or (k.route='/rpc/save_course_exam_grades' and action='course_exam.grades_published')))
 or (resource_id=k.paper_key and ((k.route='/rpc/share_course_exam_pdf' and action='course.exam_pdf_shared')
 or (k.route='/rpc/remove_course_exam_pdf' and action='course.exam_pdf_removed'))))"#,"insert")
 ])?;
    c.install(
        "timed_without_",
        "exists(select from private.timed_preparation)",
        &[
            (
                "run",
                "id",
                "public.course_runs",
                "id=(select id from private.timed_preparation) and archived_at is null",
                "select,update(id)",
            ),
            (
                "settings",
                "run_id,version,required,without_exam_version,updated_by,updated_at",
                "private.course_exam_settings",
                "run_id=(select id from private.timed_preparation)",
                "select,insert(run_id),update(version,without_exam_version,updated_by,updated_at)",
            ),
        ],
    )?;
    c.install("timed_schedule_","exists(select from private.timed_writer where route='/rpc/save_course_exam_schedule')",&[
 ("exam","run_id,title,visible_from,starts_at,ends_at,pass_percent,version","private.course_timed_exams","run_id=(select id from private.timed_writer)","select,insert(run_id,title,visible_from,starts_at,ends_at,pass_percent),update(title,visible_from,starts_at,ends_at,pass_percent,version)"),
 ("settings","run_id,required,version,updated_by,updated_at,allow_untimed_papers","private.course_exam_settings","run_id=(select id from private.timed_writer)","select,insert(run_id,required,version,updated_by),update(required,version,updated_by,updated_at,allow_untimed_papers)")
 ])?;
    c.install("timed_extra_","exists(select from private.timed_writer where route='/rpc/set_course_exam_extra_time' and manager)",&[
 ("enrolment","user_id","public.course_enrolments","course_run_id=(select id from private.timed_writer) and user_id=(select person from private.timed_writer) and status='enrolled'","select,update(user_id)"),
 ("exam","run_id,starts_at,published_at","private.course_timed_exams","run_id=(select id from private.timed_writer) and exists(select from private.timed_schedule_facts where required)","select,update(run_id)"),
 ("allowances","run_id,participant_id,revision,extra_minutes","private.course_exam_time_revisions","run_id=(select id from private.timed_writer) and participant_id=(select person from private.timed_writer)","select,insert")
 ])?;
    c.install("timed_import_","exists(select from private.timed_writer where route='/rpc/import_course_exam_grades' and (teacher or manager))",&[
 ("profiles","id","public.profiles","id in(select participant_id from private.timed_roster) and active","select,update(id)"),
 ("roles","user_id","public.user_roles","user_id in(select participant_id from private.timed_roster) and role='participant'","select,update(user_id)"),
 ("members","user_id","private.company_participant_memberships","user_id in(select participant_id from private.timed_roster) and organisation_id=(select organisation_id from private.timed_writer) and status='active'","select,update(user_id)"),
 ("enrolments","user_id","public.course_enrolments","course_run_id=(select id from private.timed_writer) and status in ('enrolled','completed')","select,update(user_id)")
 ])?;
    c.install("timed_grade_","exists(select from private.timed_writer where route in ('/rpc/import_course_exam_grades','/rpc/save_course_exam_grades') and (teacher or manager))",&[
 ("results","run_id,participant_id,score","private.course_exam_results","run_id=(select id from private.timed_writer) and participant_id in(select participant_id from private.timed_roster)","select,insert,update(score)"),
 ("exam","run_id,version,published_at","private.course_timed_exams","run_id=(select id from private.timed_writer)","select,update(version,published_at)")
 ])?;
    c.install("timed_pdf_","exists(select from private.timed_writer where route in ('/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf'))",&[
 ("document","id","public.documents","owner_id=auth.uid() and id in (select v.document_id from public.document_versions v join private.timed_writer c on c.version_key=v.id)","select,update(id)"),
 ("version","id","public.document_versions","id=(select version_key from private.timed_writer) and document_id in (select id from private.timed_pdf_document)","select,update(id)"),
 ("links","id,run_id,version_id,audience,created_by,removed_at","private.course_exam_documents",r#"exists(select from private.timed_writer c where c.id=course_exam_documents.run_id
 and ((c.route='/rpc/share_course_exam_pdf' and c.version_key=course_exam_documents.version_id)
 or (c.route='/rpc/remove_course_exam_pdf' and c.paper_key=course_exam_documents.id and (c.internal or course_exam_documents.created_by=auth.uid()))))"#,
 "select,insert(run_id,version_id,audience,created_by),update(removed_at)")
 ])
}
