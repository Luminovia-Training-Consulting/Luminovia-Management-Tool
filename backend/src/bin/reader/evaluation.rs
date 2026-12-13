//! Course membership and version-scoped persistence for evaluations and reviews.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "evaluation_courses",
        r#"select s.id,s.manager,s.client,s.teacher,s.learner,s.organisation_id,t.title,o.name,
        i.edition,i.expires_at,u.email_confirmed_at is not null as verified,u.id as actor,
        exists(select from private.reader_customer_runs x where x.id=s.id) as customer
        from private.delivery_scope s join private.reader_installation i on true
        join auth.users u on u.id=auth.uid()
        join public.course_runs r on r.id=s.id join public.course_templates t on t.id=r.template_id
        join public.organisations o on o.id=s.organisation_id and o.archived_at is null
        where (s.manager or s.client or s.teacher or s.learner)
        and ((i.edition='internal' and exists(select from private.profile_premium p where p.id=o.id))
          or (i.edition<>'internal' and exists(select from private.installation_verified_licence l
              join private.academy_course_access a using(installation_id) where l.terms->>'release_commit'=a.release_commit
              and l.terms->'modules' is distinct from '["lms-standard"]'::jsonb)))
        and not exists(select from private.deletion_operations op where (op.kind='course_run' and op.target_id=r.id)
            or (op.status<>'completed' and (op.target_id in (r.organisation_id,r.template_id)
              or exists(select from jsonb_array_elements(op.scope) e where e->>'table' in ('public.course_runs','public.course_templates','public.organisations')))))"#,
    ),
    Projection::new(
        "evaluation_slots",
        r#"select s.course_run_id,s.ends_at from public.course_sessions s
        join private.evaluation_courses r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "evaluation_lecturers",
        r#"select r.id as run_id,p.id,p.display_name from private.evaluation_courses r
        join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id and c.status='confirmed'
        join public.profiles p on p.id=c.lecturer_id and p.active
        where exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))
        and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id
            and b.lecturer_id=p.id and b.blocked)
        and (r.edition='internal' or exists(select from private.academy_course_instructors a
          where a.claim_id=c.id and a.course_id=r.id and a.instructor_id=p.id and a.released_at is null))"#,
    ),
    Projection::new(
        "evaluation_participants",
        r#"select r.id as run_id,p.id,p.display_name from private.evaluation_courses r
        join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
        join public.profiles p on p.id=e.user_id and p.active
        left join private.company_participant_memberships m on m.organisation_id=r.organisation_id and m.user_id=p.id
        where (r.manager or r.teacher or r.client or p.id=auth.uid()) and (m.user_id is null or m.status='active')
        and exists(select from public.user_roles where user_id=p.id and role='participant')"#,
    ),
    Projection::new(
        "evaluation_classes",
        r#"select r.id as run_id,c.id,c.name from private.evaluation_courses r
        join private.course_class_assignments a on a.course_id=r.id and a.organisation_id=r.organisation_id
        join private.course_classes c on c.id=a.class_id and c.organisation_id=r.organisation_id"#,
    ),
    Projection::new(
        "evaluation_ratings",
        r#"select e.id,e.run_id,e.rater_role,e.subject_kind,e.subject_id,e.score,
        e.user_id=auth.uid() as mine,e.version,e.comment,p.display_name,o.name as company,c.name as class
        from private.course_evaluations e join private.evaluation_courses r on r.id=e.run_id
        left join public.profiles p on r.manager and e.subject_kind in ('lecturer','participant') and p.id=e.subject_id
        left join public.organisations o on r.manager and e.subject_kind='company' and o.id=e.subject_id
        left join private.course_classes c on r.manager and e.subject_kind='class' and c.id=e.subject_id"#,
    ),
    Projection::new(
        "review_courses",
        r#"select r.id,t.title from public.course_runs r join public.course_templates t on t.id=r.template_id
        join private.profile_premium m on m.id=r.organisation_id where r.archived_at is null and (
          exists(select from private.reader_lms_clients c where c.organisation_id=r.organisation_id)
          or exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
            join auth.users a on a.id=e.user_id and a.email_confirmed_at is not null
            join private.company_participant_memberships l on l.user_id=e.user_id and l.organisation_id=r.organisation_id
            where e.user_id=auth.uid() and e.course_run_id=r.id and e.status='completed' and l.status='active'))"#,
    ),
    Projection::new(
        "review_teachers",
        r#"select r.id as run_id,p.id,p.display_name,
        exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner','management')) as staff
        from private.review_courses r join public.jobs j on j.course_run_id=r.id
        join public.job_claims c on c.job_id=j.id and c.status='confirmed'
        join public.profiles p on p.id=c.lecturer_id and p.active and p.id<>auth.uid()"#,
    ),
    Projection::new(
        "review_dates",
        r#"select s.course_run_id,s.ends_at from public.course_sessions s
        join private.review_courses c on c.id=s.course_run_id"#,
    ),
    Projection::new(
        "review_mine",
        r#"select v.id,v.course_run_id,v.lecturer_id,v.rating,v.comment,v.hidden,v.moderation_reason,v.version,v.deleted_at
        from public.course_reviews v join private.review_courses c on c.id=v.course_run_id where v.reviewer_id=auth.uid()"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs:&[Definition]=&[
        ("rating","id,user_id,run_id,rater_role,subject_kind,subject_id,version,score,comment","private.course_evaluations",
            "user_id=auth.uid() and exists(select from private.evaluation_courses c where c.id=run_id and c.verified)",
            "select,insert(user_id,run_id,rater_role,subject_kind,subject_id,score,comment),update(score,comment,version)"),
        ("revision","evaluation_id,version","private.course_evaluation_revisions",
            "exists(select from private.evaluation_rating e where e.id=evaluation_id and e.version=course_evaluation_revisions.version)","insert"),
        ("own","id,reviewer_id,course_run_id,lecturer_id,rating,comment,version,deleted_at,updated_at","public.course_reviews",
            "reviewer_id=auth.uid() and exists(select from private.review_courses r where r.id=course_run_id)",
            "select,insert(reviewer_id,course_run_id,lecturer_id,rating,comment),update(rating,comment,version,deleted_at,updated_at)"),
        ("moderate","id,course_run_id,hidden,moderation_reason,version,updated_at","public.course_reviews",
            "deleted_at is null and exists(select from private.reader_grants where permission='reviews.manage')
             and exists(select from public.course_runs r join private.profile_premium m on m.id=r.organisation_id
              where r.id=course_run_id and r.archived_at is null)",
            "select,update(hidden,moderation_reason,version,updated_at)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events",
            "actor_id=auth.uid() and ((action in ('course.review.saved','course.review.deleted') and exists(select from private.evaluation_own r where r.id=resource_id))
                or (action='course.review.moderated' and exists(select from private.evaluation_moderate r where r.id=resource_id)))","insert"),
    ];
    access.install(
        "evaluation_",
        "exists(select from private.reader_identity where operational or participant)",
        defs,
    )
}
