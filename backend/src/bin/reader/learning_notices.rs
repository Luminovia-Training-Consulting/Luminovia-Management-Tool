//! Notification grants use the exact saved LMS row and its current authorized
//! course scope. Recipient groups carry only identifiers.
use super::{Projection, commands::Commands};
#[path = "learning_notices/hooks.rs"]
mod hooks;
pub(super) use hooks::{install, trigger_pins};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "learning_notice_request",
        r#"select a.id actor,i.edition='internal' internal,
 coalesce(i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp()
 and statement_timestamp()<i.expires_at,false) licensed,
 current_setting('request.path',true) route,
 current_setting('luminovia.learning_notice_kind',true) kind,
 nullif(current_setting('luminovia.learning_notice_run',true),'')::uuid run_id,
 nullif(current_setting('luminovia.learning_notice_row',true),'')::uuid row_id,
 nullif(current_setting('luminovia.learning_notice_resource',true),'')::uuid resource_id,
 nullif(current_setting('luminovia.learning_notice_person',true),'')::uuid person,
 nullif(current_setting('luminovia.learning_notice_revision',true),'')::integer revision,
 current_setting('luminovia.learning_notice_qualifier',true) qualifier
 from private.reader_identity a cross join private.reader_installation i
 where a.operational or a.participant"#,
    ),
    Projection::new(
        "learning_notice_scope",
        r#"select a.*, r.organisation_id,
 case when a.internal then i.enabled and exists(select from private.company_premium_settings p
 join public.organisations o on o.id=p.organisation_id and o.archived_at is null
 where p.organisation_id=r.organisation_id and p.enabled and p.activation)
 else a.licensed and a.kind in ('course_resource_shared','course_attendance_updated','course_completion_issued','course_completion_revoked') end workspace_enabled
 from private.learning_notice_request a join public.course_runs r on r.id=a.run_id
 cross join private.reader_installation i where a.resource_id is not null and (
 (a.route in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and exists(select from private.ws_writer w where w.id=a.run_id and w.actor=a.actor and (
 (a.kind='course_preparation_updated' and w.operation='preparation_toggle' and w.staff)
 or (a.kind='course_question' and w.operation='question' and w.premium and (w.staff or w.learner))
 or (a.kind='course_answer' and w.operation='answer' and w.premium and w.staff)
 or (a.kind='course_resource_shared' and w.operation='resource_share' and (w.staff or w.client))
 or (a.kind='course_quiz_published' and w.operation='quiz_config' and w.premium and w.staff)
 or (a.kind='course_attendance_updated' and w.operation='attendance_verify' and w.premium and w.staff and w.session_key=a.row_id and w.subject=a.person)
 or (a.kind='course_completion_issued' and w.operation='completion_issue' and w.premium and w.learner)
 or (a.kind='course_completion_revoked' and w.operation='completion_revoke' and w.premium and w.staff))))
 or (a.route in ('/rpc/save_course_session_attendance','/rpc/import_course_session_attendance')
 and a.kind='course_attendance_updated' and exists(select from private.att_session s
 where s.run_id=a.run_id and s.id=a.row_id and s.user_key=a.person))
 or (a.route='/rpc/course_question_bank_action' and a.kind='course_quiz_published'
 and exists(select from private.assessment_course s where s.id=a.run_id and s.staff and s.writable))
 or (a.route='/rpc/course_text_exam_action' and a.kind='course_text_exam_graded'
 and exists(select from private.assessment_course s where s.id=a.run_id and s.staff and s.writable))
 or (a.route='/rpc/course_weighted_gradebook_command' and a.kind='course_weighted_grade_released'
 and exists(select from private.grading_subject s where s.run=a.run_id and s.user_id=a.person and s.assessor and s.writable))
 or (a.kind='academy_course_enrolled' and not a.internal and a.licensed and (
 (a.route='/rpc/manage_course_enrolment' and exists(select from private.enrol_target s where s.id=a.run_id and s.person=a.person))
 or (a.route='/rpc/assign_company_participant_courses' and r.archived_at is null
 and exists(select from private.participant_target s where s.org=r.organisation_id and s.target=a.person
 and r.id=any(nullif(current_setting('luminovia.participant_runs',true),'')::uuid[])))))
 or (a.route='/rpc/course_assignment_action' and a.kind='course_assignment_published' and (a.internal or a.licensed)
 and exists(select from private.coursework_scope s where s.id=a.run_id and s.task=a.resource_id and s.writable and (s.staff or s.editor))))"#,
    ),
    Projection::new(
        "learning_notice_workspace_facts",
        r#"select a.*,x.only_user,x.staff,x.clients,x.learners
 from private.learning_notice_scope a join lateral (
 select null::uuid only_user,true staff,p.client_visible clients,false learners
 from private.course_preparation_items p where a.kind='course_preparation_updated'
 and p.run_id=a.run_id and p.id=a.resource_id and p.id=a.row_id and p.updated_by=a.actor
 union all
 select case when a.kind='course_answer' then q.author_id end,a.kind='course_question',false,false
 from private.course_questions q where a.kind in ('course_question','course_answer') and q.run_id=a.run_id and q.id=a.resource_id
 and ((a.kind='course_question' and q.author_id=a.actor) or (a.kind='course_answer' and q.id=a.row_id and q.answered_by=a.actor))
 union all
 select null,true,r.audience in ('client','all'),r.audience in ('participants','all') from private.course_resources r
 where a.kind='course_resource_shared' and r.run_id=a.run_id and r.id=a.resource_id and r.version_id=a.row_id and r.audience=a.qualifier and r.removed_at is null
 union all
 select null,false,false,true from private.course_quizzes q
 join private.course_quiz_versions v on (v.run_id,v.version)=(q.run_id,q.version) and v.published
 where a.kind='course_quiz_published' and q.run_id=a.run_id and a.resource_id=q.run_id and v.version=a.revision
 union all
 select m.user_id,false,false,false from public.course_sessions s
 join private.course_attendance m on m.session_id=s.id and m.user_id=a.person
 where a.kind='course_attendance_updated' and s.course_run_id=a.run_id and s.id=a.resource_id and s.id=a.row_id
 union all
 select r.user_id,false,false,false from private.course_completion_records r
 where r.run_id=a.run_id and r.id=a.resource_id and (
 (a.kind='course_completion_issued' and r.revoked_at is null and r.user_id=a.actor)
 or (a.kind='course_completion_revoked' and r.revoked_at is not null and r.id=a.row_id and r.revoked_by=a.actor))
 ) x on true where a.workspace_enabled"#,
    ),
    Projection::new(
        "learning_notice_recipients",
        r#"select p.id user_id,a.kind,a.resource_id
 from private.learning_notice_workspace_facts a join lateral (
 select a.only_user user_id where a.only_user is not null
 union select e.user_id from public.course_enrolments e where a.learners and e.course_run_id=a.run_id and e.status in ('enrolled','completed')
 union select c.lecturer_id from public.job_claims c join public.jobs j on j.id=c.job_id
 where a.staff and j.course_run_id=a.run_id and c.status='confirmed'
 and exists(select from public.user_roles u where u.user_id=c.lecturer_id and u.role in ('lecturer','senior_lecturer'))
 union select m.user_id from public.client_organisation_memberships m
 join public.user_roles u on u.user_id=m.user_id and u.role='client'
 where a.clients and m.organisation_id=a.organisation_id and m.removed_at is null and (not a.internal or not exists(
 select from public.client_organisation_memberships other join public.organisations org on org.id=other.organisation_id and org.archived_at is null
 where other.user_id=m.user_id and other.removed_at is null offset 1 limit 1))
 ) x on true join public.profiles p on p.id=x.user_id and p.active
 where p.id<>a.actor or (a.kind='course_completion_issued' and not a.internal)
 union all select t.user_id,a.kind,a.resource_id from private.learning_notice_scope a
 join private.course_weighted_releases t on t.run_id=a.run_id and t.user_id=a.person and t.revision=a.revision and t.released_by=a.actor
 where a.kind='course_weighted_grade_released' and a.resource_id=a.run_id
 union all select t.learner_id,a.kind,a.resource_id from private.learning_notice_scope a
 join private.course_text_exam_reviews t on t.run_id=a.run_id and t.learner_id=a.person and t.revision=a.revision
 and t.exam_revision::text=a.qualifier and t.released_by=a.actor and t.released_at is not null
 where a.kind='course_text_exam_graded' and a.resource_id=a.run_id
 union all select e.user_id,a.kind,a.resource_id from private.learning_notice_scope a
 join public.course_enrolments e on e.course_run_id=a.run_id and e.user_id=a.person and e.status='enrolled'
 where a.kind='academy_course_enrolled' and a.resource_id=a.run_id
 union all select e.user_id,a.kind,a.resource_id from private.learning_notice_scope a
 join private.course_assignments t on t.run_id=a.run_id and t.id=a.resource_id and t.id=a.row_id and t.published_version is not null
 join public.course_runs r on r.id=a.run_id and r.archived_at is null
 join public.course_enrolments e on e.course_run_id=a.run_id and e.status='enrolled' and e.user_id<>a.actor
 join public.profiles p on p.id=e.user_id and p.active
 join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join auth.users account on account.id=e.user_id and account.email_confirmed_at is not null
 join private.notification_preferences pref on pref.user_id=e.user_id and pref.job_updates
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id and m.status='active'
 where a.kind='course_assignment_published'"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("learning_notice_","exists(select from private.learning_notice_scope)",&[
        ("write","user_id,kind,resource_id,created_at,read_at","public.notifications",
        "(user_id,kind,resource_id) in(select user_id,kind,resource_id from private.learning_notice_recipients)",
        "select,insert(user_id,kind,resource_id),update(created_at,read_at)"),
    ])
}
