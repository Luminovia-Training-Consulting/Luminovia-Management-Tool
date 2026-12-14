//! Gradebook operations share the existing course and active participant scope.
//! Current published grades and unpublished reviews use separate projections.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "grading_people",
        r#"select e.course_run_id as run,e.user_id,e.status,p.display_name,s.assessor,s.manager,s.person,s.writable
 from private.paths_skills s join public.course_enrolments e on e.course_run_id=s.id
 join public.profiles p on p.id=e.user_id
 where e.status in ('enrolled','completed') and (s.assessor or e.user_id=auth.uid())
 and (s.manager or exists(select from private.paths_learners l where l.learner=e.user_id and l.run=s.id)
 or (s.assessor and s.writable and current_setting('request.path',true)='/rpc/course_weighted_gradebook_command' and e.user_id=s.person and e.user_id<>auth.uid()))"#,
    ),
    Projection::new(
        "grading_subject",
        "select run,user_id,assessor,writable from private.grading_people where person=user_id",
    ),
    Projection::new(
        "grading_revisions",
        r#"select g.user_id,g.revision,g.attempt_id,g.quiz_version,g.source_score,g.source_passed,g.policy_version,g.grade_percent,g.grade_label,g.created_at,
 g.correction_reason is not null as corrected,case when e.assessor then g.correction_reason end as reason
 from private.course_gradebook_revisions g join private.grading_people e on e.run=g.run_id and e.user_id=g.user_id"#,
    ),
    Projection::new(
        "grading_policies",
        "select p.version,p.scheme,p.bands,p.created_at from private.course_gradebook_policies p join private.paths_skills s on s.id=p.run_id and s.assessor",
    ),
    Projection::new(
        "grading_attempts",
        r#"select a.id,a.quiz_version,a.score,a.passed,a.created_at,a.user_id from private.course_quiz_attempts a
 join private.grading_people e on e.run=a.run_id and e.user_id=a.user_id and e.assessor
 join private.course_quizzes h on h.run_id=a.run_id and h.version=a.quiz_version
 join private.course_quiz_versions v on v.run_id=h.run_id and v.version=h.version and v.published"#,
    ),
    Projection::new(
        "grading_exams",
        "select e.revision,e.questions,e.pass_percent from private.course_text_exam_versions e join private.paths_skills s on s.id=e.run_id and s.assessor where e.published_at is not null",
    ),
    Projection::new(
        "grading_submissions",
        r#"select a.learner_id,a.exam_revision,a.submitted_at,l.display_name from private.course_text_exam_attempts a
 join private.paths_skills s on s.id=a.run_id and s.assessor join private.paths_learners l on l.run=a.run_id and l.learner=a.learner_id
 where a.submitted_at is not null and a.learner_id<>auth.uid()"#,
    ),
    Projection::new(
        "grading_scores",
        r#"select r.learner_id,r.exam_revision,r.revision,r.points,r.released_at
 from private.course_text_exam_reviews r join private.grading_people g on g.run=r.run_id and g.user_id=r.learner_id and g.assessor
 where r.released_at is not null"#,
    ),
    Projection::new(
        "grading_policy",
        r#"select p.version,p.threshold,p.missing_required,p.separate_reviewer,p.items,p.categories,p.created_at
 from private.course_weighted_policies p join private.paths_skills s on s.id=p.run_id and s.assessor"#,
    ),
    Projection::new(
        "grading_sources",
        r#"select a.id,d.title from private.course_assignments a join private.paths_skills s on s.id=a.run_id and s.assessor
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=a.published_version"#,
    ),
    Projection::new(
        "grading_exemptions",
        r#"select x.policy_version,x.item_key,x.revision,x.excused,x.reason from private.course_weighted_exemptions x
 join private.grading_subject s on s.run=x.run_id and s.user_id=x.user_id and s.assessor"#,
    ),
    Projection::new(
        "grading_reviews",
        r#"select r.revision,r.policy_version,r.prior_release,r.fingerprint,r.reviewed_at,r.reviewed_by=auth.uid() as own_review,r.reason
 from private.course_weighted_reviews r join private.grading_subject s on s.run=r.run_id and s.user_id=r.user_id and s.assessor"#,
    ),
    Projection::new(
        "grading_releases",
        r#"select g.revision,g.released_at,r.snapshot-'basis' as result,case when s.assessor then r.reason end as reason
 from private.course_weighted_releases g join private.grading_subject s on s.run=g.run_id and s.user_id=g.user_id
 join private.course_weighted_reviews r on r.run_id=g.run_id and r.user_id=g.user_id and r.revision=g.review_revision"#,
    ),
    Projection::new(
        "grading_timed",
        r#"select e.version,r.score from private.course_timed_exams e join private.grading_subject s on s.run=e.run_id and s.assessor
 join private.course_exam_results r on r.run_id=e.run_id and r.participant_id=s.user_id where e.published_at is not null and r.score is not null"#,
    ),
    Projection::new(
        "grading_work",
        r#"select a.id,t.id as attempt_id,t.assignment_version,t.team_rubric,d.rubric,r.version,r.state,r.scores
 from private.course_assignments a join private.grading_subject s on s.run=a.run_id and s.assessor
 join lateral(select x.id,x.assignment_version,x.team_rubric from private.course_assignment_attempts x where x.assignment_id=a.id and
 ((x.team_id is null and x.user_id=s.user_id) or exists(select from private.course_assignment_team_members m
 join private.paths_learners l on l.run=s.run and l.learner=m.user_id where m.assignment_id=x.assignment_id and m.team_id=x.team_id and m.user_id=s.user_id))
 order by x.attempt_no desc limit 1) t on true
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=t.assignment_version
 left join lateral(select v.version,v.state,v.scores from private.course_assignment_reviews v where v.attempt_id=t.id and v.state<>'draft' order by v.version desc limit 1) r on true"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("grading_write_","exists(select from private.paths_skills where assessor and writable) and current_setting('request.path',true)='/rpc/course_weighted_gradebook_command'",&[
 ("policy","run_id,version,threshold,missing_required,separate_reviewer,items,created_by,categories","private.course_weighted_policies","created_by=auth.uid() and run_id in(select id from private.paths_skills)","insert"),
 ("enrolment","course_run_id,user_id","public.course_enrolments","user_id<>auth.uid() and (course_run_id,user_id) in(select run,user_id from private.grading_subject)","select,update(user_id)"),
 ("exemption","run_id,user_id,policy_version,item_key,revision,excused,reason,created_by","private.course_weighted_exemptions","created_by=auth.uid() and user_id<>auth.uid() and (run_id,user_id) in(select run,user_id from private.grading_subject)","insert"),
 ("review","run_id,user_id,revision,policy_version,prior_release,fingerprint,snapshot,reason,reviewed_by","private.course_weighted_reviews","reviewed_by=auth.uid() and user_id<>auth.uid() and (run_id,user_id) in(select run,user_id from private.grading_subject)","insert"),
 ("release","run_id,user_id,revision,review_revision,released_by","private.course_weighted_releases","released_by=auth.uid() and user_id<>auth.uid() and (run_id,user_id) in(select run,user_id from private.grading_subject)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.paths_skills) and action in ('course.weighted_policy_saved','course.weighted_grade_exempt','course.weighted_grade_review','course.weighted_grade_release')","insert")
 ])
}
