//! Row visibility only. These intermediate joins are private to the view
//! owner, including the organisation links used to disambiguate ownership.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_company_blocks",
        r#"select organisation_id from private.company_lecturer_blocks
 where lecturer_id=(select auth.uid()) and blocked"#,
    ),
    Projection::new(
        "reader_blocked_jobs",
        r#"with recursive blocked(id) as (
 select r.job_id from private.client_course_requests r join private.reader_company_blocks b using(organisation_id)
 where r.job_id is not null
 union
 select e.job_id from blocked b join public.job_claims c on c.job_id=b.id
 join private.emergency_assignment_days e on e.source_claim_id=c.id
 )
 select id from blocked
 union all select o.job_id from private.job_commission_offers o join private.reader_company_blocks b using(organisation_id)
 union all select j.id from public.jobs j join public.course_runs r on r.id=j.course_run_id
 join private.reader_company_blocks b on b.organisation_id=r.organisation_id"#,
    ),
    Projection::new(
        "reader_unblocked_jobs",
        r#"select j.id,j.course_run_id,j.status,j.urgent_reopened_at
 from public.jobs j left join public.course_runs r on r.id=j.course_run_id
 where not exists(select from private.reader_blocked_jobs b where b.id=j.id)
 and (exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=auth.uid() and c.status='confirmed')
 or ((r.id is null or not (j.company_internal or r.own_lecturers_only)
     or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
         and exists(select from private.company_lecturers t where t.organisation_id=r.organisation_id and t.lecturer_id=auth.uid())))
 and not exists(select from private.job_publication_plans p
 where p.job_id=j.id and j.status in ('published','filled','archived') and p.state in ('active','expired')
 and (p.audience='selected' or (p.audience='priority' and statement_timestamp()<p.selection_ends_at))
 and not exists(select from private.job_publication_invitees v where v.job_id=j.id and v.lecturer_id=auth.uid()
 and v.cancelled_at is null and statement_timestamp()<p.selection_ends_at))))"#,
    ),
    Projection::new(
        "reader_teacher_jobs",
        r#"select j.* from private.reader_unblocked_jobs j
 where exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "reader_visible_jobs",
        r#"select j.id from public.jobs j
 where exists(select from private.reader_grants where permission='jobs.manage')
 union all
 select j.id from private.reader_teacher_jobs j
 where not exists(select from private.reader_grants where permission='jobs.manage')
 and (j.urgent_reopened_at is null or not exists(select from private.emergency_assignment_days e
 join public.job_claims c on c.id=e.source_claim_id where e.job_id=j.id and c.lecturer_id=auth.uid()))
 and (j.status='published' or exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=auth.uid()
 and (c.status='confirmed' or not exists(select from public.job_claims a where a.job_id=j.id and a.status='confirmed'))))"#,
    ),
    Projection::new(
        "reader_job_links",
        r#"select job_id,organisation_id from private.client_course_requests where job_id is not null and organisation_id is not null
 union select job_id,organisation_id from private.job_commission_offers where organisation_id is not null
 union select j.id,r.organisation_id from public.jobs j join public.course_runs r on r.id=j.course_run_id where r.organisation_id is not null"#,
    ),
    Projection::new(
        "reader_job_owners",
        r#"select l.job_id,l.organisation_id from private.reader_job_links l where not exists(
 select from private.reader_job_links other where other.job_id=l.job_id and other.organisation_id<>l.organisation_id)"#,
    ),
    Projection::new(
        "reader_release_inputs_v2",
        r#"select c.id,c.job_id,d.mode as default_mode,d.lead_hours as default_hours,
 p.mode,p.lead_hours from public.job_claims c cross join private.assignment_customer_policy d
 join private.reader_teacher_jobs t on t.id=c.job_id
 left join private.reader_job_owners o on o.job_id=c.job_id
 left join private.organisation_assignment_customer_policies p on p.organisation_id=o.organisation_id
 where c.status='confirmed' and c.lecturer_id=(select auth.uid())"#,
    ),
    Projection::new(
        "reader_release_session_times",
        r#"select c.id claim_id,s.starts_at from public.job_claims c
 join private.reader_teacher_jobs t on t.id=c.job_id
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null
 where c.status='confirmed' and c.lecturer_id=(select auth.uid())"#,
    ),
    Projection::new(
        "reader_customer_jobs",
        r#"select j.id from public.jobs j
 where exists(select from private.reader_grants where permission='jobs.manage')
 or (exists(select from private.installation_identity where edition='internal')
 and exists(select from private.reader_job_owners o join private.dashboard_memberships m using(organisation_id) where o.job_id=j.id))
 or exists(select from private.reader_teacher_jobs t join public.job_claims c on c.job_id=t.id
 where t.id=j.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 and c.id=any(nullif(current_setting('luminovia.released_claims',true),'')::uuid[]))"#,
    ),
    Projection::new(
        "reader_customer_runs",
        r#"select r.id from public.course_runs r cross join private.installation_identity i
 where exists(select from private.reader_grants where permission in ('jobs.manage','courses.manage'))
 or exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id)
 or exists(select from public.jobs j join private.reader_customer_jobs x on x.id=j.id where j.course_run_id=r.id)
 or (i.edition<>'internal' and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and exists(select from private.academy_course_instructors t join public.job_claims c on c.id=t.claim_id
 join public.jobs j on j.id=c.job_id where t.instructor_id=auth.uid() and t.course_id=r.id and t.released_at is null
 and j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed'))
 or (exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id
 join public.organisations o on o.id=m.organisation_id and o.archived_at is null
 where e.course_run_id=r.id and e.user_id=auth.uid() and m.status='active' and e.status in ('enrolled','completed'))
 and ((i.edition='internal' and exists(select from private.platform_lms_settings s where s.singleton and s.enabled)
 and exists(select from private.company_premium_settings s where s.organisation_id=r.organisation_id and s.enabled and s.activation))
 or (i.edition<>'internal' and exists(select from private.installation_verified_licence l join private.academy_course_access a using(installation_id)
 where l.installation_id=i.installation_id and l.starts_at<=statement_timestamp() and statement_timestamp()<l.grace_until
 and l.terms->>'release_commit'=a.release_commit and coalesce(l.terms->'modules'='["lms"]'::jsonb,false)))))"#,
    ),
];
