//! Access-filtered course and daily assignment facts. No caller-supplied SQL.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "start_actor",
        r#"select p.id,p.display_name,p.time_zone,
 exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) lecturer,
 i.edition='internal' internal,nullif(current_setting('luminovia.start_run',true),'')::uuid target
 from public.profiles p join private.reader_identity a on a.id=p.id and a.operational cross join private.reader_installation i"#,
    ),
    Projection::new(
        "start_allowed",
        r#"select r.id,r.organisation_id,r.archived_at,r.time_zone,r.delivery_type,r.venue,r.template_id,r.published
 from public.course_runs r cross join private.start_actor a where a.internal and (a.manager or (a.lecturer and exists(
 select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id and c.lecturer_id=a.id and c.status='confirmed')))"#,
    ),
    Projection::new(
        "start_run_index_v2",
        r#"select r.id,r.organisation_id,r.time_zone,r.delivery_type,t.title,case when vis.id is not null then o.name end organisation_name,
 vis.id is not null customer,own.id is null company_only,r.published or publication.visible is not null offered,
 s.preparation_deadline
 from public.course_runs r cross join private.start_actor a
 join public.course_templates t on t.id=r.template_id
 left join private.start_allowed own on own.id=r.id
 left join lateral (select 1 as visible from public.jobs j where not r.published and j.course_run_id=r.id
 and j.status in ('published','filled') limit 1) publication on true
 left join private.reader_customer_runs vis on vis.id=r.id
 left join public.organisations o on o.id=r.organisation_id
 left join private.course_readiness_settings s on s.course_run_id=r.id
 where r.archived_at is null and a.internal and (own.id is not null or
 (current_setting('request.path',true)='/rpc/course_readiness' and r.id=a.target and vis.id is not null
 and exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
 and (r.published or publication.visible is not null)))"#,
    ),
    Projection::new(
        "start_run_times",
        "select s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s join private.start_run_index_v2 r on r.id=s.course_run_id",
    ),
    Projection::new(
        "start_staff",
        "select p.id,p.display_name name from public.profiles p where p.active and (select manager and internal from private.start_actor) and exists(select from public.user_roles u join public.role_permissions x using(role) where u.user_id=p.id and x.permission='courses.manage')",
    ),
    Projection::new(
        "start_policies",
        r#"select s.course_run_id,person.display_name responsible,backup.display_name backup,s.version,
 case when a.manager then person.id end responsible_id,case when a.manager then backup.id end backup_id
 from private.course_start_policies s join private.start_allowed r on r.id=s.course_run_id cross join private.start_actor a
 left join public.profiles person on person.id=s.responsible_user_id and person.active and exists(select from public.user_roles u join public.role_permissions x using(role) where u.user_id=person.id and x.permission='courses.manage')
 left join public.profiles backup on backup.id=s.backup_user_id and backup.active and exists(select from public.user_roles u join public.role_permissions x using(role) where u.user_id=backup.id and x.permission='courses.manage')"#,
    ),
    Projection::new(
        "start_allocations",
        r#"select j.course_run_id run_id,c.lecturer_id,s.id,s.starts_at,s.ends_at,r.time_zone
 from public.jobs j join public.job_claims c on c.job_id=j.id join public.assignment_sessions s on s.claim_id=c.id
 join public.profiles p on p.id=c.lecturer_id and p.active join public.course_runs r on r.id=j.course_run_id cross join private.start_actor a
 where a.internal and (r.id in(select id from private.start_allowed) or (r.id=a.target and c.lecturer_id=a.id and current_setting('request.path',true) in('/rpc/mark_course_day_prepared','/rpc/set_course_access_prepared')))
 and j.status<>'archived' and c.status='confirmed' and s.released_at is null
 and (exists(select from public.user_roles u where u.user_id=p.id and u.role in('lecturer','senior_lecturer'))
 or (exists(select from public.user_roles u where u.user_id=p.id and u.role='admin')
 and exists(select from public.user_roles u join public.role_permissions x using(role) where u.user_id=p.id and x.permission='jobs.manage')))"#,
    ),
    Projection::new(
        "start_delivery",
        r#"select r.id run_id,r.time_zone,r.delivery_type,r.venue,s.meeting_url,l.url,l.company_platform,d.defaults,d.overrides_enabled
 from public.course_runs r left join private.course_readiness_settings s on s.course_run_id=r.id
 left join private.course_meeting_links l on l.course_run_id=r.id left join private.training_course_delivery d on d.course_run_id=r.id
 where r.archived_at is null and (r.id in(select id from private.start_run_index_v2) or (current_setting('request.path',true)='/rpc/set_course_access_prepared' and exists(select from private.start_allocations x where x.run_id=r.id and x.lecturer_id=auth.uid())))"#,
    ),
    Projection::new(
        "start_delivery_slots",
        "select d.run_id,s.id,o.config from private.start_delivery d join public.course_sessions s on s.course_run_id=d.run_id left join private.training_session_delivery o on o.course_session_id=s.id where d.defaults is not null",
    ),
    Projection::new(
        "start_settings",
        "select s.course_run_id,s.version,s.materials_required,s.customer_required,s.contact_required,s.agreement_required,s.instructions_required,s.instructions,s.instruction_version,s.meeting_url,s.preparation_deadline,s.confirmed_schedule,s.confirmed_staffing from private.course_readiness_settings s join private.readiness_runs r on r.id=s.course_run_id",
    ),
    Projection::new(
        "start_tasks",
        r#"select t.course_run_id,t.id,t.title,t.required,t.responsible_user_id,p.display_name responsible_name,t.due_at,t.completed_at,t.version,t.created_at
 from private.course_readiness_tasks t join private.readiness_runs r on r.id=t.course_run_id join public.profiles p on p.id=t.responsible_user_id where t.archived_at is null"#,
    ),
    Projection::new(
        "start_people",
        r#"select x.run_id,p.id,p.display_name,
 h.id is not null acknowledged,
 m.lecturer_id is not null has_file,case when p.id=auth.uid() or a.manager then o.revision end revision,
 case when p.id=auth.uid() or a.manager then v.id end file_id,case when p.id=auth.uid() or a.manager then v.original_name end file_name
 from (select distinct run_id,lecturer_id from private.training_allocations) x join public.profiles p on p.id=x.lecturer_id
 cross join private.start_actor a left join private.course_readiness_settings s on s.course_run_id=x.run_id
 left join private.course_instruction_receipts h on h.course_run_id=x.run_id and h.user_id=p.id
 and h.instruction_version=coalesce(s.instruction_version,1)
 left join private.course_teaching_outlines o on o.course_run_id=x.run_id and o.lecturer_id=p.id
 left join private.training_outlines m on m.run_id=x.run_id and m.lecturer_id=p.id
 left join public.document_versions v on v.id=o.version_id and m.lecturer_id is not null"#,
    ),
    Projection::new(
        "start_jobs",
        "select j.course_run_id,j.id,j.title,j.created_at from public.jobs j join private.reader_visible_jobs v on v.id=j.id join private.readiness_runs r on r.id=j.course_run_id",
    ),
    Projection::new(
        "start_teaching",
        r#"select s.id,s.starts_at,s.ends_at,c.id claim_id,j.id job_id,j.title,j.time_zone,j.delivery_type,r.id course_run_id,
 case when vis.id is not null then j.customer_name else '' end customer_name,
 case when vis.id is not null then j.location else '' end location,vis.id is not null customer,
 p.materials_ready,p.location_ready,p.contact_ready,p.version,coalesce(l.enabled,false) and o.id is not null materials,
 coalesce(b.activation and b.enabled,false) premium
 from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id join public.jobs j on j.id=c.job_id
 join private.reader_visible_jobs access on access.id=j.id cross join private.start_actor a
 left join private.reader_customer_jobs vis on vis.id=j.id
 left join public.course_runs r on r.id=j.course_run_id and r.archived_at is null
 left join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 left join private.platform_lms_settings l on l.singleton
 left join private.company_premium_settings b on b.organisation_id=o.id
 left join private.teaching_preparation p on p.claim_id=c.id
 where a.internal and a.lecturer and s.lecturer_id=a.id and c.lecturer_id=a.id and c.status='confirmed' and s.released_at is null"#,
    ),
    Projection::new(
        "start_contacts",
        r#"select r.id run_id,c.id,c.name,c.email,c.phone,w.contact_id own_id,d.organisation_id configured,d.contact_id default_id
 from public.course_runs r join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join public.organisation_contacts c on c.organisation_id=o.id and c.archived_at is null
 left join private.course_workspace_settings w on w.run_id=r.id left join private.company_dispatch_settings d on d.organisation_id=o.id
 where r.id in(select id from private.start_run_index_v2) or r.id in(select course_run_id from private.start_teaching where customer)"#,
    ),
    Projection::new(
        "start_preparation",
        "select run_id,done from private.course_preparation_items where run_id in(select course_run_id from private.start_teaching)",
    ),
    Projection::new(
        "start_meeting_target",
        r#"select r.id,r.organisation_id,a.internal
 from public.course_runs r join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 cross join private.start_actor a cross join private.reader_installation i
 where r.archived_at is null and r.delivery_type='online' and r.id=a.target
 and r.id in(select id from private.reader_customer_runs)
 and (a.manager or r.organisation_id in(select organisation_id from private.reader_lms_clients)
 or (a.lecturer and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id and c.lecturer_id=a.id and c.status='confirmed'
 and (a.internal or exists(select from private.academy_course_instructors x where x.course_id=r.id and x.claim_id=c.id and x.instructor_id=a.id and x.released_at is null)))))
 and ((a.internal and i.enabled and exists(select from private.company_premium_settings s where s.organisation_id=o.id and s.enabled and s.activation))
 or (not a.internal and i.starts_at<=statement_timestamp() and statement_timestamp()<i.expires_at and i.installed_release=i.licensed_release and i.modules='["lms"]'::jsonb))
 and current_setting('request.path',true) in('/rpc/set_course_meeting_link','/rpc/set_course_company_platform')"#,
    ),
    Projection::new(
        "start_meeting_times",
        "select s.course_run_id,s.ends_at from public.course_sessions s join private.start_meeting_target t on t.id=s.course_run_id",
    ),
    Projection::new(
        "start_meeting_scope",
        r#"select t.id,t.organisation_id,t.internal from private.start_meeting_target t
 cross join lateral (select current_setting('luminovia.meeting_last_end',true) as observed) pin
 where case when pin.observed='unscheduled' then
 not exists(select from public.course_sessions s where s.course_run_id=t.id)
 else exists(select from public.course_sessions s where s.course_run_id=t.id and s.ends_at::text=pin.observed)
 and not exists(select from public.course_sessions s where s.course_run_id=t.id
 and s.ends_at>nullif(nullif(pin.observed,''),'unscheduled')::timestamptz) end"#,
    ),
    Projection::new(
        "start_job_files",
        r#"select j.id job_id,j.course_run_id,d.id,d.original_name name,d.created_at,d.kind,d.job_id direct_job,
 exists(select from public.document_versions v where v.id=d.current_version_id and v.status='clean' and v.sha256 is not null) clean_version
 from public.jobs j join public.documents d on d.job_id=j.id or exists(select from public.chat_rooms room where room.id=d.room_id and room.job_id=j.id)
 cross join private.start_actor a
 where a.internal and (j.course_run_id in(select id from private.readiness_runs) or j.id in(select job_id from private.start_teaching))
 and d.deleted_at is null and d.status='clean' and d.kind not in ('participant_submission','organisation_contract','portfolio_evidence','scorm_package','h5p_package','expense_receipt')
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id) or (op.status<>'completed' and ((op.kind='account' and op.target_id in(d.owner_id,d.uploaded_by)) or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions v join private.deletion_storage_fences f on f.path=v.object_path and f.bucket in ('portal-clean','portal-quarantine') where v.document_id=d.id)
 and not exists(select from private.support_attachments x where x.document_id=d.id)
 and not exists(select from private.company_invoice_intakes x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id)
 and ((d.scope in ('job_before','job_after') and not d.message_only and d.job_id=j.id
 and (d.kind<>'material' or j.id in(select id from private.reader_visible_jobs))
 and (exists(select from private.reader_grants where permission='jobs.manage') or
 (a.lecturer and ((d.scope='job_before' and j.status='published') or exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed')))))
 or (d.scope='room' and d.room_id in(select id from private.reader_task_rooms) and (not d.message_only or (d.kind='chat' and (d.owner_id=a.id or exists(select from public.messages m where m.document_id=d.id and m.room_id=d.room_id and m.deleted_at is null))))))"#,
    ),
    Projection::new(
        "start_materials",
        r#"select x.run_id,x.id,x.version_id,v.original_name name,v.sha256,x.category,x.created_at
 from private.course_resources x join public.document_versions v on v.id=x.version_id join public.documents d on d.id=v.document_id
 join public.course_runs r on r.id=x.run_id cross join private.start_actor a
 where x.removed_at is null and d.deleted_at is null and d.kind='material' and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$'
 and exists(select from private.start_teaching t where t.course_run_id=x.run_id and t.materials and (t.premium or (x.category='material' and not exists(select from private.course_attendance_evidence e where e.version_id=v.id) and not exists(select from private.course_exam_documents e where e.version_id=v.id))))
 and (a.manager or not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 or (x.audience in ('client','all') and r.organisation_id in(select organisation_id from private.reader_lms_clients)))
 and not exists(select from private.support_attachments f where f.document_id=d.id)
 and not exists(select from private.company_invoice_intakes f where f.document_id=d.id and f.status='pending')
 and not exists(select from private.accounting_customer_invoices f where f.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes f where f.document_id=d.id)
 and not exists(select from private.deletion_operations op where op.status<>'completed' and (op.target_id in(x.id,v.id,r.id,d.id,d.owner_id,d.uploaded_by,r.organisation_id)
 or exists(select from jsonb_array_elements(op.scope) e where e->>'table'='private.course_resources')))"#,
    ),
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
