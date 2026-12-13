use super::Projection;
// Only the delivery route accepts participant-only accounts. Access to an
// assignment never implies that the teacher may read every session's link.
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "delivery_scope",
        r#"select r.id,r.organisation_id,r.delivery_type,
 exists(select from private.reader_grants where permission='courses.manage') as manager,
 exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id) as client,
 (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) and not exists(select from private.company_lecturer_blocks b
 where b.organisation_id=r.organisation_id and b.lecturer_id=auth.uid() and b.blocked)
 and exists(select from public.job_claims c join public.jobs j on j.id=c.job_id
 where j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 and (i.edition='internal' or exists(select from private.academy_course_instructors t where t.course_id=r.id
 and t.claim_id=c.id and t.instructor_id=c.lecturer_id and t.released_at is null)))) as teacher,
 (exists(select from public.organisations o where o.id=r.organisation_id and o.archived_at is null)
 and ((i.edition='internal' and s.enabled) or (i.edition<>'internal' and exists(
 select from private.installation_identity cap join private.academy_course_access a using(installation_id)
 join private.installation_verified_licence l using(installation_id)
 where cap.edition<>'internal' and l.starts_at<=statement_timestamp() and statement_timestamp()<l.grace_until and l.terms->>'release_commit'=a.release_commit)))
 and exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id
 where e.course_run_id=r.id and e.user_id=auth.uid() and m.status='active' and e.status in ('enrolled','completed'))) as learner
 from public.course_runs r cross join private.installation_identity i
 left join private.platform_lms_settings s on s.singleton=i.singleton
 where r.archived_at is null and ((select operational from private.reader_identity) or (select participant from private.reader_identity))"#,
    ),
    Projection::new(
        "delivery_runs",
        r#"select r.id,r.organisation_id,r.delivery_type,r.manager,r.teacher,r.learner,
 d.revision,d.defaults,d.overrides_enabled,l.company_platform,
 exists(select from public.jobs j where j.course_run_id=r.id and (j.status in ('published','filled')
 or exists(select from public.job_claims c where c.job_id=j.id))) as offered,
 exists(select from public.course_enrolments e where e.course_run_id=r.id) as enrolled,r.id in (select id from public.course_runs where published) as published
 from private.delivery_scope r left join private.training_course_delivery d on d.course_run_id=r.id
 left join private.course_meeting_links l on l.course_run_id=r.id where r.manager or r.teacher or r.learner or r.client"#,
    ),
    Projection::new(
        "delivery_slots",
        r#"select r.id as run_id,s.id,s.starts_at,s.ends_at,o.config,
 (r.teacher and exists(select from public.assignment_sessions a
 join public.job_claims c on c.id=a.claim_id and c.status='confirmed'
 join public.jobs j on j.id=c.job_id and j.course_run_id=r.id
 where a.lecturer_id=auth.uid() and a.released_at is null and exists(select from private.reader_customer_jobs cj where cj.id=j.id)
 and a.starts_at=s.starts_at and a.ends_at=s.ends_at)) as instructor
 from private.delivery_runs r join public.course_sessions s on s.course_run_id=r.id
 left join private.training_session_delivery o on o.course_session_id=s.id"#,
    ),
    Projection::new(
        "delivery_offers",
        r#"select j.id,j.course_run_id from public.jobs j
 where (select operational from private.reader_identity) and exists(select from private.reader_visible_jobs vj where vj.id=j.id)"#,
    ),
    Projection::new(
        "delivery_agreements",
        r#"select j.id,a.sessions from private.delivery_offers j
 join public.job_claims c on c.job_id=j.id and c.status='confirmed' and c.lecturer_id=auth.uid()
 join private.training_assignment_delivery a on a.claim_id=c.id"#,
    ),
    Projection::new(
        "delivery_places",
        r#"select j.id,d.defaults->>'mode' as mode,d.defaults->'venue'->>'city' as city,d.defaults->'venue'->>'country' as country,
 d.overrides_enabled,o.config->>'mode' as slot_mode,o.config ? 'venue' as has_venue,o.config->'venue'->>'city' as slot_city,
 o.config->'venue'->>'country' as slot_country
 from private.delivery_offers j join public.job_sessions p on p.job_id=j.id
 join public.course_sessions s on p.course_session_id=s.id and s.course_run_id=j.course_run_id
 join private.training_course_delivery d on d.course_run_id=j.course_run_id
 left join private.training_session_delivery o on o.course_session_id=s.id"#,
    ),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let definitions: &[super::commands::Definition] = &[
        (
            "location",
            "id,organisation_id,revision,details,is_default,archived_at,updated_at",
            "private.training_venues",
            "exists(select from private.work_clients c where c.id=training_venues.organisation_id)",
            "select,insert(organisation_id,details,is_default),update(revision,details,is_default,archived_at,updated_at)",
        ),
        (
            "plan",
            "course_run_id,revision,defaults,overrides_enabled",
            "private.training_course_delivery",
            "exists(select from private.delivery_scope s where s.id=training_course_delivery.course_run_id and s.manager)",
            "select,insert(course_run_id,defaults,overrides_enabled),update(revision,defaults,overrides_enabled)",
        ),
        (
            "override",
            "course_session_id,config",
            "private.training_session_delivery",
            "exists(select from private.delivery_scope r join public.course_sessions s on s.course_run_id=r.id where s.id=training_session_delivery.course_session_id and r.manager)",
            "select,insert,update(config),delete",
        ),
    ];
    access.install(
        "write_delivery_",
        "(select operational from private.reader_identity)",
        definitions,
    )
}
