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
        r#"select j.id,j.customer_name,j.location,j.course_run_id,j.created_by from private.dispatch_scope a join public.jobs j using(id)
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
        r#"select s.id,s.job_id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode,s.course_session_id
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
        "discovery_case_history",
        r#"select e.id,e.claim_id,e.event_type,e.created_at,c.job_id,j.title,j.time_zone
 from public.claim_events e join public.job_claims c on c.id=e.claim_id
 join public.jobs j on j.id=c.job_id cross join private.market_actor a
 where current_setting('request.path',true)='/rpc/assignment_case_rows'
 and (a.manager or (a.teacher and c.lecturer_id=a.id))
 and exists(select from private.reader_visible_jobs v where v.id=j.id)
 and exists(select from private.reader_customer_jobs x where x.id=j.id)
 and e.event_type in ('cancelled','substituted_out','emergency_day_released')"#,
    ),
    Projection::new(
        "discovery_owned_index",
        r#"select c.id,c.job_id from public.job_claims c
 where c.lecturer_id=auth.uid() and c.status='confirmed' and exists(select from private.market_actor where teacher or manager)"#,
    ),
    Projection::new(
        "discovery_owned_amounts",
        r#"select c.id,c.job_id,j.company_internal,j.title,c.total_amount,c.currency,
 coalesce(r.calculation->'fee'->>'total',am.accepted->>'total_amount') revised,am.accepted->>'currency' revised_currency,am.version
 from private.discovery_owned_index a join public.job_claims c on c.id=a.id join public.jobs j on j.id=c.job_id
 left join private.internal_course_revenue r on r.job_id=c.job_id and c.status='confirmed' and exists(select from public.jobs internal where internal.id=c.job_id and internal.company_internal)
 left join private.assignment_amendments am on am.claim_id=c.id"#,
    ),
    Projection::new(
        "discovery_owned_slots",
        r#"select s.id,s.starts_at,s.ends_at,s.claim_id from public.assignment_sessions s
 join private.discovery_owned_index a on a.id=s.claim_id where s.released_at is null"#,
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
    Projection::new(
        "discovery_job_files",
        r#"select a.id as job_id,s.id as source_id,s.file_name,s.sha256,
 a.assigned,a.manager,a.teacher,a.courses,exists(select from private.reader_roles where role='client') as client
 from private.dispatch_scope a join public.course_runs r on r.id=a.course_run_id
 join public.course_templates t on t.id=r.template_id
 join public.building_block_sources s on s.building_block_id=t.building_block_id
 where a.visible and (a.manager or a.assigned) and (a.courses or
 (a.teacher and not exists(select from private.reader_roles where role='client')))"#,
    ),
    Projection::new(
        "discovery_sources",
        r#"select a.id,t.id as template_id,t.building_block_id,t.building_block_source_id
 from private.dispatch_scope a left join public.course_runs r on r.id=a.course_run_id
 left join public.course_templates t on t.id=r.template_id where a.visible"#,
    ),
    Projection::new(
        "discovery_titles",
        r#"select a.job_id as id,j.title from private.discovery_owned_index a join public.jobs j on j.id=a.job_id
 join private.reader_unblocked_jobs u on u.id=a.job_id cross join private.discovery_identity i
 where i.teacher or (i.manager and i.admin)"#,
    ),
    Projection::new(
        "discovery_favourites",
        r#"select kind,resource_id from private.personal_favourites where user_id=auth.uid() and kind in ('topic','organisation')"#,
    ),
    Projection::new(
        "discovery_assignment",
        r#"select c.id,c.job_id,c.status,c.created_at,p.display_name,j.title,j.time_zone,j.delivery_type,j.description,
 d.version as contract_version,c.terms_version
 from public.job_claims c join public.profiles p on p.id=c.lecturer_id join public.jobs j on j.id=c.job_id
 left join public.contracts d on d.id=c.contract_id
 where c.lecturer_id=auth.uid() or (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "discovery_versions",
        r#"select a.id,m.version from private.discovery_assignment a
 left join private.assignment_amendments m on m.claim_id=a.id"#,
    ),
    Projection::new(
        "discovery_revision_terms",
        r#"select c.*,m.version,m.created_at as amended,
 m.accepted->>'title' as accepted_title,m.accepted->>'scope' as accepted_scope,
 m.accepted->>'time_zone' as accepted_zone,m.accepted->>'delivery_type' as accepted_mode
 from private.discovery_assignment c left join private.assignment_amendments m on m.claim_id=c.id"#,
    ),
    Projection::new(
        "discovery_revision_fee",
        r#"select c.id,c.amount,c.total_amount,c.rate_unit,c.currency,c.terms,coalesce(r.calculation->'fee'->>'total',m.accepted->>'amount') as revised_amount,
 coalesce(r.calculation->'fee'->>'total',m.accepted->>'total_amount') as revised_total,case when r.calculation->'fee'->>'total' is not null then 'fixed_total' else m.accepted->>'rate_unit' end as revised_unit,m.accepted->>'terms' as revised_terms,
 l.training_snapshot,m.version,m.accepted->>'currency' as revised_currency
 from private.discovery_assignment v join public.job_claims c on c.id=v.id
 left join private.internal_course_revenue r on r.job_id=c.job_id and c.status='confirmed' and exists(select from public.jobs internal where internal.id=c.job_id and internal.company_internal)
 left join private.assignment_amendments m on m.claim_id=c.id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 where c.lecturer_id=auth.uid() or exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "discovery_revision_place",
        r#"select c.id,j.customer_name,j.location,m.accepted->>'location' as revised,m.version
 from private.discovery_assignment c join private.reader_customer_jobs x on x.id=c.job_id join public.jobs j on j.id=x.id
 left join private.assignment_amendments m on m.claim_id=c.id"#,
    ),
    Projection::new(
        "discovery_confirmation_times",
        r#"select s.id,s.claim_id,s.starts_at,s.ends_at,s.released_at
 from public.assignment_sessions s join private.discovery_assignment c on c.id=s.claim_id"#,
    ),
];
