//! Access-filtered source rows. No aggregate or status calculation in the views.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "learning_actor",
        r#"select p.time_zone,exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as personal,
 exists(select from private.reader_grants where permission='courses.manage') as staff from public.profiles p
 cross join private.installation_identity i left join private.platform_lms_settings s on s.singleton=i.singleton
 where p.id=auth.uid() and (select operational from private.reader_identity) and (i.edition<>'internal' or s.enabled)"#,
    ),
    Projection::new(
        "learning_organisations",
        r#"select o.id,o.name,i.edition,
 exists(select from private.reader_lms_clients x where x.organisation_id=o.id) as company
 from public.organisations o cross join private.installation_identity i
 where o.archived_at is null and exists(select from private.learning_actor)
 and ((i.edition='internal' and exists(select from private.company_premium_settings s
 where s.organisation_id=o.id and s.enabled and s.activation))
 or (i.edition<>'internal' and exists(select from private.installation_identity c
 join private.academy_course_access a using(installation_id)
 join private.installation_verified_licence l using(installation_id)
 where c.edition<>'internal' and l.starts_at<=statement_timestamp() and statement_timestamp()<l.grace_until
 and l.terms->>'release_commit'=a.release_commit
 and l.terms->'modules' is distinct from '["lms-standard"]'::jsonb)))"#,
    ),
    Projection::new(
        "learning_teachers",
        r#"select j.course_run_id from public.jobs j
 join public.job_claims c on c.job_id=j.id join public.course_runs r on r.id=j.course_run_id
 join private.learning_organisations o on o.id=r.organisation_id
 where c.status='confirmed' and c.lecturer_id=auth.uid()
 and exists(select from private.learning_actor where personal)
 and not exists(select from private.company_lecturer_blocks b
 where b.organisation_id=o.id and b.lecturer_id=c.lecturer_id and b.blocked)
 and (o.edition='internal' or exists(select from private.academy_course_instructors t
 where t.course_id=r.id and t.instructor_id=c.lecturer_id and t.claim_id=c.id and t.released_at is null))"#,
    ),
    Projection::new(
        "learning_clients",
        r#"select o.id,o.name,o.company
 from private.learning_organisations o cross join private.learning_actor a where a.staff or o.company"#,
    ),
    Projection::new(
        "learning_runs",
        r#"select r.id,r.organisation_id,r.published,r.archived_at,r.created_at,t.title,first_slot.starts_at as first_start,
 a.staff,teacher.assigned as teacher,o.company,exists(select from private.reader_customer_runs cr where cr.id=r.id) as customer_visible,
 case when a.staff or o.company or exists(select from private.reader_customer_runs cr where cr.id=r.id) then o.name end as organisation,
 case when a.staff or o.company or exists(select from private.reader_customer_runs cr where cr.id=r.id) then cl.name end as class_name
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 join private.learning_organisations o on o.id=r.organisation_id cross join private.learning_actor a
 cross join lateral (select exists(select from private.learning_teachers x where x.course_run_id=r.id) as assigned) teacher
 left join lateral (select starts_at from public.course_sessions where course_run_id=r.id order by starts_at limit 1) first_slot on true
 left join private.course_class_assignments link on link.course_id=r.id and link.organisation_id=o.id
 left join private.course_classes cl on cl.id=link.class_id and cl.organisation_id=o.id
 where a.staff or (r.archived_at is null and (o.company or teacher.assigned))"#,
    ),
    Projection::new(
        "learning_slots",
        r#"select s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s
 join private.learning_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "learning_roster",
        r#"select e.course_run_id,e.user_id,e.status,r.staff,r.teacher
 from public.course_enrolments e join private.learning_runs r on r.id=e.course_run_id
 where e.status in ('enrolled','completed') and exists(select from public.profiles p
 join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id
 where p.id=e.user_id and p.active and m.organisation_id=r.organisation_id and m.status='active')"#,
    ),
    Projection::new(
        "learning_certificates",
        r#"select c.run_id from private.course_completion_records c
 join private.learning_roster e on e.course_run_id=c.run_id and e.user_id=c.user_id where c.revoked_at is null"#,
    ),
    Projection::new(
        "learning_marks",
        r#"select s.course_run_id,s.ends_at,m.register_status,m.state
 from public.course_sessions s join private.course_attendance m on m.session_id=s.id
 join private.learning_roster e on e.course_run_id=s.course_run_id and e.user_id=m.user_id"#,
    ),
    Projection::new(
        "learning_quizzes",
        r#"select q.run_id,q.user_id,q.score,q.passed from private.course_quiz_attempts q
 join private.learning_roster e on e.course_run_id=q.run_id and e.user_id=q.user_id where e.staff or e.teacher"#,
    ),
    Projection::new(
        "learning_grades",
        r#"select e.course_run_id as run_id,g.grade_percent from private.learning_roster e
 cross join lateral (select grade_percent from private.course_gradebook_revisions
 where run_id=e.course_run_id and user_id=e.user_id order by revision desc limit 1) g where e.staff or e.teacher"#,
    ),
    Projection::new(
        "learning_submissions",
        r#"select a.run_id,t.user_id,v.state from private.course_assignments a
 join private.course_assignment_attempts t on t.assignment_id=a.id
 join private.learning_roster e on e.course_run_id=a.run_id and e.user_id=t.user_id
 left join lateral (select state from private.course_assignment_reviews
 where attempt_id=t.id and state<>'draft' order by version desc limit 1) v on true where e.staff or e.teacher"#,
    ),
    Projection::new(
        "learning_decisions",
        r#"select d.run_id,d.user_id,d.competency_id from private.learning_roster e
 join public.course_runs r on r.id=e.course_run_id
 cross join lateral (select revision,framework_id from private.lms_course_competency_pins
 where run_id=r.id order by revision desc limit 1) pin
 join private.lms_competency_frameworks f on f.id=pin.framework_id and f.organisation_id=r.organisation_id
 join private.lms_competency_decisions d on d.run_id=r.id and d.user_id=e.user_id and d.pin_revision=pin.revision
 where e.staff or e.teacher"#,
    ),
];
