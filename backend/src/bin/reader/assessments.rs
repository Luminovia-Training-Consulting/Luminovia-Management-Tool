//! An answer key is never part of a learner projection. The quiz draft
//! validator needs only option counts and the actor's current draw.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "assessment_course",
        "select * from private.materials_course where premium",
    ),
    Projection::new(
        "assessment_questions",
        "select q.id,q.created_at,q.body,q.answer,q.version from private.course_questions q join private.assessment_course a on a.id=q.run_id and a.edition='internal'",
    ),
    Projection::new(
        "assessment_bank",
        r#"select h.id,h.revision,h.author_id=auth.uid() as own,r.content,r.topic,r.difficulty,r.archived,i.attribution
 from private.course_bank_questions h join private.assessment_course a on a.organisation_id=h.organisation_id and a.staff
 join private.course_bank_question_revisions r on r.question_id=h.id and r.revision=h.revision
 left join private.lms_h5p_question_imports i on i.question_id=h.id"#,
    ),
    Projection::new(
        "assessment_sources",
        r#"select r.question_id,r.revision,r.content from private.course_bank_question_revisions r
 join private.course_bank_questions h on h.id=r.question_id join private.assessment_course a on a.staff and a.organisation_id=h.organisation_id
 where (r.revision=h.revision and not r.archived) or exists(select from private.course_quiz_bank_sources s
 join private.course_quizzes q on q.run_id=s.run_id and q.version=s.quiz_version
 where s.run_id=a.id and s.question_id=r.question_id and s.question_revision=r.revision)"#,
    ),
    Projection::new(
        "assessment_quiz_shape",
        r#"select v.version,v.max_attempts,b.draw_count,q.pos question_ordinal,o.pos option_ordinal,
 (select s.starts_at from public.course_sessions s where s.course_run_id=a.id order by s.starts_at limit 1) starts_at
 from private.assessment_course a join private.course_quizzes h on h.run_id=a.id
 join private.course_quiz_versions v on v.run_id=h.run_id and v.version=h.version and v.published
 left join private.course_quiz_pool_blueprints b on b.run_id=a.id and b.quiz_version=v.version
 cross join lateral jsonb_array_elements(v.questions) with ordinality q(item,pos)
 left join lateral jsonb_array_elements(q.item->'options') with ordinality o(item,pos) on true
 where a.learner and current_setting('request.path',true) in ('/rpc/start_course_quiz_pool','/rpc/save_course_quiz_draft')"#,
    ),
    Projection::new(
        "assessment_accepted",
        r#"select t.quiz_version,t.passed from private.course_quiz_attempts t
 join private.assessment_course a on a.learner and a.id=t.run_id where t.user_id=auth.uid()"#,
    ),
    Projection::new(
        "assessment_clock",
        r#"select x.run_id,x.starts_at,x.ends_at,x.published_at,s.required
 from private.course_timed_exams x join private.course_exam_settings s using(run_id)
 join private.assessment_course a on a.id=x.run_id and a.learner"#,
    ),
    Projection::new(
        "assessment_own_allowances",
        "select t.revision,t.extra_minutes from private.course_exam_time_revisions t
 join private.assessment_clock a on a.run_id=t.run_id where t.participant_id=auth.uid()",
    ),
    Projection::new(
        "assessment_files",
        r#"select v.id,d.id as document_id from public.document_versions v
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 where v.status='clean' and v.sha256 is not null and current_setting('request.path',true) in ('/rpc/submit_course_exam','/rpc/reserve_course_exam_submission')
 and exists(select from private.assessment_course a where a.learner and
 (exists(select from private.course_submissions i where i.run_id=a.id and i.version_id=v.id and i.is_exam and i.withdrawn_at is null
 and v.uploaded_by=auth.uid() and d.owner_id=auth.uid() and d.current_version_id=v.id and d.status='clean' and v.sha256=i.expected_sha256)
 or exists(select from private.course_exam_documents p where p.run_id=a.id and p.version_id=v.id and p.audience='students' and p.removed_at is null)))
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in(d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)"#,
    ),
    Projection::new(
        "assessment_papers",
        r#"select p.id from private.course_exam_documents p join private.assessment_course a on a.id=p.run_id and a.learner
 join private.assessment_files f on f.id=p.version_id join public.document_versions v on v.id=p.version_id
 where p.removed_at is null and p.audience='students' and not exists(select from public.document_versions other
 join private.course_exam_documents next on next.version_id=other.id and next.run_id=p.run_id and next.audience='students'
 where other.document_id=v.document_id and other.version>v.version)"#,
    ),
    Projection::new(
        "assessment_upload",
        r#"select f.id,f.document_id from private.assessment_files f join private.course_submissions i on i.version_id=f.id
 join private.assessment_course a on a.id=i.run_id and a.learner join public.document_versions v on v.id=f.id
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id
 where i.is_exam and i.withdrawn_at is null and v.uploaded_by=auth.uid() and d.owner_id=auth.uid() and d.status='clean' and v.sha256=i.expected_sha256"#,
    ),
    Projection::new(
        "assessment_text_roster",
        r#"select e.user_id,p.display_name,e.status,
 p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant') and
 exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=a.organisation_id and m.status='active') eligible
 from private.assessment_course a join public.course_enrolments e on e.course_run_id=a.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id where a.staff or e.user_id=auth.uid()"#,
    ),
    Projection::new(
        "assessment_time_history",
        r#"select t.participant_id learner_id,t.participant_id=auth.uid() own,null::integer exam_revision,t.revision,t.extra_minutes
 from private.course_exam_time_revisions t join private.assessment_course a on a.id=t.run_id
 join private.assessment_text_roster p on p.user_id=t.participant_id
 union all
 select t.learner_id,t.learner_id=auth.uid(),t.exam_revision,t.revision,t.extra_minutes
 from private.course_text_exam_time_revisions t join private.assessment_course a on a.id=t.run_id
 join private.assessment_text_roster p on p.user_id=t.learner_id"#,
    ),
    Projection::new(
        "assessment_text_exams",
        r#"select v.revision,v.title,v.opens_at,v.closes_at,v.pass_percent,v.second_reviewer_required,v.published_at,
 case when a.staff or statement_timestamp()>=v.opens_at then v.questions end questions
 from private.course_text_exam_versions v join private.assessment_course a on a.id=v.run_id
 where a.staff or v.published_at is not null"#,
    ),
    Projection::new(
        "assessment_text_attempts",
        r#"select t.exam_revision,t.learner_id,t.revision,t.answers,t.submitted_at,p.display_name,
 exists(select from private.assessment_text_roster u where u.user_id=t.learner_id and u.eligible) eligible
 from private.course_text_exam_attempts t join private.assessment_course a on a.id=t.run_id
 join public.profiles p on p.id=t.learner_id join private.assessment_text_exams v on v.revision=t.exam_revision
 where (a.learner and t.learner_id=auth.uid() and statement_timestamp()>=v.opens_at)
 or (a.staff and t.learner_id<>auth.uid() and t.submitted_at is not null and
 (a.manager or exists(select from private.assessment_text_roster u where u.user_id=t.learner_id and u.eligible)))"#,
    ),
    Projection::new(
        "assessment_review_versions",
        r#"select r.run_id,r.exam_revision,r.learner_id,r.revision
 from private.course_text_exam_reviews r join private.assessment_course a on a.id=r.run_id
 join private.assessment_text_attempts t on t.learner_id=r.learner_id and t.exam_revision=r.exam_revision and t.submitted_at is not null
 where (a.staff and r.learner_id<>auth.uid()) or (r.learner_id=auth.uid() and r.released_at is not null)
"#,
    ),
    Projection::new(
        "assessment_review_current",
        r#"select r.exam_revision,r.learner_id,r.revision,r.points,r.feedback,r.released_at,r.assessed_by=auth.uid() as mine
 from private.course_text_exam_reviews r join private.assessment_review_versions v using(run_id,exam_revision,learner_id,revision)
 where not exists(select from private.course_text_exam_reviews n where n.run_id=r.run_id
 and n.exam_revision=r.exam_revision and n.learner_id=r.learner_id and n.revision>r.revision
 and (n.learner_id<>auth.uid() or n.released_at is not null))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("assess_lock_","exists(select from private.assessment_course where writable) and current_setting('request.path',true) in
 ('/rpc/course_h5p_question_import','/rpc/course_h5p_collection_import','/rpc/report_course_xapi_delivery','/rpc/course_question_bank_action','/rpc/start_course_quiz_pool','/rpc/save_course_quiz_draft','/rpc/submit_course_exam','/rpc/course_text_exam_action')",&[
 ("installation","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("run","id","public.course_runs","id in(select id from private.assessment_course)","select,update(id)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("company","id","public.organisations","id in(select organisation_id from private.assessment_course)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.assessment_course) and enabled and activation","select,update(organisation_id)"),
 ("account","id","auth.users","id=auth.uid() and email_confirmed_at is not null","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("learners","user_id","private.company_participant_memberships","user_id=auth.uid() and status='active' and organisation_id in(select organisation_id from private.assessment_course)","select,update(user_id)"),
 ("jobs","id","public.jobs","course_run_id in(select id from private.assessment_course) and id in(select job_id from public.job_claims where lecturer_id=auth.uid() and status='confirmed')","select,update(id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select id from private.assess_lock_jobs)","select,update(id)"),
 ("enrolled","user_id,status","public.course_enrolments","user_id=auth.uid() and status in ('enrolled','completed') and course_run_id in(select id from private.assessment_course where learner)","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((resource_id in(select id from private.assessment_course) and (action='course_exam.submitted' or action like 'course.text_exam.%')) or (resource_id in(select id from private.assessment_bank) and action in ('course.question_bank.save','course.question_bank.set_archived')))","insert"),
 ])?;
    c.install("assess_bank_","current_setting('request.path',true)='/rpc/course_question_bank_action' and exists(select from private.assessment_course where staff and writable)",&[
 ("head","id,organisation_id,author_id,revision","private.course_bank_questions","organisation_id in(select organisation_id from private.assessment_course) and (author_id=auth.uid() or (select manager from private.assessment_course))","select,insert,update(revision)"),
 ("source","id","private.course_bank_questions","organisation_id in(select organisation_id from private.assessment_course)","select,update(id)"),
 ("items","question_id,revision,content,topic,difficulty,archived,created_by","private.course_bank_question_revisions","created_by=auth.uid() and question_id in(select id from private.assess_bank_head)","insert"),
 ("quiz","run_id,version","private.course_quizzes","run_id in(select id from private.assessment_course)","select,insert,update(version)"),
 ("versions","run_id,version,questions,pass_percent,max_attempts,published","private.course_quiz_versions","run_id in(select id from private.assessment_course)","insert"),
 ("links","run_id,quiz_version,position,question_id,question_revision","private.course_quiz_bank_sources","run_id in(select id from private.assessment_course) and question_id in(select id from private.assess_bank_source)","insert"),
 ("pool","run_id,quiz_version,draw_count","private.course_quiz_pool_blueprints","run_id in(select id from private.assessment_course)","insert"),
 ])?;
    c.install("assess_own_","current_setting('request.path',true) in ('/rpc/start_course_quiz_pool','/rpc/save_course_quiz_draft')",&[
 ("draw","run_id,quiz_version,user_id,attempt_number,request_id,positions","private.course_quiz_pool_draws","user_id=auth.uid() and run_id in(select id from private.assessment_course where learner and writable)","select,insert(run_id,quiz_version,user_id,attempt_number,positions)"),
 ("draft","run_id,quiz_version,user_id,attempt_number,revision,request_id,answers","private.course_quiz_answer_drafts","user_id=auth.uid() and run_id in(select id from private.assessment_course where learner and writable)","select,insert,update(revision,answers)"),
 ])?;
    c.install("assess_exam_","current_setting('request.path',true)='/rpc/submit_course_exam'",&[
 ("doc","id","public.documents","id in(select document_id from private.assessment_upload)","select,update(id)"),
 ("file","id","public.document_versions","id in(select id from private.assessment_upload)","select,update(id)"),
 ("results","run_id,participant_id,submitted_version_id,submitted_at","private.course_exam_results","participant_id=auth.uid() and run_id in(select id from private.assessment_course where learner and writable)","select,insert"),
 ])?;
    written(c)
}
fn written(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("assess_text_","current_setting('request.path',true)='/rpc/course_text_exam_action' and exists(select from private.assessment_course where writable)",&[
 ("papers","run_id,revision,title,opens_at,closes_at,pass_percent,questions,second_reviewer_required,published_at","private.course_text_exam_versions",
 "run_id in(select id from private.assessment_course where manager or (teacher and edition='internal'))","select,insert,update(published_at)"),
 ("attempt","run_id,exam_revision,learner_id,revision,answers,submitted_at","private.course_text_exam_attempts",
 "learner_id=auth.uid() and run_id in(select id from private.assessment_course where learner)","select,insert,update(revision,answers,submitted_at)"),
 ("subjects","id","public.profiles","id in(select user_id from private.assessment_text_roster where eligible) and (select staff from private.assessment_course)","select,update(id)"),
 ("participant","user_id","public.user_roles","user_id in(select id from private.assess_text_subjects) and role='participant'","select,update(user_id)"),
 ("member","user_id","private.company_participant_memberships","user_id in(select id from private.assess_text_subjects) and status='active' and organisation_id in(select organisation_id from private.assessment_course)","select,update(user_id)"),
 ("course","user_id,status","public.course_enrolments","user_id in(select id from private.assess_text_subjects) and course_run_id in(select id from private.assessment_course) and status in ('enrolled','completed')","select,update(user_id)"),
 ("time","run_id,exam_revision,learner_id,revision,extra_minutes","private.course_text_exam_time_revisions",
 "run_id in(select id from private.assessment_course where manager) and learner_id in(select user_id from private.assess_text_course where status='enrolled')","insert"),
 ("submitted","learner_id,exam_revision","private.course_text_exam_attempts",
 "learner_id<>auth.uid() and submitted_at is not null and run_id in(select id from private.assessment_course where staff)","select,update(learner_id)"),
 ("review","run_id,exam_revision,learner_id,revision,points,feedback,assessed_by,released_at,released_by","private.course_text_exam_reviews",
 "learner_id<>auth.uid() and run_id in(select id from private.assessment_course where staff)
 and (learner_id,exam_revision) in(select learner_id,exam_revision from private.assess_text_submitted)","select,insert,update(released_at,released_by)"),
 ])
}
