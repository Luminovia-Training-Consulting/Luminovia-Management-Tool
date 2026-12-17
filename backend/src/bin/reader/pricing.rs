use super::Projection;

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "pricing_personal",
        r#"select c.id,l.currency,l.lecturer_net_total_amount,l.training_snapshot
from private.claim_revenue_ledger l join public.job_claims c on c.id=l.claim_id
where c.lecturer_id=(select auth.uid()) and (select operational from private.reader_identity) and l.training_snapshot is not null"#,
    ),
    Projection::new(
        "pricing_admin",
        r#"select exists(select from private.reader_grants where permission='finance.gross.read') as allowed"#,
    ),
    Projection::new(
        "pricing_capabilities",
        r#"select i.edition, a.allowed as gross,
        exists(select from private.compensation_policy) as configured,
        exists(select from private.dashboard_memberships) as member,
        exists(select from private.reader_grants where permission='users.roles.manage') as roles,
        exists(select from private.reader_grants where permission='organisations.manage') as organisations,
        (i.edition='internal' and exists(select from private.reader_grants where permission='jobs.manage')
         and exists(select from private.reader_grants where permission='courses.manage')
         and exists(select from private.reader_grants where permission='courses.pricing.manage')) as price_own
        from private.installation_identity i cross join private.pricing_admin a where i.singleton"#,
    ),
    Projection::new(
        "pricing_policy",
        r#"select version,regular_percent,senior_percent
        from private.compensation_policy where singleton and (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_teachers",
        r#"select p.id,exists(select from public.user_roles where user_id=p.id and role='senior_lecturer') as senior,
        c.mode,c.percent,c.daily_rate,c.currency,c.version
        from public.profiles p left join private.lecturer_compensation c on c.user_id=p.id
        where p.active and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))
        and (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_visible_policy",
        r#"select j.id,j.rate_unit,j.time_zone,j.company_internal,o.gross_amount,o.gross_total_amount,
        o.platform_percent_override,o.platform_share_fixed_total,o.platform_share_per_teaching_day,
        o.pricing_mode,o.policy_version,o.regular_percent,o.senior_percent,a.gross,o.currency,o.platform_total_amount,o.platform_percent
        from public.jobs j cross join private.pricing_capabilities a
        left join private.job_commission_offers o on j.id=o.job_id
        where a.gross or (a.price_own and j.created_by=auth.uid()
        and exists(select from public.course_runs r where r.id=j.course_run_id and r.organisation_id is not null)
        and (o.job_id is null or o.platform_percent_override is not null or o.platform_share_fixed_total is not null
        or o.platform_share_per_teaching_day is not null))"#,
    ),
    Projection::new(
        "pricing_policy_slots",
        r#"select s.job_id,s.starts_at,s.ends_at from public.job_sessions s
        join private.pricing_visible_policy p on p.id=s.job_id"#,
    ),
    Projection::new(
        "pricing_editable",
        r#"select j.id,j.currency,r.organisation_id,p.version,a.edition,v.gross
        from public.jobs j join public.course_runs r on j.course_run_id=r.id
        join private.pricing_visible_policy v on v.id=j.id
        cross join private.pricing_capabilities a
        left join private.compensation_policy p on p.singleton
        where j.status in ('draft','published') and not j.company_internal and r.organisation_id is not null
        and not exists(select from private.training_block_imports b where b.job_id=j.id)
        and not exists(select from public.job_claims c where c.job_id=j.id)"#,
    ),
    Projection::new(
        "pricing_internal",
        r#"select j.id,j.currency,j.company_internal,j.time_zone,p.amount,p.calculation,
        exists(select from public.job_claims c where c.job_id=j.id and c.status='confirmed') as confirmed,
        exists(select from public.job_claims c where c.job_id=j.id and c.status='confirmed' offset 1) as multiple_claims
        from public.jobs j left join private.internal_course_revenue p on p.job_id=j.id
        where (select allowed from private.pricing_admin) and exists(select from private.reader_grants where permission='finance.manage')
        and exists(select from private.reader_visible_jobs vj where vj.id=j.id)"#,
    ),
    Projection::new(
        "pricing_jobs",
        r#"select j.id,j.capacity,j.currency,j.time_zone,j.status,j.rate_unit,j.terms_version,j.delivery_type,
o.organisation_id,o.gross_amount,o.gross_total_amount,o.regular_percent,o.training_components,
exists(select from public.job_claims c where c.job_id=j.id) as claimed,
o.platform_share_fixed_total,o.platform_share_per_teaching_day
from public.jobs j join private.job_commission_offers o on j.id=o.job_id
where o.pricing_mode='role_split' and (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_slots",
        r#"select s.id,s.job_id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode
from public.job_sessions s join public.jobs j on j.id=s.job_id
left join public.course_sessions c on c.id=s.course_session_id and c.course_run_id=j.course_run_id
left join private.training_course_delivery d on d.course_run_id=c.course_run_id
left join private.training_session_delivery o on o.course_session_id=c.id
where (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_accepted",
        r#"select job_id,claim_id,training_snapshot from private.claim_revenue_ledger
where training_snapshot is not null and (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_clients",
        r#"select id from public.organisations where archived_at is null and (select allowed from private.pricing_admin)"#,
    ),
    Projection::new(
        "pricing_presets",
        r#"select id,organisation_id,name,currency,revision,base_rate,rate_unit,configuration,updated_at,archived_at
from private.training_commercial_presets where archived_at is null and (select allowed from private.pricing_admin)"#,
    ),
];

// Every updatable view is bound to the separate command login. Even an
// authenticated staff member through PostgREST cannot use that connection.
// Reinstallation without a writer disables existing grants and the guard.
pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    use sea_query::{Expr, ExprTrait, Query};
    access.guard("pricing_writer", super::commands::allowed("pricing_admin"))?;
    let capability = Query::select()
        .expr(Expr::val(1))
        .from(("private", "pricing_capabilities"))
        .and_where(Expr::col("gross").or(Expr::col("price_own")))
        .take();
    access.guard("commission_writer", Expr::exists(capability))?;
    let definitions: &[super::commands::Definition] = &[
        (
            "commission_job",
            "id,terms_version,amount,total_amount,capacity",
            "public.jobs",
            "exists(select from private.pricing_editable e where e.id=jobs.id)",
            "select,update(capacity,terms_version,amount,total_amount)",
        ),
        (
            "commission_quote",
            "job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at",
            "private.job_commission_offers",
            "exists(select from private.pricing_editable e where e.id=job_commission_offers.job_id and (e.gross or (e.organisation_id=job_commission_offers.organisation_id and (platform_percent_override is not null or platform_share_per_teaching_day is not null or platform_share_fixed_total is not null))))",
            "select,insert,update(organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at)",
        ),
        (
            "commission_audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action='job.commission_configured' and exists(select from private.pricing_editable e where e.id=audit_events.resource_id)",
            "insert(actor_id,action,resource_id,details)",
        ),
    ];
    access.install(
        "",
        "(select allowed from private.commission_writer)",
        definitions,
    )?;
    let definitions: &[super::commands::Definition] = &[
        (
            "price_defaults",
            "singleton,regular_percent,senior_percent,version,updated_by,updated_at",
            "private.compensation_policy",
            "singleton",
            "select,insert,update(regular_percent,senior_percent,version,updated_by,updated_at)",
        ),
        (
            "price_unclaimed_jobs",
            "id,terms_version,capacity",
            "public.jobs",
            "not exists(select from public.job_claims c where c.job_id=jobs.id) and not exists(select from private.training_block_imports b where b.job_id=jobs.id)",
            "select,update(capacity,terms_version)",
        ),
        (
            "price_unclaimed_offers",
            "job_id,policy_version,gross_amount,gross_total_amount,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount",
            "private.job_commission_offers",
            "pricing_mode='role_split' and platform_share_fixed_total is null and platform_share_per_teaching_day is null and platform_percent_override is null and exists(select from private.price_unclaimed_jobs j where j.id=job_id)",
            "select,update(policy_version,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount)",
        ),
        (
            "price_job",
            "id,terms_version,capacity",
            "public.jobs",
            "status in ('draft','published') and not exists(select from public.job_claims c where c.job_id=jobs.id)",
            "select,update(capacity,terms_version)",
        ),
        (
            "price_offer",
            "job_id,training_components,updated_at",
            "private.job_commission_offers",
            "pricing_mode='role_split' and exists(select from private.price_job j where j.id=job_id)",
            "select,update(training_components,updated_at)",
        ),
        (
            "price_preset",
            "id,organisation_id,name,currency,revision,base_rate,rate_unit,configuration,updated_at,archived_at",
            "private.training_commercial_presets",
            "exists(select from private.pricing_clients c where c.id=organisation_id)",
            "select,insert(organisation_id,name,currency,base_rate,rate_unit,configuration),update(name,currency,base_rate,rate_unit,configuration,revision,archived_at,updated_at)",
        ),
        (
            "price_revenue",
            "job_id,amount,calculation,updated_at",
            "private.internal_course_revenue",
            "exists(select from private.pricing_internal j where j.id=internal_course_revenue.job_id and j.company_internal and j.confirmed)",
            "select,insert(job_id,amount,calculation,updated_at),update(amount,calculation,updated_at)",
        ),
        (
            "price_teacher",
            "user_id,mode,percent,daily_rate,currency,version,updated_by,updated_at",
            "private.lecturer_compensation",
            "exists(select from private.pricing_teachers t where t.id=lecturer_compensation.user_id)",
            "select,insert(user_id,mode,percent,daily_rate,currency,version,updated_by),update(mode,percent,daily_rate,currency,version,updated_by,updated_at)",
        ),
        (
            "price_audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action in ('compensation.policy_changed','lecturer.compensation_changed','finance.internal_course_price_saved','job.commercial_components_saved','organisation.commercial_preset_saved','organisation.commercial_preset_archived')",
            "insert(actor_id,action,resource_id,details)",
        ),
    ];
    access.install(
        "",
        "(select allowed from private.pricing_writer)",
        definitions,
    )
}
