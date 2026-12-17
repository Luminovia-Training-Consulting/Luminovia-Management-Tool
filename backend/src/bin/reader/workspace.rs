use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_ws_scope",
        r#"select scope.*, manager or teacher staff from (
 select r.id,r.organisation_id,i.edition='internal' internal,
 coalesce(i.edition='internal' or statement_timestamp()<i.expires_at,false) writable,
 exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from public.jobs j join public.job_claims c on c.job_id=j.id
 where j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and (i.edition='internal' or exists(select from private.academy_course_instructors t where t.course_id=r.id
 and t.claim_id=c.id and t.instructor_id=auth.uid() and t.released_at is null))) teacher,
 exists(select from private.reader_lms_clients where organisation_id=r.organisation_id) client,
 enabled.standard and exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id and m.status='active'
 where e.user_id=auth.uid() and e.course_run_id=r.id and e.status in ('enrolled','completed')) learner,
 enabled.standard,enabled.standard and ((i.edition='internal' and exists(select from private.company_premium_settings p
 where p.organisation_id=r.organisation_id and p.enabled and p.activation))
 or (i.edition<>'internal' and coalesce(i.modules='["lms"]'::jsonb,false))) premium,
 exists(select from private.reader_customer_runs v where v.id=r.id) disclosed
 from public.course_runs r cross join private.reader_installation i
 cross join lateral (select exists(select from public.organisations o where o.id=r.organisation_id and o.archived_at is null
 and ((i.edition='internal' and i.enabled) or (i.edition<>'internal' and i.starts_at<=statement_timestamp()
 and statement_timestamp()<i.grace_until and i.licensed_release=i.installed_release))) standard) enabled
 where r.archived_at is null and exists(select from private.reader_identity where operational or participant)
 and (r.id=nullif(current_setting('luminovia.workspace_run',true),'')::uuid or
 (current_setting('request.path',true)='/rpc/my_course_workspaces' and (i.edition<>'internal' or i.enabled)))
 ) scope where (manager or teacher or client or (learner and (premium or current_setting('request.path',true)<>'/rpc/course_workspace_entitlement')))
 and (internal or standard or current_setting('request.path',true)='/rpc/course_workspace_entitlement')"#,
    ),
    Projection::new(
        "ws_course_base",
        r#"select a.*,t.title,t.description,t.syllabus,r.time_zone,
 visible.venue,r.delivery_type,o.name organisation_name,
 a.premium and exists(select from private.course_exam_settings e where e.run_id=r.id and e.required) exam_required
 from private.reader_ws_scope a join public.course_runs r on r.id=a.id
 join public.course_templates t on t.id=r.template_id
 left join public.organisations o on a.disclosed and o.id=r.organisation_id
 left join lateral (select r.venue where a.disclosed) visible on true
"#,
    ),
    Projection::new(
        "ws_course_times",
        "select s.starts_at,s.ends_at from private.reader_ws_scope c
 join public.course_sessions s on s.course_run_id=c.id
 where c.id=nullif(current_setting('luminovia.workspace_run',true),'')::uuid",
    ),
    // Keep the first indexed start solely as the seek key. Page-local
    // counts and timing information are calculated in Rust.
    Projection::new(
        "ws_catalogue_index",
        r#"select c.id,c.title,c.time_zone,c.organisation_name,
 (select s.starts_at from public.course_sessions s where s.course_run_id=c.id order by s.starts_at limit 1) starts_at,
 c.premium,c.learner,c.description,c.syllabus,c.venue,c.delivery_type,c.internal
 from private.ws_course_base c where current_setting('request.path',true)='/rpc/my_course_workspaces'"#,
    ),
    // One display name per active profile. The person identifier and
    // claims stay private, even when several people share a name.
    Projection::new(
        "ws_catalogue_teachers",
        r#"select c.id course_id,p.display_name from private.ws_catalogue_index c
 join public.profiles p on p.active and exists(
 select from public.job_claims claim join public.jobs j on j.id=claim.job_id
 where claim.lecturer_id=p.id and j.course_run_id=c.id and claim.status='confirmed' and (c.internal or
 exists(select from private.academy_course_instructors t where t.course_id=c.id and t.claim_id=claim.id
 and t.instructor_id=p.id and t.released_at is null)))"#,
    ),
    Projection::new(
        "ws_catalogue_sessions",
        r#"select c.id course_id,s.starts_at,s.ends_at from private.reader_ws_scope c
 join public.course_sessions s on s.course_run_id=c.id where current_setting('request.path',true)='/rpc/my_course_workspaces'"#,
    ),
    Projection::new(
        "reader_ws_detail",
        r#"select * from private.reader_ws_scope
 where id=nullif(current_setting('luminovia.workspace_run',true),'')::uuid
 and current_setting('request.path',true) in ('/rpc/course_workspace','/rpc/course_workspace_action','/rpc/academy_learning_action')"#,
    ),
    Projection::new(
        "ws_detail_facts",
        r#"select c.id,
 (select status from public.course_enrolments e where c.learner and e.course_run_id=c.id
 and e.user_id=auth.uid() and status in('enrolled','completed')) learner_status,
 c.disclosed and (c.manager or c.client or exists(select from public.jobs j join private.reader_customer_jobs x on x.id=j.id where j.course_run_id=c.id)) inherited,
 s.version settings_version,link.url,link.version link_version,link.company_platform,
 (select b.job_id from private.training_block_imports b where b.course_run_id=c.id and c.internal
 and ((c.manager and exists(select from private.reader_grants where permission='jobs.manage'))
 or (c.teacher and exists(select from private.reader_visible_jobs v join public.job_claims j on j.job_id=v.id
 where v.id=b.job_id and j.lecturer_id=auth.uid() and j.status='confirmed'))) limit 1) training_block_job_id,
 es.version exam_version,t.visible_from
 from private.reader_ws_detail c join public.course_runs r on r.id=c.id
 left join private.course_workspace_settings s on s.run_id=c.id and c.premium
 left join private.course_meeting_links link on link.course_run_id=c.id and c.disclosed and c.premium
 and r.delivery_type='online' and (not exists(select from public.course_sessions s where s.course_run_id=c.id)
 or exists(select from public.course_sessions s where s.course_run_id=c.id and s.ends_at>=now()))
 left join private.course_exam_settings es on es.run_id=c.id and c.premium
 left join private.course_timed_exams t on t.run_id=c.id and c.premium"#,
    ),
    Projection::new(
        "ws_contact_facts",
        r#"select p.id,p.name,p.email,p.phone,(p.id=s.contact_id) selected,
 o.archived_at is null active,d.organisation_id is not null configured,p.id=d.contact_id preferred
 from private.reader_ws_detail c join private.ws_detail_facts w using(id)
 join public.organisation_contacts p on p.organisation_id=c.organisation_id and p.archived_at is null
 join public.organisations o on o.id=p.organisation_id
 left join private.course_workspace_settings s on s.run_id=c.id left join private.company_dispatch_settings d on d.organisation_id=o.id
 where c.disclosed and ((c.premium and (c.manager or p.id=s.contact_id)) or (w.inherited and (c.premium or c.internal)))"#,
    ),
    Projection::new(
        "ws_session_facts",
        r#"select s.id,s.starts_at,s.ends_at,a.state attendance,a.minutes,a.version,a.register_status personal_register_status
 from private.reader_ws_detail c join public.course_sessions s on s.course_run_id=c.id
 left join private.course_attendance a on a.user_id=auth.uid() and a.session_id=s.id and (c.premium or c.learner)"#,
    ),
    Projection::new(
        "ws_roster",
        r#"select e.user_id,p.display_name name,e.status,cr.id completion_id
 from private.reader_ws_detail c join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id left join private.course_completion_records cr on cr.run_id=c.id and cr.user_id=e.user_id and cr.revoked_at is null
 where c.premium and (c.staff or c.client) and (c.manager or (p.active and exists(select from public.user_roles where user_id=p.id and role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active')))"#,
    ),
    Projection::new(
        "ws_register",
        r#"select a.user_id,s.id session_id,a.state,a.minutes,a.version from private.ws_session_facts s
 join private.course_attendance a on a.session_id=s.id join private.ws_roster r on r.user_id=a.user_id"#,
    ),
    Projection::new(
        "ws_audit",
        r#"select a.id,a.user_id,a.session_id,a.reason,a.old_state,a.new_state,a.created_at
 from private.course_attendance_audit a join private.ws_session_facts s on s.id=a.session_id where exists(select from private.reader_ws_detail where premium and staff)"#,
    ),
    Projection::new(
        "ws_preparation",
        r#"select i.id,i.label,i.done,i.client_visible,i.version
 from private.course_preparation_items i join private.reader_ws_detail c on i.run_id=c.id where c.premium and (c.staff or (c.client and i.client_visible))"#,
    ),
    Projection::new(
        "ws_questions",
        r#"select q.id,q.body,q.answer,q.version,q.author_id=auth.uid() mine,q.created_at
 from private.course_questions q join private.reader_ws_detail c on q.run_id=c.id where c.premium and (c.staff or c.learner)"#,
    ),
    Projection::new(
        "ws_notebook",
        r#"select n.body,n.version from private.course_notebooks n join private.reader_ws_detail c on n.run_id=c.id where c.premium and n.user_id=auth.uid()"#,
    ),
    Projection::new(
        "ws_feedback",
        r#"select f.rating,f.comment,f.version from private.course_feedback f join private.reader_ws_detail c on f.run_id=c.id where c.premium and f.user_id=auth.uid()"#,
    ),
    Projection::new(
        "ws_feedback_facts",
        // Preserve one row per response, but withhold every rating and
        // comment until the existing three-response privacy floor is met.
        r#"select visible.rating,visible.comment
 from private.reader_ws_detail c join private.course_feedback f on f.run_id=c.id
 left join lateral (select f.rating,f.comment where exists(
 select from private.course_feedback x where x.run_id=c.id offset 2 limit 1)) visible on true
 where c.premium and (c.staff or c.client) and current_setting('request.path',true)='/rpc/course_workspace'"#,
    ),
    Projection::new(
        "ws_completion",
        r#"select x.id,x.created_at from private.course_completion_records x join private.reader_ws_detail c on x.run_id=c.id where c.premium and x.user_id=auth.uid() and x.revoked_at is null"#,
    ),
    Projection::new(
        "ws_repeat_candidates",
        r#"select x.id,x.created_at,x.payload->'sessions' sessions from private.client_course_requests x join public.jobs j on j.id=x.job_id
 join private.reader_ws_detail c on j.course_run_id=c.id and c.organisation_id=x.organisation_id where c.premium and c.internal and c.client"#,
    ),
    Projection::new(
        "reader_ws_files",
        r#"select x.id,x.run_id,x.ownership_kind,x.category,x.audience,x.created_at,
 v.id version_id,v.original_name name,v.version,v.sha256,
 exists(select from private.course_resource_acknowledgements a where a.resource_id=x.id and a.user_id=auth.uid()) acknowledged,
 exists(select from private.course_attendance_evidence e where e.resource_id=x.id) evidence,
 c.internal,c.client,c.manager,c.premium,c.standard,d.unfenced,
 (c.staff or x.audience='all' or (c.client and x.audience='client') or (c.learner and x.audience='participants')) permitted,
 c.teacher and x.created_by=auth.uid() and d.scope='personal' and d.kind='material' and d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and v.uploaded_by=auth.uid() own_material,
 x.created_by=auth.uid() and (c.manager or (c.client and x.ownership_kind='company') or (c.teacher and x.ownership_kind='lecturer')) academy_owner,
 d.kind='material' and not exists(select from private.course_attendance_evidence e where e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id) standard_file
 from private.reader_ws_detail c join private.course_resources x on x.run_id=c.id and x.removed_at is null
 join public.document_versions v on v.id=x.version_id and v.status='clean'
 join private.learning_file_documents d on d.id=v.document_id and d.deleted_at is null
 where c.standard and not exists(select from private.deletion_operations op where op.status<>'completed' and (op.target_id in(x.id,v.id,c.id,d.id,d.owner_id,d.uploaded_by,c.organisation_id,x.created_by)
 or exists(select from jsonb_array_elements(op.scope) e where e->>'table'='private.course_resources')))"#,
    ),
    Projection::new(
        "ws_files",
        // Management of a hidden company file never implies download access.
        r#"select f.id,f.name,visible.version_id,f.version,visible.sha256,
 f.ownership_kind,f.category,f.audience,f.permitted and f.acknowledged acknowledged,
 f.created_at,not f.permitted hidden,
 not f.evidence and ((f.internal is false and f.academy_owner) or
 (f.internal is not false and (f.manager or f.own_material or h.manage
 or (f.client and f.audience in ('client','all') and f.sha256 is not null and f.unfenced)))) can_remove
 from private.reader_ws_files f
 left join lateral (select f.version_id,f.sha256 where f.permitted) visible on true
 cross join lateral (select f.internal and f.client and f.ownership_kind='company' and f.audience in ('staff','participants')
 and (f.category='material' or (f.category='report' and f.premium)) and f.standard_file and not f.evidence and f.sha256 is not null and f.unfenced manage) h
 where (f.permitted and (f.premium or (f.category='material' and f.standard_file))) or h.manage"#,
    ),
    Projection::new(
        "ws_share",
        r#"select v.id,v.original_name name,v.version from private.reader_ws_detail c
 join public.documents doc on (doc.scope='personal' and doc.owner_id=auth.uid()) or exists(select from public.jobs j where j.id=doc.job_id and j.course_run_id=c.id)
 join private.learning_file_documents d on d.id=doc.id join public.document_versions v on v.document_id=d.id
 where c.manager and d.kind='material' and d.deleted_at is null and v.status='clean' and (c.premium or
 ((select edition<>'internal' or enabled from private.reader_installation) and d.unfenced
 and not exists(select from private.course_attendance_evidence e where e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id)))"#,
    ),
    Projection::new(
        "ws_exam_revisions",
        r#"select allowance.revision
 from private.reader_ws_detail c
 join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id and t.published_at is null
 join private.course_exam_time_revisions allowance on allowance.run_id=c.id and allowance.participant_id=auth.uid()
 where c.learner and c.premium and t.starts_at<=statement_timestamp()"#,
    ),
    Projection::new(
        "ws_exam_window",
        r#"select c.id,auth.uid() actor,t.version,t.ends_at,allowance.revision,allowance.extra_minutes::integer
 from private.reader_ws_detail c
 join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id and t.published_at is null
 join private.course_exam_time_revisions allowance on allowance.run_id=c.id and allowance.participant_id=auth.uid()
 where allowance.revision=nullif(current_setting('luminovia.exam_revision',true),'')::integer
 and not exists(select from private.course_exam_time_revisions newer where newer.run_id=c.id
 and newer.participant_id=auth.uid() and newer.revision>allowance.revision)
 and c.learner and c.premium and allowance.extra_minutes>0 and t.starts_at<=statement_timestamp()"#,
    ),
    built_view!("ws_exam_files", ws_exam_files()),
    Projection::new(
        "reader_ws_quiz",
        r#"select q.run_id,q.version,v.questions,v.published,v.pass_percent,v.max_attempts,c.staff,c.learner,p.draw_count
 from private.reader_ws_detail c join private.course_quizzes q on q.run_id=c.id
 join private.course_quiz_versions v on v.run_id=q.run_id and v.version=q.version
 left join private.course_quiz_pool_blueprints p on p.run_id=q.run_id and p.quiz_version=q.version
 where c.premium and (c.staff or v.published)"#,
    ),
    Projection::new(
        "ws_pending_draws",
        r#"select d.request_id,d.positions,d.attempt_number from private.course_quiz_pool_draws d join private.reader_ws_quiz q
 on d.run_id=q.run_id and d.quiz_version=q.version where q.learner and d.user_id=auth.uid()
 and not exists(select from private.course_quiz_attempts a where a.user_id=auth.uid() and a.request_id=d.request_id)"#,
    ),
    Projection::new(
        "ws_quiz_settings",
        r#"select q.version,q.published,q.pass_percent,q.max_attempts,q.draw_count from private.reader_ws_quiz q"#,
    ),
    Projection::new(
        "ws_quiz_attempt_facts",
        r#"select a.score,a.passed,a.created_at,a.id from private.reader_ws_quiz q
 join private.course_quiz_attempts a on a.run_id=q.run_id and a.quiz_version=q.version and a.user_id=auth.uid()"#,
    ),
    Projection::new(
        "ws_draft",
        r#"select d.request_id,d.revision,d.answers from private.course_quiz_answer_drafts d join private.reader_ws_quiz q
 on d.run_id=q.run_id and d.quiz_version=q.version where q.learner and not q.staff and d.user_id=auth.uid()"#,
    ),
    Projection::new(
        "ws_prompt_facts_v2",
        r#"select item.body->'prompt' prompt,item.body->'options' options,
 staff.correct,staff.question_id,staff.revision,h.attribution h5p_attribution,
 item.ord as position,d.request_id as draw_id
 from private.reader_ws_quiz q cross join lateral jsonb_array_elements(q.questions) with ordinality item(body,ord)
 left join private.ws_pending_draws d on q.learner and not q.staff and q.draw_count is not null
 left join private.course_quiz_bank_sources s on s.run_id=q.run_id and s.quiz_version=q.version and s.position=item.ord-1
 left join private.lms_h5p_question_imports h on h.question_id=s.question_id
 left join lateral (select item.body->'correct' correct,s.question_id,s.question_revision revision
 where q.staff) staff on true
 where q.staff or q.draw_count is null or (q.learner and item.ord-1=any(d.positions))"#,
    ),
    Projection::new(
        "ws_writer",
        r#"select c.*,auth.uid() actor,p.display_name,
 nullif(current_setting('luminovia.ws_user',true),'')::uuid subject,
 nullif(current_setting('luminovia.ws_session',true),'')::uuid session_key,
 nullif(current_setting('luminovia.ws_version',true),'')::uuid version_key,
 current_setting('luminovia.ws_action',true) operation
 from private.reader_ws_detail c join public.profiles p on p.id=auth.uid() and p.active
 where c.standard and ((c.internal and current_setting('request.path',true)='/rpc/course_workspace_action')
 or (not c.internal and c.writable and current_setting('request.path',true)='/rpc/academy_learning_action'
 and current_setting('luminovia.ws_action',true) in ('preparation_create','preparation_toggle','resource_acknowledge','feedback','notebook',
 'gradebook_policy','gradebook_publish','gradebook_correct','quiz_attempt','quiz_config','completion_issue','completion_revoke')))"#,
    ),
    Projection::new(
        "ws_share_source",
        r#"select v.id,d.id document_id from private.ws_writer c
 join public.document_versions v on v.id=c.version_key join private.learning_file_documents d on d.id=v.document_id
 join public.documents doc on doc.id=d.id
 where (c.staff or c.client) and c.operation='resource_share' and d.kind='material' and d.deleted_at is null and v.status='clean' and v.sha256 is not null
 and ((d.scope='personal' and d.owner_id=auth.uid()) or (c.manager and exists(select from public.jobs j where j.id=doc.job_id and j.course_run_id=c.id)))
 and (c.premium or (not exists(select from private.course_attendance_evidence e where e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id)))"#,
    ),
    Projection::new(
        "ws_scoring",
        r#"select q.questions from private.reader_ws_quiz q join private.ws_writer w on w.id=q.run_id
 where w.operation='quiz_attempt' and q.learner and q.published
 and current_query() collate "C"=$score$select questions::text from private.ws_scoring$score$"#,
    ),
    Projection::new(
        "ws_grade_attempts",
        r#"select a.id,a.score,a.passed,a.quiz_version,a.created_at
 from private.ws_writer w join private.reader_ws_quiz q on q.run_id=w.id and q.published
 join private.course_quiz_attempts a on a.user_id=w.subject and a.quiz_version=q.version and a.run_id=w.id
 where w.staff and w.operation='gradebook_publish'"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("ws_lock_","exists(select from private.ws_writer)",&[
("run","id","public.course_runs","id=(select id from private.ws_writer) and archived_at is null","select,update(id)"),
("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
("company","id","public.organisations","id=(select organisation_id from private.ws_writer) and archived_at is null","select,update(id)"),
("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.ws_writer) and enabled and activation","select,update(organisation_id)"),
("account","id","public.profiles","id=auth.uid() and active","select,update(id)"),
("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select id from public.jobs where course_run_id=(select id from private.ws_writer))","select,update(id)"),
("membership","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id=(select organisation_id from private.ws_writer)","select,update(organisation_id)"),
("enrolled","user_id","public.course_enrolments","status in ('enrolled','completed') and exists(select from private.ws_writer w where w.staff and w.premium and w.id=course_run_id and w.subject=user_id)","select,update(user_id)"),
("document","id","public.documents","id in(select document_id from private.ws_share_source)","select,update(id)"),
("version","id","public.document_versions","id in(select id from private.ws_share_source)","select,update(id)"),
("resource","id,run_id,version_id,audience,category,ownership_kind,created_by,removed_at","private.course_resources",r#"exists(select from private.ws_writer w where w.id=course_resources.run_id and (w.staff or w.client)
 and (w.premium or course_resources.category='material') and ((w.operation='resource_share' and course_resources.version_id in(select id from private.ws_share_source))
 or (w.operation='resource_remove' and course_resources.id=nullif(current_setting('luminovia.ws_resource',true),'')::uuid)))"#,"select,insert,update(category,removed_at)"),
("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('course.resource_share','course.resource_remove','course.completion_revoked','course.gradebook_policy_published','course.gradebook_grade_published','course.gradebook_grade_corrected')","insert")
])?;
    c.install("ws_edit_","exists(select from private.ws_writer where premium or (not internal and operation in ('preparation_create','preparation_toggle','resource_acknowledge','feedback','notebook')))",&[
("preparation","id,run_id,label,client_visible,done,version,updated_at,updated_by","private.course_preparation_items","run_id in(select id from private.ws_writer where staff)","select,insert,update(done,version,updated_at,updated_by)"),
("ack","resource_id,user_id","private.course_resource_acknowledgements","user_id=auth.uid() and resource_id in(select id from private.ws_files where not hidden)","select,insert"),
("notes","run_id,user_id,body,version","private.course_notebooks","user_id=auth.uid() and run_id=(select id from private.ws_writer)","select,insert,update(body,version)"),
("feedback","run_id,user_id,kind,rating,comment,version","private.course_feedback","run_id in(select id from private.ws_writer where learner or client) and user_id=auth.uid()","select,insert,update(rating,comment,version)"),
])?;
    c.install("ws_edit_","exists(select from private.ws_writer where premium)",&[
("settings","run_id,contact_id,version","private.course_workspace_settings","run_id in(select id from private.ws_writer where manager)","select,insert,update(version,contact_id)"),
("questions","id,run_id,body,author_id,answer,answered_by,version","private.course_questions","run_id in(select id from private.ws_writer where staff or (learner and author_id=auth.uid()))","select,insert,update(answer,answered_by,version)"),
("attendance","*","private.course_attendance",r#"exists(select from private.ws_writer w join public.course_sessions s on s.course_run_id=w.id and s.id=w.session_key
 where s.id=course_attendance.session_id and ((w.staff and w.subject=course_attendance.user_id) or (w.learner and course_attendance.user_id=auth.uid())))"#, "select,insert(session_id,user_id,state,minutes),update(state,minutes,register_status,version,updated_at)"),
("history","session_id,user_id,actor_id,old_state,new_state,reason","private.course_attendance_audit","actor_id=auth.uid() and exists(select from private.ws_writer w where w.staff and course_attendance_audit.session_id=w.session_key and course_attendance_audit.user_id=w.subject)","insert"),
("cert", "id,run_id,user_id,revoked_at,revoked_by,revocation_reason,snapshot,academy_pdf_brand","private.course_completion_records","run_id in(select id from private.ws_writer where staff or (learner and course_completion_records.user_id=auth.uid()))","select,insert(run_id,user_id,snapshot,academy_pdf_brand),update(revoked_at,revoked_by,revocation_reason)"),
("quiz","run_id,version","private.course_quizzes","run_id in(select id from private.ws_writer where staff)","select,insert,update(version)"),
("versions","run_id,version,questions,pass_percent,max_attempts,published","private.course_quiz_versions","run_id in(select id from private.ws_writer where staff)","insert"),
("attempt","id,run_id,quiz_version,user_id,request_id,answers,score,passed","private.course_quiz_attempts","user_id=auth.uid() and run_id in(select id from private.ws_writer where learner)","select,insert"),
("policies","run_id,version,scheme,bands,created_by","private.course_gradebook_policies","run_id in(select id from private.ws_writer where staff)","select,insert"),
("grades","run_id,user_id,revision,attempt_id,quiz_version,source_score,source_passed,policy_version,grade_percent,grade_label,correction_reason,created_by","private.course_gradebook_revisions","exists(select from private.ws_writer w where w.staff and w.subject=course_gradebook_revisions.user_id and w.id=course_gradebook_revisions.run_id)","select,insert")
])
}

fn ws_exam_files() -> sea_query::SelectStatement {
    use crate::commands::{setting, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

    let now = || Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let end = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.exam_window_end"))
            .arg(""),
    )
    .cast_as("timestamptz");
    let permitted = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "ws_exam_window"), "win")
            .and_where(Expr::col(("win", "id")).equals(("c", "id")))
            .and_where(Expr::col(("win", "actor")).eq(uid()))
            .and_where(Expr::col(("win", "version")).equals(("t", "version")))
            .and_where(
                Expr::col("win")
                    .cast_as("text")
                    .eq(setting("luminovia.exam_window_key")),
            )
            .and_where(now().lt(end.clone()))
            .take(),
    );
    let time = Expr::col(("t", "run_id"))
        .is_null()
        .or(Expr::col(("t", "published_at"))
            .is_null()
            .and(now().gte(Expr::col(("t", "starts_at"))))
            .and(now().lt(Expr::col(("t", "ends_at"))).or(permitted)));
    let newer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "newer")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_documents"),
                "x",
                Expr::col(("x", "version_id")).equals(("newer", "id")),
            )
            .and_where(Expr::col(("newer", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("newer", "version")).gt(Expr::col(("v", "version"))))
            .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "audience")).eq("students"))
            .take(),
    );

    let staff = Expr::col(("c", "staff"));
    let actor = staff.clone().or(Expr::col(("c", "client")));
    let remove = actor
        .clone()
        .and(Expr::col(("c", "writable")))
        .and(Expr::col(("e", "created_by")).eq(uid()))
        .and(Expr::col(("d", "owner_id")).eq(uid()));
    Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("v", "original_name")), "name")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "version"), ("e", "audience"), ("e", "created_at")])
        .expr_as(Func::coalesce([remove, Expr::val(false)]), "can_remove")
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).is_not_null())
                .and(Expr::col(("v", "mime_type")).eq("application/pdf")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "settings",
            Expr::col(("settings", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("e", "audience")).eq("students").or(staff))
        .and_where(
            actor.or(Expr::col(("settings", "required"))
                .and(time)
                .and(newer.not())),
        )
        .and_where(Expr::col(("c", "internal")).or(workspace_exam_external()))
        .take()
}
fn workspace_exam_external() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgBinOper};
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let direct = |table| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
                .take(),
        )
    };
    let version_staff = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "x")
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("x", "audience")).eq("exam_staff"))
            .take(),
    );
    let wrong = |field| {
        Expr::col(("x", field))
            .ne("exam_staff")
            .or(Expr::col(("x", "run_id")).ne(Expr::col(("c", "id"))))
    };
    let student = Expr::col(("e", "audience"))
        .eq("students")
        .and(Expr::col(("settings", "required")))
        .and(version_staff.not());
    let staff = Expr::col(("e", "audience"))
        .eq("exam_staff")
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(document_link("academy_course_material_intake", wrong("purpose")).not())
        .and(document_link("course_resources", Expr::col(("x", "removed_at")).is_null()).not())
        .and(document_link("course_exam_documents", wrong("audience")).not());
    Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        )
        .and(crate::file_receipts::unfenced())
        .and(direct("support_attachments").not())
        .and(direct("accounting_customer_invoices").not())
        .and(direct("accounting_customer_credit_notes").not())
        .and(student.or(staff))
}
