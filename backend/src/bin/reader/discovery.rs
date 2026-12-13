//! The API computes ranking, role quotes, deadline checks, effective delivery
//! and all monetary comparisons. Keep customer fields behind a separate grant.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "discovery_identity",
        r#"select a.*,
 exists(select from private.reader_roles where role='admin') admin,
 exists(select from private.reader_roles where role='senior_lecturer') senior,
 c.mode,c.percent,c.daily_rate,c.currency,c.version compensation_version,
 (select version from private.compensation_policy) policy_version
 from private.market_actor a left join private.lecturer_compensation c on c.user_id=a.id"#,
    ),
    Projection::new(
        "discovery_jobs",
        r#"select j.id,j.title,j.description,j.delivery_type,j.time_zone,j.status,j.currency,j.capacity,j.capacity_basis,
 j.rate_unit,j.created_at,j.terms_version,j.lifecycle_version,j.company_internal,
 a.visible,a.released,a.assigned,a.company,a.manager,a.teacher
 from private.dispatch_scope a join public.jobs j using(id)"#,
    ),
    Projection::new(
        "discovery_customers",
        r#"select j.id,j.customer_name,j.location from private.dispatch_scope a join public.jobs j using(id)
 where a.released or (a.company and not a.visible)"#,
    ),
    Projection::new(
        "discovery_terms",
        r#"select j.id,j.terms,j.requires_contract,j.claim_deadline,j.urgent_reopened_at,
 j.amount,j.total_amount,o.pricing_mode,o.gross_amount,o.gross_total_amount,o.regular_percent,o.senior_percent,o.platform_percent_override,
 o.platform_share_fixed_total,o.platform_share_per_teaching_day,o.training_components
 from private.dispatch_scope a join public.jobs j using(id)
 left join private.job_commission_offers o on o.job_id=j.id where a.visible"#,
    ),
    Projection::new(
        "discovery_times",
        r#"select s.id,s.job_id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode
 from public.job_sessions s join private.dispatch_scope a on a.id=s.job_id
 left join public.course_sessions c on a.visible and c.id=s.course_session_id and c.course_run_id=a.course_run_id
 left join private.training_course_delivery d on d.course_run_id=c.course_run_id
 left join private.training_session_delivery o on o.course_session_id=c.id"#,
    ),
    Projection::new(
        "discovery_subjects",
        r#"select r.job_id,r.topic_id,t.label_de,t.label_en,t.aliases
 from public.job_requirements r join private.dispatch_scope a on a.id=r.job_id and a.visible
 join public.topics t on t.id=r.topic_id"#,
    ),
    Projection::new(
        "discovery_busy",
        r#"select starts_at,ends_at from public.personal_events where user_id=auth.uid()
 union all select starts_at,ends_at from public.lecturer_availability where user_id=auth.uid() and kind='unavailable'
 union all select starts_at,ends_at from public.assignment_sessions where lecturer_id=auth.uid() and released_at is null"#,
    ),
    Projection::new(
        "discovery_match",
        r#"select a.id,r.teaching_language,p.teaching_languages as languages,
 m.teaching_languages as required,m.qualification_topics::text[] as qualifications,m.document_evidence_required as evidence,
 exists(select from private.lecturer_takeover_exemptions x where x.lecturer_id=auth.uid()) as exempt
 from private.dispatch_scope a left join public.course_runs r on r.id=a.course_run_id
 left join private.lecturer_matching_preferences p on p.user_id=auth.uid()
 left join private.job_matching_requirements m on m.job_id=a.id where a.visible"#,
    ),
    Projection::new(
        "discovery_owned",
        r#"select c.id,c.job_id,j.company_internal,j.title,c.total_amount,c.currency,
 am.accepted->>'total_amount' revised,am.accepted->>'currency' revised_currency
 from public.job_claims c join public.jobs j on j.id=c.job_id
 left join lateral(select accepted from private.assignment_amendments where claim_id=c.id order by version desc limit 1) am on true
 where c.lecturer_id=auth.uid() and c.status='confirmed' and exists(select from private.market_actor where teacher or manager)"#,
    ),
    Projection::new(
        "discovery_owned_slots",
        r#"select s.id,s.starts_at,s.ends_at,s.claim_id from public.assignment_sessions s
 join private.discovery_owned a on a.id=s.claim_id where s.released_at is null"#,
    ),
    Projection::new(
        "discovery_navigation",
        r#"select a.id,s.id as run,i.enabled from private.dispatch_scope a cross join private.reader_installation i
 left join private.delivery_scope s on s.id=a.course_run_id and i.enabled and (s.manager or s.teacher or s.client or s.learner)
 where a.visible"#,
    ),
    Projection::new(
        "discovery_rooms",
        r#"select r.id,r.kind,r.job_id,r.course_run_id from public.chat_rooms r
 join private.reader_task_rooms t on t.id=r.id where r.kind in ('lecturer_course','participant_course')"#,
    ),
    Projection::new(
        "discovery_picker",
        r#"select j.id,j.course_run_id,j.created_at,j.time_zone,j.title,j.customer_name
 from public.jobs j where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "discovery_courses",
        r#"select j.id,r.id as course_run_id,r.created_at,r.time_zone,t.title,o.name as customer_name,j.created_at as job_created
 from public.course_runs r join public.course_templates t on t.id=r.template_id join public.jobs j on j.course_run_id=r.id
 left join public.organisations o on o.id=r.organisation_id
 where exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
    Projection::new(
        "discovery_course_times",
        r#"select s.course_run_id,s.starts_at from public.course_sessions s
 where exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
];
