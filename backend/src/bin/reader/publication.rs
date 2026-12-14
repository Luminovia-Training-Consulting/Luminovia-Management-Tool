//! Raw draft, schedule and candidate facts for the staff publication review.
//! This is an internal projection. The API returns no personal calendar data.
use super::Projection;

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "publication_access",
        r#"select auth.uid() as actor
        where ((exists(select from private.reader_grants where permission='courses.manage')
             or current_setting('request.path',true) in ('/rpc/job_publication_action','/rpc/manual_assignment_candidates','/rpc/job_publication_candidates','/rpc/job_replacement_candidates','/rpc/replace_job_lecturer','/rpc/job_lifecycle','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change','/rpc/course_catalogue_json_apply','/rpc/save_course_run'))
        and exists(select from private.reader_grants where permission='jobs.manage')) or exists(select from private.release_target)"#,
    ),
    Projection::new(
        "publication_jobs",
        r#"select j.id,j.course_run_id,j.claim_deadline,j.lifecycle_version,j.company_internal,
        j.capacity,j.time_zone,j.rate_unit,j.delivery_type,j.amount,j.total_amount,j.currency,j.description,
        r.archived_at,r.own_lecturers_only,r.creation_origin,r.organisation_id,org.id as active_company,
        t.description as template_description,t.syllabus,t.building_block_id,t.building_block_source_id,
        o.pricing_mode,o.gross_amount,o.gross_total_amount,o.regular_percent,o.senior_percent,o.platform_percent_override,
        o.platform_share_fixed_total,o.platform_share_per_teaching_day,o.training_components,
        j.status,j.terms_version,j.urgent_reopened_at,j.created_by,r.template_id,
        p.state as audience_state,p.audience,p.selection_ends_at
        from public.jobs j left join public.course_runs r on r.id=j.course_run_id
        left join public.course_templates t on t.id=r.template_id
        left join public.organisations org on org.id=r.organisation_id and org.archived_at is null
        left join private.job_commission_offers o on o.job_id=j.id
        left join private.job_publication_plans p on p.job_id=j.id
        where exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_drafts",
        r#"select j.* from private.publication_jobs j
        where j.status='draft' and j.course_run_id is not null
        and exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
    Projection::new(
        "publication_links",
        r#"select job_id,organisation_id from private.reader_job_links where exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_invited",
        r#"select job_id,lecturer_id from private.job_publication_invitees where cancelled_at is null and exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_subjects",
        r#"select req.job_id,t.user_id from public.job_requirements req join public.lecturer_topics t using(topic_id)
        where exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_material",
        r#"select j.id,v.sha256 from private.publication_drafts j
        join private.course_resources r on r.run_id=j.course_run_id
        join public.document_versions v on v.id=r.version_id join public.documents d on d.id=v.document_id
        where r.removed_at is null and r.audience in ('staff','all') and r.category='material' and v.status='clean'
        and d.deleted_at is null and d.kind='material'
        union all select j.id,v.sha256 from private.publication_drafts j join public.documents d on d.job_id=j.id
        join public.document_versions v on v.id=d.current_version_id where d.scope='job_before' and d.kind='material'
        and d.deleted_at is null and d.status='clean' and v.status='clean'"#,
    ),
    Projection::new(
        "publication_slots",
        r#"select s.id,s.job_id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode
        from public.job_sessions s join private.publication_jobs j on j.id=s.job_id
        left join public.course_sessions c on c.id=s.course_session_id and c.course_run_id=j.course_run_id
        left join private.training_course_delivery d on d.course_run_id=c.course_run_id
        left join private.training_session_delivery o on o.course_session_id=c.id"#,
    ),
    Projection::new(
        "publication_claims",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,d.decision,d.rejection_released_at
        from public.job_claims c left join private.company_lecturer_decisions d on d.claim_id=c.id
        where exists(select from private.publication_jobs j where j.id=c.job_id)"#,
    ),
    Projection::new(
        "publication_sources",
        r#"select e.job_id,c.lecturer_id,c.job_id as source from private.emergency_assignment_days e
        join public.job_claims c on c.id=e.source_claim_id where exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_companies",
        r#"select job_id,organisation_id from private.client_course_requests
        where exists(select from private.publication_access) and job_id is not null"#,
    ),
    Projection::new(
        "publication_people",
        r#"select p.id,exists(select from public.user_roles where user_id=p.id and role='senior_lecturer') as senior,
        c.mode,c.percent,c.daily_rate,c.currency,
        exists(select from private.lecturer_takeover_exemptions e where e.lecturer_id=p.id) as exempt,
        exists(select from public.documents d join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id
          where d.owner_id=p.id and d.kind='cv' and d.scope='personal' and d.deleted_at is null and d.status='clean' and v.status='clean') as cv,
        p.display_name,p.time_zone,c.version as compensation_version,
        pref.delivery_formats,pref.teaching_days,pref.teaching_start,pref.teaching_end,pref.urgent_cover
        from public.profiles p left join private.lecturer_compensation c on c.user_id=p.id
        left join private.lecturer_matching_preferences pref on pref.user_id=p.id
        where p.active and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))
        and exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_roster",
        r#"select organisation_id,lecturer_id from private.company_lecturers
        where exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_blocks",
        r#"select organisation_id,lecturer_id from private.company_lecturer_blocks
        where blocked and exists(select from private.publication_access)"#,
    ),
    Projection::new(
        "publication_contracts",
        r#"select c.id,c.user_id,c.parent_contract_id,c.version,c.effective_from,c.expires_at,c.status,c.revoked_at
        from public.contracts c where exists(select from private.publication_people t where t.id=c.user_id)"#,
    ),
    Projection::new(
        "publication_busy",
        r#"select lecturer_id,starts_at,ends_at from public.assignment_sessions
        where released_at is null and exists(select from private.publication_access)
        union all select user_id,starts_at,ends_at from public.personal_events where exists(select from private.publication_access)
        union all select user_id,starts_at,ends_at from public.lecturer_availability where kind='unavailable' and exists(select from private.publication_access)"#,
    ),
];
