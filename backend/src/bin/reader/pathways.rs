//! Only authorised programme rows are projected. Reports and transitions live in Rust.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "paths_actor",
        r#"select a.id,p.display_name,i.edition,
 exists(select from private.reader_grants where permission='courses.manage') as staff,
 (i.edition='internal' or statement_timestamp()<i.expires_at) as writable,
 nullif(current_setting('luminovia.path_program',true),'')::uuid as program,
 nullif(current_setting('luminovia.path_org',true),'')::uuid as org,
 nullif(current_setting('luminovia.path_person',true),'')::uuid as person
 from private.reader_identity a join public.profiles p on p.id=a.id cross join private.reader_installation i
 where (a.operational or a.participant) and (i.edition='internal' or
 (i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until))"#,
    ),
    Projection::new(
        "paths_orgs",
        r#"select o.id,o.name,
 a.staff or exists(select from private.reader_lms_clients x where x.organisation_id=o.id) as manager,
 ((i.edition='internal' and exists(select from private.company_premium_settings s where s.organisation_id=o.id and s.enabled and s.activation)) or (i.edition<>'internal' and coalesce(i.licensed_release=i.installed_release and i.modules='["lms"]'::jsonb,false))) as grades
 from public.organisations o cross join private.paths_actor a cross join private.reader_installation i
 where o.archived_at is null and (i.edition<>'internal' or i.enabled)
 and (a.staff or exists(select from private.reader_lms_clients x where x.organisation_id=o.id)
 or exists(select from private.company_participant_memberships m join public.user_roles u on u.user_id=m.user_id
 where m.user_id=a.id and m.status='active' and u.role='participant' and m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "paths_programs",
        r#"select p.id,p.organisation_id,p.title,p.description,p.sequential,p.archived_at,p.version,p.path_rules,
 o.name,o.manager,o.grades,exists(select from private.learning_program_members m where m.program_id=p.id and m.user_id=a.id
 and exists(select from private.company_participant_memberships x join public.user_roles u on u.user_id=x.user_id
 where x.organisation_id=o.id and x.status='active' and x.user_id=a.id and u.role='participant')) as learner
 from private.learning_programs p join private.paths_orgs o on o.id=p.organisation_id cross join private.paths_actor a
 where o.manager or exists(select from private.learning_program_members m where m.program_id=p.id and m.user_id=a.id)"#,
    ),
    Projection::new(
        "paths_selected",
        "select p.* from private.paths_programs p join private.paths_actor a on p.id=a.program",
    ),
    Projection::new(
        "paths_classes",
        "select id,name from private.course_classes where organisation_id in(select organisation_id from private.paths_selected where manager)",
    ),
    Projection::new(
        "paths_members",
        r#"select m.user_id,p.display_name,x.class_id,x.version,x.status,
 (p.active and x.status='active' and exists(select from public.user_roles r where r.user_id=p.id and r.role='participant')) is true as active
 from private.learning_program_members m join private.paths_selected s on s.id=m.program_id
 join public.profiles p on p.id=m.user_id left join private.company_participant_memberships x
 on x.user_id=m.user_id and x.organisation_id=s.organisation_id where s.manager or m.user_id=auth.uid()"#,
    ),
    Projection::new(
        "paths_candidates",
        r#"select p.id,p.display_name,p.luminovia_user_id from public.profiles p
 join private.company_participant_memberships m on m.user_id=p.id join private.paths_selected s on s.organisation_id=m.organisation_id
 where s.manager and s.archived_at is null and p.active and m.status='active' and (select writable from private.paths_actor)
 and exists(select from public.user_roles r where r.user_id=p.id and r.role='participant')
 and not exists(select from private.learning_program_members x where x.program_id=s.id and x.user_id=p.id)"#,
    ),
    Projection::new(
        "paths_runs_v2",
        r#"select r.id,t.title,r.organisation_id from public.course_runs r
 join public.course_templates t on t.id=r.template_id
 where r.published and r.archived_at is null and r.organisation_id in(select id from private.paths_orgs where manager)
 and (select writable from private.paths_actor)"#,
    ),
    Projection::new(
        "paths_run_sessions",
        r#"select s.course_run_id run_id,s.starts_at from public.course_sessions s
 join private.paths_runs_v2 r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "paths_steps",
        r#"select c.position,c.title,c.course_id,c.curriculum_course_id,r.id run,r.published,r.archived_at
 from private.learning_program_courses c join private.paths_selected s on s.id=c.program_id
 left join public.course_runs r on r.id=c.course_id and r.organisation_id=s.organisation_id"#,
    ),
    Projection::new(
        "paths_curricula",
        "select revision,curriculum from private.learning_program_curriculum_revisions where program_id in(select id from private.paths_selected)",
    ),
    Projection::new(
        "paths_exceptions",
        r#"select e.position,e.user_id,e.revision,e.active from private.learning_program_path_exceptions e
 join private.paths_members m on m.user_id=e.user_id where e.program_id=(select program from private.paths_actor)"#,
    ),
    Projection::new(
        "paths_enrolments",
        r#"select course_run_id,user_id,status,updated_at from public.course_enrolments
 where course_run_id in(select run from private.paths_steps) and user_id in(select user_id from private.paths_members)"#,
    ),
    Projection::new(
        "paths_receipts",
        r#"select id,run_id,user_id,created_at,revoked_at from private.course_completion_records
 where run_id in(select run from private.paths_steps) and user_id in(select user_id from private.paths_members)"#,
    ),
    Projection::new(
        "paths_grades",
        r#"select g.run_id,g.user_id,g.revision,g.released_at,r.policy_version,r.snapshot->>'percent' as percent,r.snapshot->>'passed' as passed
 from private.course_weighted_releases g join private.course_weighted_reviews r on r.run_id=g.run_id and r.user_id=g.user_id and r.revision=g.review_revision
 join private.paths_enrolments e on e.course_run_id=g.run_id and e.user_id=g.user_id
 join private.paths_members m on m.user_id=g.user_id
 where (select grades from private.paths_selected) and (m.user_id=auth.uid() or (select staff from private.paths_actor))
 and m.active and e.status in ('enrolled','completed') and g.run_id in(select run from private.paths_steps where published and archived_at is null)"#,
    ),
    Projection::new(
        "paths_person",
        r#"select p.id from private.paths_selected s cross join private.paths_actor a
 join public.profiles p on p.id=a.person and p.active
 join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.status='active'
 where m.organisation_id=s.organisation_id and (s.manager or (s.learner and p.id=auth.uid()))"#,
    ),
    Projection::new(
        "paths_activation",
        r#"select s.run from private.paths_steps s, private.paths_actor a,private.paths_selected p
 where s.run=nullif(current_setting('luminovia.path_course',true),'')::uuid and s.published and s.archived_at is null
 and p.archived_at is null and exists(select from private.paths_person)
 and ((p.manager and s.position=1 and current_setting('request.path',true)='/rpc/enrol_learning_program')
 or (a.id=a.person and p.learner and current_setting('request.path',true)='/rpc/start_learning_program_course'))"#,
    ),
    Projection::new(
        "paths_course_access",
        r#"select a.*,
 (i.edition='internal' or coalesce(i.licensed_release=i.installed_release and i.modules='["lms"]'::jsonb,false)) as premium,
 nullif(current_setting('luminovia.path_course',true),'')::uuid as course
 from private.paths_actor a cross join private.reader_installation i"#,
    ),
    Projection::new(
        "paths_available",
        r#"select r.id,r.organisation_id,t.title from public.course_runs r
 join public.organisations o on o.id=r.organisation_id join public.course_templates t on t.id=r.template_id
 cross join private.paths_course_access a cross join private.reader_installation i
 where a.premium and o.archived_at is null and r.archived_at is null and (a.edition<>'internal' or
 (i.enabled and exists(select from private.company_premium_settings s where s.organisation_id=o.id and s.enabled and s.activation)))
 and (a.staff or exists(select from public.course_enrolments e where e.course_run_id=r.id and e.user_id=a.id and e.status in ('enrolled','completed'))
 or exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id and c.lecturer_id=a.id and c.status='confirmed'))"#,
    ),
    Projection::new(
        "paths_instructor",
        r#"select distinct r.id as run from private.paths_available r
 join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 where c.lecturer_id=auth.uid() and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id and b.lecturer_id=c.lecturer_id and b.blocked)
 and ((select edition from private.paths_actor)='internal' or exists(select from private.academy_course_instructors x
 where x.course_id=r.id and x.instructor_id=c.lecturer_id and x.claim_id=c.id and x.released_at is null))"#,
    ),
    Projection::new(
        "paths_learners",
        r#"select r.id as run,p.id as learner,p.display_name,r.title from private.paths_available r
 join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id and p.active
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=r.organisation_id and m.status='active'
 where exists(select from public.user_roles u where u.user_id=p.id and u.role='participant') and
 (p.id=auth.uid() or (select staff from private.paths_actor) or exists(select from private.paths_instructor t where t.run=r.id))"#,
    ),
    Projection::new(
        "paths_teachers",
        r#"select distinct r.id as run,p.id as teacher,p.display_name from private.paths_available r
 join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 where exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id and b.lecturer_id=p.id and b.blocked)
 and ((select edition from private.paths_actor)='internal' or exists(select from private.academy_course_instructors x
 where x.course_id=r.id and x.instructor_id=p.id and x.claim_id=c.id and x.released_at is null))
 and (p.id=auth.uid() or exists(select from private.paths_learners l where l.run=r.id and l.learner=auth.uid()))"#,
    ),
    Projection::new(
        "paths_entries",
        "select id,archived_at,state_revision from private.learning_portfolio_entries where owner_id=auth.uid() and deleted_at is null and exists(select from private.paths_actor)",
    ),
    Projection::new(
        "paths_history",
        "select entry_id,revision,title,body,reflection,created_at from private.learning_portfolio_revisions where entry_id in(select id from private.paths_entries)",
    ),
    Projection::new(
        "paths_shared",
        r#"select s.id,s.entry_id,s.revision,s.shared_at,s.course_id,e.owner_id,l.display_name,r.title,r.body,r.reflection
 from private.learning_portfolio_shares s join private.learning_portfolio_entries e on e.id=s.entry_id
 join private.learning_portfolio_revisions r on r.entry_id=s.entry_id and r.revision=s.revision
 join private.paths_learners l on l.run=s.course_id and l.learner=e.owner_id
 where s.teacher_id=auth.uid() and s.course_id=(select course from private.paths_course_access) and s.revoked_at is null
 and exists(select from private.paths_teachers t where t.teacher=auth.uid() and t.run=s.course_id)"#,
    ),
    Projection::new(
        "paths_shares",
        r#"select s.id,s.entry_id,s.revision,s.shared_at,s.revoked_at,t.title,p.display_name
 from private.learning_portfolio_shares s left join public.course_runs r on r.id=s.course_id
 left join public.course_templates t on t.id=r.template_id left join public.profiles p on p.id=s.teacher_id
 where s.entry_id in(select id from private.paths_entries)"#,
    ),
    built_view!("paths_files", paths_files()),
    Projection::new(
        "paths_evidence",
        r#"select l.entry_id,l.revision,l.version_id,f.original_name from private.learning_portfolio_evidence l
 join private.learning_portfolio_entries e on e.id=l.entry_id join private.paths_files f on f.id=l.version_id and f.owner_id=e.owner_id
 where e.owner_id=auth.uid() or exists(select from private.paths_shared s where s.entry_id=l.entry_id and s.revision=l.revision)"#,
    ),
    Projection::new(
        "paths_skills",
        r#"select r.id,r.organisation_id,a.staff as manager,a.writable,a.person,a.edition,
 a.staff or exists(select from private.paths_teachers t where t.run=r.id and t.teacher=a.id) as assessor
 from private.paths_available r join private.paths_course_access a on a.course=r.id
 where a.staff or exists(select from private.paths_teachers t where t.run=r.id and t.teacher=a.id)
 or exists(select from private.paths_learners l where l.run=r.id and l.learner=a.id)"#,
    ),
    Projection::new(
        "paths_subject",
        r#"select s.id,s.organisation_id,s.person,s.assessor,s.writable from private.paths_skills s
 join private.paths_learners l on l.run=s.id and l.learner=s.person where s.assessor or s.person=auth.uid()"#,
    ),
    Projection::new(
        "paths_pins",
        "select p.revision,p.framework_id,p.framework_revision from private.lms_course_competency_pins p join private.paths_skills s on s.id=p.run_id",
    ),
    Projection::new(
        "paths_frameworks",
        r#"select h.id,h.archived,h.revision from private.lms_competency_frameworks h
 join private.paths_skills s on s.organisation_id=h.organisation_id where s.manager"#,
    ),
    Projection::new(
        "paths_definitions",
        r#"select d.framework_id,d.revision,d.content from private.lms_competency_framework_revisions d
 join private.lms_competency_frameworks h on h.id=d.framework_id join private.paths_skills s on s.organisation_id=h.organisation_id
 where s.manager or exists(select from private.paths_pins p where p.framework_id=d.framework_id and p.framework_revision=d.revision)"#,
    ),
    Projection::new(
        "paths_decisions",
        r#"select d.pin_revision,d.revision,d.competency_id,d.level_id,d.evidence_note,d.created_at,d.assignment_evidence,d.text_exam_evidence,
 q.id as quiz_id,q.quiz_version,q.score from private.lms_competency_decisions d join private.paths_subject s on s.id=d.run_id and s.person=d.user_id
 left join private.course_quiz_attempts q on q.id=d.quiz_attempt_id"#,
    ),
    Projection::new(
        "paths_exam",
        r#"select e.revision as exam_revision,r.revision as review_revision,e.title,e.questions,r.points from private.course_text_exam_versions e
 join private.paths_subject s on s.id=e.run_id and s.assessor and s.writable join private.course_text_exam_reviews r on r.run_id=s.id and r.learner_id=s.person and r.exam_revision=e.revision
 where e.published_at is not null and r.released_at is not null"#,
    ),
    Projection::new(
        "paths_quiz",
        r#"select q.id,q.score,q.created_at from private.course_quiz_attempts q
 join private.paths_subject s on s.id=q.run_id and s.person=q.user_id and s.assessor and s.writable
 join private.course_quizzes h on h.run_id=s.id and h.version=q.quiz_version
 join private.course_quiz_versions v on v.run_id=h.run_id and v.version=h.version and v.published"#,
    ),
    Projection::new(
        "paths_attempt_history",
        r#"select a.id,a.published_version,d.title,d.rubric,t.team_rubric,t.id as attempt_id,t.attempt_no,r.version,r.state,r.scores
 from private.course_assignments a join private.paths_subject s on s.id=a.run_id and s.assessor and s.writable
 join private.course_assignment_attempts t on t.assignment_id=a.id and ((t.team_id is null and t.user_id=s.person) or exists(select from private.course_assignment_team_members m
 where m.team_id=t.team_id and m.assignment_id=a.id and m.user_id=s.person))
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=t.assignment_version
 left join private.course_assignment_reviews r on r.attempt_id=t.id and r.state<>'draft'"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("path_enrol_","(select writable from private.paths_actor)",&[
 ("program","id","private.learning_programs","id in(select id from private.paths_selected where learner)","select,update(id)"),
 ("org","id","public.organisations","id in(select organisation_id from private.paths_selected) and archived_at is null","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() or id in(select id from private.paths_person)","select,update(id)"),
 ("role","user_id,role","public.user_roles","user_id=auth.uid() or user_id in(select id from private.paths_person)","select,update(user_id)"),
 ("placement","user_id","private.company_participant_memberships","user_id in(select id from private.paths_person) and organisation_id in(select organisation_id from private.paths_selected)","select,update(user_id)"),
 ("run","id","public.course_runs","id in(select run from private.paths_activation)","select,update(id)"),
 ("receipts","run_id","private.course_completion_records","user_id=auth.uid() and run_id in(select run from private.paths_steps) and revoked_at is null","select,update(run_id)"),
 ("members","program_id,user_id","private.learning_program_members","program_id in(select id from private.paths_selected where manager and archived_at is null) and user_id in(select id from private.paths_person)","insert"),
 ("courses","course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version","public.course_enrolments","course_run_id in(select run from private.paths_activation) and user_id in(select id from private.paths_person)","select,insert,update(user_id)"),
 ("rooms","id","public.chat_rooms","course_run_id in(select run from private.paths_activation) and kind='participant_course'","select,update(id)"),
 ("chat","room_id,user_id,removed_at,joined_at","public.chat_members","room_id in(select id from private.path_enrol_rooms) and user_id in(select id from private.paths_person)","select,insert,update(removed_at,joined_at)"),
 ("origins","room_id,user_id,assignment,manual,unknown","private.participant_chat_origins","room_id in(select id from private.path_enrol_rooms) and user_id in(select id from private.paths_person)","select,insert,update(assignment,manual,unknown)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action='learning.program.enrolled' and resource_id in(select id from private.paths_selected where manager)) or (action='course.enrolment.changed' and resource_id in(select run from private.paths_activation)))","insert")
 ])?;

    c.install(
        "path_port_",
        "(select writable and premium from private.paths_course_access)",
        &[
            (
                "entries",
                "id,owner_id,archived_at,deleted_at,state_revision",
                "private.learning_portfolio_entries",
                "owner_id=auth.uid()",
                "select,insert(id,owner_id),update(archived_at,deleted_at,state_revision)",
            ),
            (
                "revisions",
                "entry_id,revision,title,body,reflection",
                "private.learning_portfolio_revisions",
                "entry_id in(select id from private.paths_entries)",
                "select,insert,delete",
            ),
            (
                "evidence",
                "entry_id,revision,version_id",
                "private.learning_portfolio_evidence",
                "entry_id in(select id from private.paths_entries)",
                "select,insert",
            ),
            (
                "shares",
                "id,entry_id,revision,course_id,teacher_id,revoked_at",
                "private.learning_portfolio_shares",
                "entry_id in(select id from private.paths_entries)",
                "select,insert(entry_id,revision,course_id,teacher_id),update(revoked_at)",
            ),
        ],
    )?;

    c.install("path_skill_","exists(select from private.paths_skills where assessor and writable)",&[
 ("course","id","public.course_runs","id in(select id from private.paths_skills)","select,update(id)"),
 ("org","id","public.organisations","id in(select organisation_id from private.paths_skills)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.paths_skills) and enabled and activation","select,update(organisation_id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select j.id from public.jobs j join private.paths_skills s on s.id=j.course_run_id)","select,update(id)"),
 ("profile","id","public.profiles","active and id in(select person from private.paths_subject)","select,update(id)"),
 ("role","user_id","public.user_roles","user_id in(select person from private.paths_subject) and role='participant'","select,update(user_id)"),
 ("placement","user_id","private.company_participant_memberships","(user_id,organisation_id) in(select person,organisation_id from private.paths_subject) and status='active'","select,update(user_id)"),
 ("enrol","user_id","public.course_enrolments","(user_id,course_run_id) in(select person,id from private.paths_subject) and status in ('enrolled','completed')","select,update(user_id)"),
 ("framework","id,organisation_id,revision,archived","private.lms_competency_frameworks","organisation_id in(select organisation_id from private.paths_skills where manager)","select,insert,update(revision,archived)"),
 ("definition","framework_id,revision,content,created_by","private.lms_competency_framework_revisions","created_by=auth.uid() and framework_id in(select id from private.paths_frameworks)","insert"),
 ("pins","run_id,revision,framework_id,framework_revision,created_by","private.lms_course_competency_pins","created_by=auth.uid() and run_id in(select id from private.paths_skills where manager) and framework_id in(select id from private.paths_frameworks)","insert"),
 ("decisions","run_id,pin_revision,user_id,competency_id,revision,level_id,evidence_note,quiz_attempt_id,created_by,assignment_evidence,text_exam_evidence","private.lms_competency_decisions","created_by=auth.uid() and (user_id,run_id) in(select person,id from private.paths_subject)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='competency.framework_archive_changed' and resource_id in(select id from private.paths_frameworks)","insert")
 ])?;
    c.install("path_lock_","(select writable from private.paths_actor)",&[
 ("identity","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("platform","singleton","private.platform_lms_settings","enabled","select,update(singleton)"),
 ("org","id","public.organisations","id=(select org from private.paths_actor) and archived_at is null and id in(select id from private.paths_orgs where manager)","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() or id in(select user_id from private.paths_members where user_id=(select person from private.paths_actor))","select,update(id)"),
 ("role","user_id,role","public.user_roles","user_id=auth.uid() or user_id in(select user_id from private.paths_members where user_id=(select person from private.paths_actor))","select,update(user_id)"),
 ("client","organisation_id","public.client_organisation_memberships","organisation_id=(select org from private.paths_actor) and user_id=auth.uid() and removed_at is null","select,update(organisation_id)"),
 ("placement","user_id","private.company_participant_memberships","user_id=(select person from private.paths_actor) and organisation_id=(select org from private.paths_actor) and (select staff from private.paths_actor)","select,update(user_id)"),
 ("run","id","public.course_runs","organisation_id=(select org from private.paths_actor) and published and archived_at is null and organisation_id in(select id from private.paths_orgs where manager)","select,update(id)")
 ])?;
    c.install("path_write_","(select writable from private.paths_actor)",&[
 ("program","id,organisation_id,title,description,sequential,version,archived_at,path_rules","private.learning_programs","id=(select program from private.paths_actor) and organisation_id in(select id from private.paths_orgs where manager)","select,insert,update(title,description,sequential,version,archived_at,path_rules)"),
 ("steps","program_id,course_id,title,position,curriculum_course_id","private.learning_program_courses","program_id in(select id from private.paths_selected where manager)","select,insert,delete"),
 ("curricula","program_id,revision,curriculum","private.learning_program_curriculum_revisions","program_id in(select id from private.paths_selected where manager)","insert"),
 ("member","program_id,user_id","private.learning_program_members","program_id in(select id from private.paths_selected where manager) and user_id=(select person from private.paths_actor)","select,update(user_id)"),
 ("exceptions","program_id,user_id,position,revision,active,reason,decided_by","private.learning_program_path_exceptions","program_id in(select id from private.paths_selected where manager) and user_id=(select person from private.paths_actor) and (select staff from private.paths_actor)","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.paths_selected where manager) and action in ('learning.program.saved','learning.program.prerequisite_changed','learning.program.curriculum_changed','learning.program.prerequisite_exception')","insert")
 ])
}

fn paths_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    let shares = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "paths_shared"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_portfolio_evidence"),
                "x",
                Expr::col(("x", "entry_id"))
                    .equals(("s", "entry_id"))
                    .and(Expr::col(("x", "revision")).equals(("s", "revision"))),
            )
            .and_where(Expr::col(("s", "owner_id")).equals(("d", "owner_id")))
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("v", "id"), ("v", "original_name"), ("d", "owner_id")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("u", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(crate::file_receipts::accepted(Expr::col(("a", "edition"))))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "id")).or(shares))
        .take()
}
