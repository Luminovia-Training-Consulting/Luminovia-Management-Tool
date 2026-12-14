use super::provision::view;
use std::io::{self, Write};

pub(super) fn install(w: &mut impl Write) -> io::Result<()> {
    view(
        w,
        "plan",
        r#"select reviewed_by,worker_request_id,job_version,audience,opens_at,selection_ends_at,state
 from private.job_publication_plans p where exists(select from portal_publication.target t where t.family='job' and t.target=p.job_id
 and ((t.stage='open' and (p.state in ('scheduled','blocked') or
 (p.state in ('active','released') and exists(select from portal_publication.permissions))))
 or (t.stage='close' and p.state in ('active','released','expired')))) with local check option"#,
        "select,update(state)",
    )?;
    // The legacy scheduler carries AAL1. A verified factor under enrolment
    // policy requires AAL2, which a timer can never supply.
    view(
        w,
        "permitted",
        r#"select r.id from portal_publication.reviewer r cross join private.privileged_authenticator_policy policy
 where policy.singleton and exists(select from portal_publication.target where family='job' and stage='open')
 and exists(select from portal_publication.permissions)
 and exists(select from portal_publication.roles where role in ('owner','admin','management','lecturer','senior_lecturer','client'))
 and not exists(select from private.account_password_setup pw where pw.user_id=r.id)
 and (policy.mode='disabled' or not exists(select from portal_publication.roles where role in('owner','admin'))
 or (policy.mode='enrolment' and not exists(select from auth.mfa_factors f where f.user_id=r.id and f.factor_type='totp' and f.status='verified')))"#,
        "select",
    )?;
    view(
        w,
        "publish",
        r#"select status,lifecycle_version from public.jobs j
 where exists(select from portal_publication.target t join private.job_publication_plans p on p.job_id=t.target
 join portal_publication.permitted a on a.id=t.actor
 where t.target=j.id and t.family='job' and t.stage='open' and p.state in ('active','released')
 and j.status in('draft','published','filled') and j.lifecycle_version::bigint in(p.job_version,p.job_version::bigint+1))
 with local check option"#,
        "select,update(status,lifecycle_version)",
    )?;
    view(
        w,
        "receipts",
        r#"select actor_id,request_id,payload,result from private.job_lifecycle_requests r
 where exists(select from portal_publication.target t join portal_publication.permitted a on a.id=t.actor
 where t.family='job' and t.stage='open' and r.actor_id=t.actor and r.request_id=t.request_id) with local check option"#,
        "select(payload),insert",
    )?;
    view(
        w,
        "job",
        r#"select j.id,j.course_run_id,j.created_by,j.company_internal,j.capacity,j.requires_contract,j.status,j.lifecycle_version,
 j.time_zone,j.rate_unit,j.delivery_type,j.amount,j.total_amount,j.currency,j.claim_deadline,j.description,
 r.organisation_id,r.creation_origin,r.own_lecturers_only,r.teaching_language,r.archived_at,r.template_id,
 t.stage,t.actor from public.jobs j join portal_publication.target t on t.family='job' and t.target=j.id
 left join public.course_runs r on r.id=j.course_run_id
 where (t.stage='open' and exists(select from portal_publication.permissions)) or
 (t.stage='close' and j.status='published' and exists(select from private.job_publication_plans p
 where p.job_id=j.id and p.audience='priority' and p.state='released' and p.selection_ends_at<=clock_timestamp()))"#,
        "",
    )?;
    // Retain retired booleans in their original positions for in-place view
    // refresh. The native publisher reads the appended facts instead. Only
    // the reviewer of this exact pending publication can request evidence.
    view(
        w,
        "offer",
        r#"select j.status,j.lifecycle_version,j.company_internal,j.capacity::integer capacity,
 j.course_run_id is not null linked,null::boolean company_origin,
 j.archived_at is null and j.template_id is not null and exists(select from public.role_permissions p
 where p.permission='courses.manage' and p.role in(select role from portal_publication.roles)) course_access,
 j.description,t.description template_description,t.syllabus,null::boolean building_block,null::boolean material,
 exists(select from private.company_lecturers l join public.profiles p on p.id=l.lecturer_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role in('lecturer','senior_lecturer') where l.organisation_id=j.organisation_id) roster,
 j.time_zone,j.rate_unit,j.delivery_type,j.amount::text,j.total_amount::text,j.currency,
 o.pricing_mode,o.gross_amount::text,o.gross_total_amount::text,o.regular_percent::text,o.senior_percent::text,
 o.platform_percent_override::text,o.platform_share_fixed_total::text,o.platform_share_per_teaching_day::text,o.training_components::text,
 j.claim_deadline::text deadline,clock_timestamp()::text observed,
 j.creation_origin,t.building_block_id is not null has_block,t.building_block_source_id is not null has_source,
 proof.category,proof.sha256
 from portal_publication.job j left join public.course_templates t on t.id=j.template_id
 left join private.job_commission_offers o on o.job_id=j.id
 left join lateral (
   select evidence.category,evidence.sha256 from (
   select r.category,v.sha256 from private.course_resources r
   join public.document_versions v on v.id=r.version_id and v.status='clean'
   join public.documents d on d.id=v.document_id and d.deleted_at is null and d.kind='material'
   where r.run_id=j.course_run_id and r.removed_at is null and r.audience in('staff','all')
   union all
   select d.kind::text,v.sha256 from public.documents d
   join public.document_versions v on v.id=d.current_version_id and v.status='clean'
   where d.job_id=j.id and d.scope='job_before' and d.deleted_at is null
     and d.kind='material' and d.status='clean'
   ) evidence
   where nullif(current_setting('luminovia.publication_materials',true),'')::uuid=j.id
   and j.stage='open' and j.status='draft' and j.archived_at is null and j.template_id is not null
   and exists(select from portal_publication.permitted a where a.id=j.actor)
   and exists(select from private.job_publication_plans p where p.job_id=j.id
     and p.reviewed_by=j.actor and p.state in ('active','released'))
   and exists(select from public.role_permissions p where p.permission='courses.manage'
     and p.role in(select role from portal_publication.roles))
 ) proof on true"#,
        "select",
    )?;
    view(
        w,
        "slots",
        r#"select s.id,s.starts_at,s.ends_at,d.defaults->>'mode' mode,d.overrides_enabled,o.config->>'mode' override_mode
 from public.job_sessions s join portal_publication.job j on j.id=s.job_id
 left join public.course_sessions c on c.id=s.course_session_id and c.course_run_id=j.course_run_id
 left join private.training_course_delivery d on d.course_run_id=c.course_run_id
 left join private.training_session_delivery o on o.course_session_id=c.id"#,
        "select",
    )?;
    view(
        w,
        "claims",
        "select c.status from public.job_claims c join portal_publication.job j on j.id=c.job_id",
        "select",
    )?;
    view(
        w,
        "topics",
        r#"select t.id,t.parent_id,t.archived_at is null active,
 exists(select from public.job_requirements r where r.job_id=j.id and r.topic_id=t.id) required
 from public.topics t cross join portal_publication.job j"#,
        "select",
    )?;
    audience(w)
}

