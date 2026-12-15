//! Single-target facts for course authors. No meeting credentials, document
//! contents or contact details belong in these projections.
use std::io::{self, Write};
#[path = "authoring_hooks.rs"]
mod hooks;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(out, "{}", VIEWS.replace(":writer", login))?;
    hooks::install(out, login)
}

const VIEWS: &str = r#"create or replace view private.authoring_offer with (security_barrier=true) as
 select j.id,j.course_run_id,j.status::text status,j.company_internal,j.title,j.description,j.terms,
 j.amount::text amount,j.total_amount::text total_amount,j.rate_unit::text rate_unit,j.currency::text currency,
 j.urgent_reopened_at is not null urgent,r.creation_origin::text creation_origin,r.organisation_id is not null assigned,
 t.description template_description,t.syllabus,t.building_block_id is not null or t.building_block_source_id is not null building,
 exists(select from public.job_claims c where c.job_id=j.id) claimed,
 exists(select from private.training_block_imports x where x.job_id=j.id and x.course_run_id is distinct from j.course_run_id) detached,
 b.job_id is not null bound,b.job_id=j.id same_job,b.authorized_publication,b.provisional,
 b.reviewed->>'title' reviewed_title,b.reviewed->>'description' reviewed_description,
 b.reviewed->>'terms' reviewed_terms,b.reviewed->>'lecturer_fee_cents' reviewed_fee
 from public.jobs j join private.market_write_offers w on w.id=j.id
 left join public.course_runs r on r.id=j.course_run_id
 left join public.course_templates t on t.id=r.template_id
 left join private.training_block_imports b on b.course_run_id=j.course_run_id
 where session_user=':writer'::name and j.id=nullif(current_setting('luminovia.author_job',true),'')::uuid
 and exists(select from private.reader_grants where permission='courses.manage')
 and (j.id in(select id from private.create_job_jobs) or j.id in(select id from private.lifecycle_offer)
 or current_setting('request.path',true)='/rpc/job_publication_action');

create or replace view private.authoring_staff with (security_barrier=true) as
 select exists(select from private.course_json_staffing_context c where c.course_run_id=r.id
   and c.transaction_id=pg_current_xact_id_if_assigned()) direct,
 exists(select from private.company_lecturers l join public.profiles p on p.id=l.lecturer_id and p.active
   join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer')
   where l.organisation_id=r.organisation_id) roster
 from private.authoring_offer j join public.course_runs r on r.id=j.course_run_id where j.company_internal;
create or replace view private.authoring_company with (security_barrier=true) as
 select id from public.organisations where archived_at is null and id in (
 select r.organisation_id from private.authoring_offer j join public.course_runs r on r.id=j.course_run_id where j.company_internal)
 with local check option;
create or replace view private.authoring_material with (security_barrier=true) as
 select v.sha256 from private.authoring_offer j
 join private.course_resources s on s.run_id=j.course_run_id
 join public.document_versions v on v.id=s.version_id join public.documents d on d.id=v.document_id
 where s.removed_at is null and s.audience in ('staff','all') and s.category='material' and v.status='clean'
 and d.deleted_at is null and d.kind='material'
 union all
 select v.sha256 from private.authoring_offer j join public.documents d on d.job_id=j.id
 join public.document_versions v on v.id=d.current_version_id where d.scope='job_before' and d.kind='material'
 and d.deleted_at is null and d.status='clean' and v.status='clean';

create or replace view private.authoring_runs with (security_barrier=true) as
 select r.id,r.published from public.course_runs r
 where session_user=':writer'::name and r.id=nullif(current_setting('luminovia.author_run',true),'')::uuid
 and exists(select from private.reader_grants where permission='courses.manage')
 and (r.id in(select id from private.edit_run)
  or (current_setting('request.path',true)='/rpc/platform_json_plan' and r.id in(select id from private.plan_cat_runs))
  or (current_setting('request.path',true) in ('/rpc/import_course_json','/rpc/import_course_json_batch_item') and r.id in(select id from private.import_runs)));
create or replace view private.authoring_sessions with (security_barrier=true) as
 select d.course_run_id run_id,o.config->>'mode' as mode,
 jsonb_typeof(o.config->'venue') venue_type,
 o.config->>'meeting_platform' as platform,
 case when m.company_platform is not true then o.config->>'meeting_url' end meeting_url,
 m.company_platform,
 case when o.config->'mode' is null then d.defaults->>'mode' end default_mode,
 case when o.config->'venue' is null then jsonb_typeof(d.defaults->'venue') end default_venue_type,
 case when o.config->'meeting_platform' is null then d.defaults->>'meeting_platform' end default_platform,
 case when m.company_platform is not true and o.config->'meeting_url' is null then d.defaults->>'meeting_url' end default_meeting_url
 from private.training_course_delivery d join public.course_sessions s on s.course_run_id=d.course_run_id
 left join private.training_session_delivery o on d.overrides_enabled and o.course_session_id=s.id
 left join private.course_meeting_links m on m.course_run_id=d.course_run_id
 where d.course_run_id in(select id from private.authoring_runs union all select course_run_id from private.authoring_offer);

create or replace view private.authoring_template with (security_barrier=true) as
 select exists(select from private.training_block_imports b join public.course_runs x on x.id=b.course_run_id
    where x.template_id=t.id and x.id is distinct from nullif(current_setting('luminovia.author_existing',true),'')::uuid) linked
 from public.course_templates t where session_user=':writer'::name
 and t.id=nullif(current_setting('luminovia.author_template',true),'')::uuid and
 (t.id in(select id from private.edit_template) or t.id in(select id from private.calendar_templates)
 or t.id in(select template_id from private.duplicate_source));

revoke all on private.authoring_offer,private.authoring_staff,private.authoring_company,private.authoring_material,
 private.authoring_runs,private.authoring_sessions,private.authoring_template from public,anon,service_role,authenticated;
grant select on private.authoring_offer,private.authoring_staff,private.authoring_company,private.authoring_material,
 private.authoring_runs,private.authoring_sessions,private.authoring_template to authenticated;
grant update(id) on private.authoring_company to authenticated;"#;
