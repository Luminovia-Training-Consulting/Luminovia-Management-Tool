//! Run, registration and publication scope. A participant may withdraw only
//! their own enrolment. Changing its state must not invalidate chat cleanup.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "enrol_context",
        r#"select r.id,r.organisation_id,o.name,a.edition,a.writable,a.person,a.staff as manager,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id) client,
 exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id
 and c.lecturer_id=auth.uid() and c.status='confirmed'
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and (a.edition='internal' or exists(select from private.academy_course_instructors x
 where x.course_id=r.id and x.claim_id=c.id and x.instructor_id=auth.uid() and x.released_at is null))) teacher,
 exists(select from public.user_roles u join private.company_participant_memberships m on m.user_id=u.user_id
 where u.user_id=auth.uid() and u.role='participant' and m.status='active' and m.organisation_id=r.organisation_id) participant,
 exists(select from auth.users u where u.id=auth.uid() and u.email_confirmed_at is not null) confirmed,
 e.status as own_status,
 (a.premium and (a.edition<>'internal' or exists(select from private.company_premium_settings p
 where p.organisation_id=r.organisation_id and p.enabled and p.activation))) premium
 from private.paths_course_access a join public.course_runs r on r.id=a.course
 left join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 left join public.course_enrolments e on e.course_run_id=r.id and e.user_id=auth.uid()
 cross join private.reader_installation i
 where r.archived_at is null and ((o.id is not null and (i.edition<>'internal' or i.enabled))
 or (r.organisation_id is null and a.edition='internal' and current_setting('request.path',true)='/rpc/course_timeline'))"#,
    ),
    Projection::new(
        "enrol_course",
        r#"select c.*,c.manager or c.teacher as staff,
 c.participant and (c.own_status in ('enrolled','completed')) is true as learner
 from private.enrol_context c where c.manager or c.client or c.teacher or c.participant"#,
    ),
    Projection::new(
        "enrol_people",
        r#"select p.id,p.display_name,p.luminovia_user_id from private.enrol_course c
 join private.company_participant_memberships m on m.organisation_id=c.organisation_id and m.status='active'
 join public.profiles p on p.id=m.user_id and p.active where (c.manager or c.client or p.id=auth.uid())
 and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')"#,
    ),
    Projection::new(
        "enrol_roster",
        r#"select e.user_id,p.display_name,e.status,e.updated_at from private.enrol_course c
 join public.course_enrolments e on e.course_run_id=c.id join public.profiles p on p.id=e.user_id
 where c.manager or (c.client and p.id in(select id from private.enrol_people))"#,
    ),
    Projection::new(
        "enrol_slots",
        r#"select s.starts_at,s.ends_at from private.enrol_course c join public.course_sessions s on s.course_run_id=c.id
 where c.manager or c.client or (c.learner and c.confirmed)"#,
    ),
    Projection::new(
        "enrol_target",
        r#"select c.id,c.person,c.organisation_id from private.enrol_course c join private.enrol_people p on p.id=c.person
 where c.writable and ((current_setting('request.path',true)='/rpc/manage_course_enrolment' and (c.manager or c.client))
 or (current_setting('request.path',true)='/rpc/cancel_own_course_enrolment' and c.confirmed and c.person=auth.uid()))"#,
    ),
    Projection::new(
        "enrol_claims",
        r#"select c.id from private.enrol_target t join public.jobs j on j.course_run_id=t.id
 join public.job_claims c on c.job_id=j.id and c.lecturer_id=t.person and c.status='confirmed'"#,
    ),
    Projection::new(
        "enrol_premium",
        r#"select * from private.enrol_course where premium and (staff or client or learner)"#,
    ),
    Projection::new(
        "enrol_welcome",
        r#"select w.version,w.description,w.objectives,w.joining_instructions,w.heading,w.welcome_message,w.schedule_information,
 w.contact_instructions,w.protect_instructions,w.attachment_ids,w.published_at
 from private.course_welcome_revisions w join private.enrol_premium c on c.id=w.course_run_id"#,
    ),
    Projection::new(
        "enrol_welcome_files",
        r#"select x.id,x.audience,c.staff,c.learner from private.course_resources x
 join private.enrol_premium c on c.id=x.run_id join public.document_versions v on v.id=x.version_id
 join public.documents d on d.id=v.document_id
 where x.removed_at is null and x.category='material' and x.audience in ('all','participants')
 and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$' and d.deleted_at is null
 and not exists(select from private.company_invoice_intakes a where a.document_id=d.id and a.status='pending')
 and not exists(select from private.support_attachments a where a.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices a where a.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes a where a.document_id=d.id)
 and (c.edition='internal' or (not exists(select from private.course_exam_documents a join public.document_versions dv on dv.id=a.version_id where dv.document_id=d.id)
 and not exists(select from private.academy_course_material_intake a join public.document_versions dv on dv.id=a.version_id
 where dv.document_id=d.id and a.purpose in ('student_exam','exam_staff','attendance_evidence'))))
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in(d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)"#,
    ),
    Projection::new(
        "enrol_resource_fences",
        r#"select x.id from private.course_resources x join private.enrol_premium c on c.id=x.run_id
 join public.course_runs r on r.id=c.id where exists(select from private.deletion_operations op where op.status<>'completed'
 and op.target_id in(x.created_by,x.run_id,x.version_id,x.id,r.organisation_id,r.template_id))"#,
    ),
    Projection::new(
        "enrol_jobs",
        r#"select j.id,j.title from public.jobs j join private.enrol_premium c on c.id=j.course_run_id
 join private.reader_visible_jobs v on v.id=j.id where c.edition='internal'"#,
    ),
    Projection::new(
        "enrol_instructors",
        r#"select distinct p.id,p.display_name from private.enrol_jobs j join public.job_claims a on a.job_id=j.id
 join public.profiles p on p.id=a.lecturer_id where a.status='confirmed' and p.active"#,
    ),
    Projection::new(
        "enrol_rooms",
        r#"select r.id,r.title from public.chat_rooms r join public.jobs j on j.id=r.job_id
 join private.enrol_premium c on c.id=j.course_run_id join private.reader_task_rooms a on a.id=r.id
 where c.edition='internal' and r.kind='lecturer_course'"#,
    ),
    Projection::new(
        "enrol_events",
        r#"select a.id,a.created_at,a.action::text,a.details->'created' as created,a.details->'milestone' as milestone
 from public.audit_events a join private.enrol_course c on c.id=a.resource_id and c.staff
 where a.action in ('course.run.saved','course.run.duplicated','course.visibility.changed','course.class.changed',
 'course.series.pattern_changed','academy.course.schedule_updated','academy.course.published','academy.course.capacity_updated')
 union all
 select e.id,e.created_at,e.event_type::text,null,null from private.enrol_course c join public.jobs j on j.course_run_id=c.id
 join public.job_claims a on a.job_id=j.id join public.claim_events e on e.claim_id=a.id
 where c.edition='internal' and c.manager and c.jobs and e.event_type in ('confirmed','cancelled')
 union all
 select e.id,e.created_at,e.action::text,null,null from private.enrol_course c join private.academy_course_instructors i on i.course_id=c.id
 join public.audit_events e on e.resource_id=i.claim_id where c.edition<>'internal' and c.manager and e.action in ('academy.instructor.assigned','academy.instructor.released')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("enrol_lock_","exists(select from private.enrol_target)",&[
 ("course","id","public.course_runs","id in(select id from private.enrol_target)","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.enrol_target)","select,update(id)"),
 ("profile","id","public.profiles","id in(select person from private.enrol_target)","select,update(id)"),
 ("member","user_id","private.company_participant_memberships","(user_id,organisation_id) in(select person,organisation_id from private.enrol_target) and status='active'","select,update(user_id)")
 ])?;
    c.install("enrol_write_","exists(select from private.enrol_target)",&[
 ("registration","course_run_id,user_id,status,enrolled_by,updated_at,course_content_version,course_completion_policy_version","public.course_enrolments","(course_run_id,user_id) in(select id,person from private.enrol_target)","select,insert(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version),update(status,updated_at,course_content_version)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.enrolment.changed' and resource_id in(select id from private.enrol_target)","insert"),
 ("rooms","id,owner_id","public.chat_rooms","kind='participant_course' and course_run_id in(select id from private.enrol_target)","select,update(id)"),
 ("members","room_id,user_id,joined_at,removed_at","public.chat_members","room_id in(select id from private.enrol_write_rooms) and user_id in(select person from private.enrol_target)","select,insert(room_id,user_id),update(joined_at,removed_at)"),
 ("origins","room_id,user_id,manual,assignment,unknown","private.participant_chat_origins","room_id in(select id from private.enrol_write_rooms) and user_id in(select person from private.enrol_target)","select,insert,update(manual,assignment,unknown)")
 ])?;
    c.install("enrol_publish_","current_setting('request.path',true)='/rpc/publish_course_welcome_content' and exists(select from private.enrol_premium where writable and (staff or client))",&[
 ("course","id","public.course_runs","id in(select id from private.enrol_premium)","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.enrol_premium)","select,update(id)"),
 ("settings","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.enrol_premium) and enabled and activation","select,update(organisation_id)"),
 ("welcome","course_run_id,version,description,objectives,joining_instructions,heading,welcome_message,schedule_information,contact_instructions,protect_instructions,attachment_ids,published_by","private.course_welcome_revisions","course_run_id in(select id from private.enrol_premium) and published_by=auth.uid()","insert")
 ])
}
