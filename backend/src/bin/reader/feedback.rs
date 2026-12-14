//! Only course scores for current company memberships. No author identities
//! or free text are present in the company feedback projection.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    // The deletion registry targets these three tables by primary key.
    // Course runs have only two parent references. Never execute predicates
    // stored in operation.scope or block other courses of the same kind.
    Projection::new(
        "reader_fenced_runs",
        r#"select r.id from public.course_runs r
      where exists(select from private.deletion_operations op where
          (op.kind='course_run' and op.target_id=r.id)
          or (op.status<>'completed' and (
            (op.kind='organisation' and op.target_id=r.organisation_id)
            or (op.kind='course_template' and op.target_id=r.template_id))))"#,
    ),
    Projection::new(
        "feedback_people",
        r#"select p.id,p.display_name from public.profiles p where p.active
        and exists(select from private.dashboard_memberships)
        and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "feedback_topics",
        r#"select q.user_id,t.id,t.label_de,t.label_en,q.valid_until
        from public.lecturer_topics q join private.feedback_people p on p.id=q.user_id
        join public.topics t on t.id=q.topic_id left join private.staff_contact_visibility v on v.user_id=q.user_id
        where q.verified and (q.user_id=auth.uid() or v.topics_visible is not false)"#,
    ),
    Projection::new(
        "feedback_delivery",
        r#"select a.lecturer_id,s.actual_start as starts_at,s.actual_end as ends_at,t.break_minutes
        from public.assignment_sessions a join private.feedback_people p on p.id=a.lecturer_id
        join private.delivery_records r on r.session_id=a.id and r.status='confirmed'
        join private.delivery_submissions s on s.id=r.latest_submission_id and s.session_id=a.id and s.lecturer_id=a.lecturer_id
        left join private.teaching_timesheets t on t.session_id=a.id and t.lecturer_id=a.lecturer_id and t.state='approved'
            and t.starts_at=s.actual_start and t.ends_at=s.actual_end
        union all select t.lecturer_id,t.starts_at,t.ends_at,t.break_minutes from private.teaching_timesheets t
        join private.feedback_people p on p.id=t.lecturer_id where t.state='approved'
        and not exists(select from private.delivery_records r where r.session_id=t.session_id)"#,
    ),
    Projection::new(
        "feedback_runs",
        r#"select r.id from public.course_runs r join private.dashboard_memberships m on m.organisation_id=r.organisation_id
        where r.archived_at is null and not exists(select from private.reader_fenced_runs f where f.id=r.id)"#,
    ),
    Projection::new(
        "feedback_scores",
        r#"select e.id,e.subject_id as lecturer_id,e.run_id,e.rater_role,e.score
        from private.course_evaluations e join private.feedback_runs r on r.id=e.run_id where e.subject_kind='lecturer'
        union all select v.id,v.lecturer_id,v.course_run_id,'learner',v.rating
        from public.course_reviews v join private.feedback_runs r on r.id=v.course_run_id
        join public.course_enrolments c on c.course_run_id=v.course_run_id and c.user_id=v.reviewer_id and c.status='completed'
        where v.deleted_at is null and not v.hidden and not exists(select from private.course_evaluations e
            where e.run_id=v.course_run_id and e.user_id=v.reviewer_id and e.rater_role='learner'
            and e.subject_kind='lecturer' and e.subject_id=v.lecturer_id)"#,
    ),
    Projection::new(
        "feedback_sessions",
        r#"select s.course_run_id,s.ends_at from public.course_sessions s
        join private.feedback_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "profile_premium",
        r#"select o.id from public.organisations o
        join private.company_premium_settings s on s.organisation_id=o.id
        cross join private.reader_installation i where o.archived_at is null and s.enabled and s.activation
        and (i.edition<>'internal' or i.enabled)"#,
    ),
    Projection::new(
        "profile_history",
        r#"select c.lecturer_id from public.job_claims c
        join private.feedback_people p on p.id=c.lecturer_id
        left join private.reader_job_owners o on o.job_id=c.job_id
        left join private.claim_revenue_ledger l on l.claim_id=c.id
        join private.dashboard_memberships m on m.organisation_id=coalesce(o.organisation_id,l.organisation_id)
        join private.profile_premium t on t.id=m.organisation_id
        where c.status in ('confirmed','cancelled') and (l.organisation_id is null or l.organisation_id=m.organisation_id)
        and not exists(select from private.reader_job_links k where k.job_id=c.job_id and k.organisation_id<>m.organisation_id)"#,
    ),
    Projection::new(
        "profile_people",
        r#"select p.id from public.profiles p where p.id=auth.uid()
        or (p.active and not exists(select from public.user_roles where user_id=p.id and role='client')
            and ((exists(select from private.reader_roles where role='client')
             and exists(select from private.profile_history h where h.lecturer_id=p.id))
            or (not exists(select from private.reader_roles where role='client')
            and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','admin','owner','management'))
            and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer','admin','owner','management')))))"#,
    ),
    Projection::new(
        "profile_reviews",
        r#"select v.lecturer_id,v.id,v.course_run_id,v.created_at,v.updated_at,v.rating,v.comment,v.version,
        v.reviewer_id=auth.uid() as mine,v.hidden,v.deleted_at,r.organisation_id,t.title,e.status,
        exists(select from private.reader_grants where permission='reviews.manage') as moderator,
        case when v.reviewer_id=auth.uid() or exists(select from private.reader_grants where permission='reviews.manage') then v.reviewer_id end as reviewer_id,
        case when v.reviewer_id=auth.uid() or exists(select from private.reader_grants where permission='reviews.manage') then v.moderation_reason end as reason,
        exists(select from private.profile_premium m where m.id=r.organisation_id) as premium,
        exists(select from private.reader_roles where role='client') as client,
        exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id) as member,
        exists(select from private.reader_grants where permission in ('jobs.manage','courses.manage','reviews.manage')) as staff,
        exists(select from private.company_participant_memberships m join public.course_enrolments c on c.user_id=m.user_id
            where m.user_id=auth.uid() and m.status='active' and m.organisation_id=r.organisation_id
            and c.course_run_id=r.id and c.status in ('enrolled','completed')
            and exists(select from private.reader_roles where role='participant')) as participant,
        v.lecturer_id=auth.uid() as own_profile
        from public.course_reviews v join private.profile_people p on p.id=v.lecturer_id
        left join public.course_runs r on r.id=v.course_run_id left join public.course_templates t on t.id=r.template_id
        left join public.course_enrolments e on e.course_run_id=r.id and e.user_id=v.reviewer_id"#,
    ),
];