fn audience(w: &mut impl Write) -> io::Result<()> {
    view(
        w,
        "candidates",
        r#"with recursive ancestry(id) as (
 select id from portal_publication.job union select c.job_id from ancestry a
 join private.emergency_assignment_days e on e.job_id=a.id join public.job_claims c on c.id=e.source_claim_id
 ), blocked_orgs(id) as (
 select organisation_id from portal_publication.job union select o.organisation_id from private.job_commission_offers o
 join portal_publication.job j on j.id=o.job_id union select r.organisation_id from ancestry a
 join private.client_course_requests r on r.job_id=a.id
 )
 select p.id,exists(select from public.user_roles r where r.user_id=p.id and r.role='senior_lecturer') senior,
 c.mode,c.percent,c.daily_rate,c.currency,exists(select from private.lecturer_takeover_exemptions e where e.lecturer_id=p.id) exempt,
 prefs.teaching_languages languages,m.teaching_languages required,m.qualification_topics::text[] qualifications,
 coalesce(m.document_evidence_required,false) evidence,j.teaching_language,
 exists(select from public.documents d join public.document_versions v on v.id=d.current_version_id and v.document_id=d.id
   where d.owner_id=p.id and d.kind='cv' and d.scope='personal' and d.deleted_at is null and d.status='clean' and v.status='clean') cv
 from portal_publication.job j join public.profiles p on p.active and (j.stage='open' or p.id is distinct from j.created_by)
 left join private.lecturer_compensation c on c.user_id=p.id
 left join private.lecturer_matching_preferences prefs on prefs.user_id=p.id
 left join private.job_matching_requirements m on m.job_id=j.id
 where (j.stage='close' or exists(select from private.job_publication_invitees i where i.job_id=j.id and i.lecturer_id=p.id and i.cancelled_at is null))
 and exists(select from public.user_roles r where r.user_id=p.id and r.role in('lecturer','senior_lecturer'))
 and not exists(select from public.job_claims a where a.job_id=j.id and a.lecturer_id=p.id and a.status='confirmed')
 and (j.course_run_id is null or not(j.company_internal or j.own_lecturers_only) or exists(select from private.company_lecturers l
    where l.lecturer_id=p.id and l.organisation_id=j.organisation_id))
 and not exists(select from private.company_lecturer_blocks b join blocked_orgs o on o.id=b.organisation_id where b.blocked and b.lecturer_id=p.id)
 and not exists(select from portal_publication.slots s where
    exists(select from public.personal_events e where e.user_id=p.id and e.starts_at<s.ends_at and s.starts_at<e.ends_at)
    or exists(select from public.assignment_sessions a where a.lecturer_id=p.id and a.released_at is null and a.starts_at<s.ends_at and s.starts_at<a.ends_at)
    or exists(select from public.lecturer_availability a where a.user_id=p.id and a.kind='unavailable' and a.starts_at<s.ends_at and s.starts_at<a.ends_at))"#,
        "select",
    )?;
    // Expose only chain facts for the current page's eligible teachers.
    // No contract content, signatures, contact details or calendar entries.
    view(
        w,
        "contract_facts",
        r#"select c.user_id,c.id,c.parent_contract_id,c.version,c.status,c.effective_from,c.expires_at,
       c.revoked_at is not null revoked
       from public.contracts c join portal_publication.candidates p on p.id=c.user_id
       where p.cv and not p.exempt"#,
        "select",
    )?;
    view(
        w,
        "credentials",
        r#"select t.user_id,t.topic_id,t.verified,t.valid_until,
 exists(select from private.qualification_states s join private.qualification_events a on a.user_id=s.user_id and a.topic_id=s.topic_id
 and a.version=s.version and a.evidence_id=s.evidence_id and a.action='attest' and a.verified and a.basis='document_evidence'
 join private.qualification_evidence e on e.id=s.evidence_id and e.withdrawn_at is null
 join public.document_versions v on v.id=e.document_version_id and v.status='clean' and v.sha256=e.sha256
 join public.documents d on d.id=v.document_id and d.deleted_at is null and d.owner_id=t.user_id and d.kind='certificate' and d.scope='personal'
 where s.user_id=t.user_id and s.topic_id=t.topic_id) evidence from public.lecturer_topics t
 join portal_publication.candidates p on t.user_id=p.id"#,
        "select",
    )?;
    view(
        w,
        "notices",
        r#"select user_id,kind,resource_id from public.notifications n where kind='job_matching'
 and resource_id in(select id from portal_publication.job where stage='close' and status='published')
 and user_id in(select id from portal_publication.candidates) with local check option"#,
        "insert",
    )
}
