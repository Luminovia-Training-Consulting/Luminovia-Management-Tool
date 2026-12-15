//! Course, role and learner constraints are applied before any row is returned.
//! Policy changes and closeout use disjoint write capabilities.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "progress_scope",
        r#"select s.id,s.organisation_id,s.manager,s.teacher,s.client,s.learner,
 auth.uid() actor,nullif(current_setting('luminovia.progress_user',true),'')::uuid subject,
 case when current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action') then '/rpc/course_completion_status' else current_setting('request.path',true) end route,
 i.edition='internal' internal,
 (i.edition='internal' or statement_timestamp()<i.expires_at) writable,
 (i.edition='internal' and exists(select from private.profile_premium p where p.id=s.organisation_id))
 or (i.edition<>'internal' and i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp()
 and statement_timestamp()<i.grace_until and i.modules is distinct from '["lms-standard"]'::jsonb) premium,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer')) staff,
 t.title,r.time_zone,p.locale::text as locale
 from private.delivery_scope s cross join private.reader_installation i
 join public.course_runs r on r.id=s.id join public.course_templates t on t.id=r.template_id
 join public.profiles p on p.id=auth.uid()
 where s.id=nullif(current_setting('luminovia.progress_run',true),'')::uuid
 and (s.manager or s.teacher or s.client or s.learner) and (i.edition<>'internal' or i.enabled)
 and not exists(select from private.reader_fenced_runs f where f.id=s.id)"#,
    ),
    Projection::new(
        "progress_context",
        r#"select s.* from private.progress_scope s where
 (s.route in ('/rpc/course_statistics','/rpc/course_statistics_with_attendance_filter') and s.internal and (s.manager or s.client))
 or (s.route in ('/rpc/course_closeout','/rpc/confirm_course_closeout') and s.internal and s.manager and s.premium
 and (s.route='/rpc/course_closeout' or s.jobs))
 or (s.route in ('/rpc/course_completion_policy','/rpc/course_completion_policy_action','/rpc/course_completion_status')
 and s.premium and (s.manager or s.teacher or (s.route='/rpc/course_completion_status' and s.learner and s.subject=s.actor))
 and (s.route<>'/rpc/course_completion_policy_action' or s.writable)
 and exists(select from public.organisations o where o.id=s.organisation_id and o.archived_at is null))"#,
    ),
    Projection::new(
        "progress_members",
        r#"select e.user_id,p.display_name name,e.status,e.course_completion_policy_version policy_version,
 (p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active')) active
 from private.progress_context c join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id
 where (c.route not in ('/rpc/course_completion_status','/rpc/course_completion_policy_action','/rpc/course_completion_policy') or p.id=c.subject)
 and (c.manager or (p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active')))"#,
    ),
    Projection::new(
        "progress_subject",
        r#"select m.user_id,m.status,m.policy_version,m.active,c.id run_id
 from private.progress_context c join private.progress_members m on m.user_id=c.subject
 where c.route in ('/rpc/course_completion_status','/rpc/course_completion_policy_action')"#,
    ),
    Projection::new(
        "progress_sessions",
        r#"select s.id,s.starts_at,s.ends_at from private.progress_context c
 join public.course_sessions s on s.course_run_id=c.id"#,
    ),
    Projection::new(
        "progress_marks",
        r#"select s.id session_id,s.ends_at,m.user_id,a.state,a.register_status,a.minutes,a.updated_at
 from private.progress_sessions s join private.course_attendance a on a.session_id=s.id
 join private.progress_members m on m.user_id=a.user_id"#,
    ),
    Projection::new(
        "progress_scores",
        r#"select e.subject_id,e.score from private.progress_context c
 join private.course_evaluations e on e.run_id=c.id and e.subject_kind='lecturer'
 where c.premium and c.internal and (c.manager or c.client)
 and c.route in ('/rpc/course_statistics','/rpc/course_statistics_with_attendance_filter')
 and exists(select from private.progress_sessions)
 and not exists(select from private.progress_sessions where ends_at>=statement_timestamp())"#,
    ),
    Projection::new(
        "progress_policies",
        r#"select p.* from private.progress_context c
 join private.course_completion_policies p on p.run_id=c.id
 where c.route in ('/rpc/course_completion_policy','/rpc/course_completion_policy_action')
 or (c.route='/rpc/course_completion_status' and p.version=(select policy_version from private.progress_subject))"#,
    ),
    Projection::new(
        "progress_assignments",
        r#"select a.id,d.title from private.progress_context c
 join private.course_assignments a on a.run_id=c.id
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=a.published_version
 where c.route in ('/rpc/course_completion_policy','/rpc/course_completion_policy_action')
 or (c.route='/rpc/course_completion_status' and a.id in (select assignment_id from private.progress_policies))"#,
    ),
    Projection::new(
        "progress_framework",
        r#"select p.revision,case when c.route<>'/rpc/course_completion_status'
 or p.revision in(select competency_pin from private.progress_policies) then d.content end as content
 from private.progress_context c
 join private.lms_course_competency_pins p on p.run_id=c.id
 left join private.lms_competency_frameworks h on h.id=p.framework_id and h.organisation_id=c.organisation_id
 left join private.lms_competency_framework_revisions d on d.framework_id=h.id and d.revision=p.framework_revision
 where c.route in ('/rpc/course_completion_policy','/rpc/course_completion_policy_action','/rpc/course_completion_status')"#,
    ),
    Projection::new(
        "progress_certificates",
        r#"select t.user_id,t.revoked_at from private.progress_subject s
 join private.course_completion_records t on t.run_id=s.run_id and t.user_id=s.user_id"#,
    ),
    Projection::new(
        "progress_decisions",
        r#"select d.policy_version,d.revision,d.requirement,d.accepted from private.progress_subject s
 join private.course_completion_verifications d on d.run_id=s.run_id and d.user_id=s.user_id and d.policy_version=s.policy_version"#,
    ),
    Projection::new(
        "progress_levels",
        r#"select d.level_id,d.revision from private.progress_subject s
 join private.progress_policies p on p.version=s.policy_version
 join private.lms_competency_decisions d on d.run_id=s.run_id and d.user_id=s.user_id
 and d.pin_revision=p.competency_pin and d.competency_id=p.competency_id"#,
    ),
    Projection::new(
        "progress_reviews",
        r#"select r.state,r.version from private.progress_subject s
 join private.progress_policies p on p.version=s.policy_version
 join lateral (select a.id from private.course_assignment_attempts a where a.assignment_id=p.assignment_id
 and ((a.team_id is null and a.user_id=s.user_id) or (s.active and exists(
 select from private.course_assignment_team_members m
 where m.team_id=a.team_id and m.assignment_id=a.assignment_id and m.user_id=s.user_id)))
 order by a.attempt_no desc limit 1) attempt on true
 join private.course_assignment_reviews r on r.attempt_id=attempt.id and r.state<>'draft'"#,
    ),
    Projection::new(
        "progress_quiz",
        r#"select q.version,exists(select from private.course_quiz_attempts a
 where a.run_id=q.run_id and a.quiz_version=q.version and a.user_id=s.user_id and a.passed) passed
 from private.progress_subject s join private.course_quizzes q on q.run_id=s.run_id
 join private.course_quiz_versions v on v.run_id=q.run_id and v.version=q.version and v.published"#,
    ),
    Projection::new(
        "progress_followups",
        r#"select t.id,t.title,p.title course_title,t.state,t.due_at,t.time_zone,t.created_at
 from private.work_closeout w join private.work_visible t on t.id=w.id
 join public.course_runs r on r.id=w.run_id join public.course_templates p on p.id=r.template_id
 where current_setting('request.path',true)='/rpc/course_closeout_followups' and t.state in ('open','doing')"#,
    ),
    Projection::new(
        "progress_closeout_facts",
        r#"with scope as (
 select id from private.progress_context
 where route in ('/rpc/course_closeout','/rpc/confirm_course_closeout')
), members as (
 select m.user_id,m.name,c.id run_id from scope c cross join private.progress_members m
), quiz as (
 select q.run_id,q.version from scope c join private.course_quizzes q on q.run_id=c.id
 join private.course_quiz_versions v on v.run_id=q.run_id and v.version=q.version where v.published
)
select 'person'::text kind,user_id,name from members
union all select 'exam',null::uuid,null from scope c join private.course_timed_exams e on e.run_id=c.id
union all select 'scored',m.user_id,null from members m join private.course_exam_results e
 on e.run_id=m.run_id and e.participant_id=m.user_id where e.score is not null
union all select 'quiz',null::uuid,null from quiz
union all select distinct 'attempted',m.user_id,null::text from members m
 join quiz q on q.run_id=m.run_id join private.course_quiz_attempts a
 on a.run_id=q.run_id and a.user_id=m.user_id and a.quiz_version=q.version
union all select 'submissions',null::uuid,null from scope c
 join private.course_submission_settings x on x.run_id=c.id where x.enabled
union all select distinct 'submitted',m.user_id,null::text from members m
 join private.course_submissions s on s.run_id=m.run_id
 join public.document_versions v on v.id=s.version_id and v.status='clean'
 join public.documents d on d.id=v.document_id and d.deleted_at is null and d.owner_id=m.user_id
 where s.withdrawn_at is null and not s.is_exam"#,
    ),
    Projection::new(
        "progress_staff",
        r#"select p.id,p.display_name name from public.profiles p where p.active
 and exists(select from private.progress_context where route in ('/rpc/course_closeout','/rpc/confirm_course_closeout'))
 and exists(select from public.user_roles r join public.role_permissions x using(role) where r.user_id=p.id and x.permission='courses.manage')
 and exists(select from public.user_roles r where r.user_id=p.id and r.role in ('admin','owner','management','senior_lecturer','lecturer'))"#,
    ),
    Projection::new(
        "progress_saved",
        r#"select r.review_token,r.reviewed_at,r.reviewed_by,r.followups
 from private.course_closeout_reviews r join private.progress_context c on c.id=r.course_run_id
 where c.route in ('/rpc/course_closeout','/rpc/confirm_course_closeout')"#,
    ),
    Projection::new(
        "progress_visible_tasks",
        r#"select x.kind,t.id task_id,t.state,t.display_name name
 from private.progress_saved s cross join lateral jsonb_each_text(s.followups) x(kind,key)
 join private.work_visible t on t.id=x.key::uuid"#,
    ),
    Projection::new(
        "progress_original_tasks",
        r#"select x.kind,t.request_payload->>'assignee_id' original
 from private.progress_saved s cross join lateral jsonb_each_text(s.followups) x(kind,key)
 left join private.work_tasks t on t.id=x.key::uuid
 where current_setting('request.path',true)='/rpc/confirm_course_closeout' and s.reviewed_by=auth.uid()"#,
    ),
    Projection::new(
        "progress_own_tasks",
        r#"select t.id,t.assignee_id from private.work_tasks t
 where t.creator_id=auth.uid() and exists(select from private.progress_context where route='/rpc/confirm_course_closeout')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("progress_lock_","exists(select from private.progress_context where writable and route in ('/rpc/course_completion_policy_action','/rpc/confirm_course_closeout'))",&[
 ("install","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select id from private.progress_context) and archived_at is null","select,update(id)"),
 ("company","id","public.organisations","id=(select organisation_id from private.progress_context) and archived_at is null","select,update(id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.progress_context) and enabled and activation","select,update(organisation_id)"),
 ("auth","id","auth.users","id=auth.uid()","select,update(id)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.progress_context) and removed_at is null","select,update(user_id)")
 ])?;
    c.install("progress_set_","exists(select from private.progress_context where writable and route='/rpc/course_completion_policy_action' and (manager or teacher))",&[
 ("policy","run_id,version,attendance_percent,assignment_id,competency_pin,competency_id,minimum_level_id,lecturer_verification,target_at,created_by","private.course_completion_policies",
 "created_by=auth.uid() and run_id=(select id from private.progress_context where manager)","insert"),
 ("member","user_id","private.company_participant_memberships",
 "status='active' and user_id<>auth.uid() and organisation_id=(select organisation_id from private.progress_context) and user_id=(select user_id from private.progress_subject where active)","select,update(user_id)"),
 ("enrolment","user_id,course_completion_policy_version","public.course_enrolments",
 "user_id<>auth.uid() and status in ('enrolled','completed') and course_run_id=(select id from private.progress_context) and user_id=(select user_id from private.progress_subject where active)","select,update(user_id)"),
 ("pin","course_completion_policy_version","public.course_enrolments",
 "user_id<>auth.uid() and status in ('enrolled','completed') and course_run_id=(select id from private.progress_context where manager) and user_id=(select user_id from private.progress_subject where active)","update(course_completion_policy_version)"),
 ("verification","run_id,user_id,policy_version,requirement,revision,accepted,reason,actor_id","private.course_completion_verifications",
 "actor_id=auth.uid() and user_id<>auth.uid() and user_id=(select user_id from private.progress_subject where active) and run_id=(select id from private.progress_context) and (requirement='verification' or (select manager from private.progress_context))","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events",
 "actor_id=auth.uid() and resource_id=(select id from private.progress_context) and action in ('course_completion_policy.publish','course_completion_policy.pin','course_completion_policy.verify','course_completion_policy.exception')","insert")
 ])?;
    c.install("progress_make_","exists(select from private.progress_context where manager and jobs and internal and premium and route='/rpc/confirm_course_closeout')",&[
 ("review","course_run_id,reviewed_by,review_token,exceptions,followups","private.course_closeout_reviews",
 "course_run_id=(select id from private.progress_context) and reviewed_by=auth.uid()","insert"),
 ("task","id,creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload","private.work_tasks",
 "creator_id=auth.uid() and scope='operations' and state='open' and source_message_id is null and (select staff from private.progress_context) and assignee_id in (select id from private.progress_staff)",
 "select(id),insert(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload)"),
 ("history","task_id,actor_id,before_state,after_state","private.work_task_history",
 "actor_id=auth.uid() and before_state is null and task_id=nullif(current_setting('luminovia.progress_task',true),'')::uuid and task_id in(select id from private.progress_own_tasks)","insert"),
 ("notice","user_id,kind,resource_id,created_at,read_at,id","public.notifications",
 "kind='task_assigned' and user_id<>auth.uid() and resource_id=nullif(current_setting('luminovia.progress_task',true),'')::uuid and (resource_id,user_id) in(select id,assignee_id from private.progress_own_tasks)",
 "insert(user_id,kind,resource_id),select(user_id,kind,resource_id,id,created_at),update(created_at,read_at)")
 ])
}
