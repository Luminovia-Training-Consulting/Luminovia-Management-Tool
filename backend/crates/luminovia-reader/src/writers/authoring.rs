//! Single-target facts for course authors. No meeting credentials, document
//! contents or contact details belong in these projections.
use std::io::{self, Write};
mod hooks {
    //! Only the exact checked status and template changes bypass these hooks.
    use luminovia_db::invoice_repository::JobRevision;
    use luminovia_db::invoice_repository::activity_fingerprint;
    use luminovia_db::invoice_repository::business_activity as statements;
    use statements::*;
    use std::io::{self, Write};
    const OFFER: &[&str] = &[
        REVIEWED_UPDATED_CREATE_JOB_JOBS,
        REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
        REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
        REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
    ];
    const TEMPLATE: &[&str] = &[
        REVIEWED_UPDATED_EDIT_RUN,
        REVIEWED_CREATED_EDIT_RUN,
        REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
        REVIEWED_CREATED_CALENDAR_NEW_RUN,
        REVIEWED_CREATED_DUPLICATE_TARGET,
    ];
    const PUBLISH_RUN: &[&str] = &[
        REVIEWED_UPDATED_EDIT_RUN_2,
        REVIEWED_UPDATED_IMPORT_RUNS,
        REVIEWED_UPDATED_PLAN_CAT_RUNS,
    ];
    const FUNCTIONS: &[(&str, &str)] = &[
        (
            "active_company_lecturers(uuid)",
            "98aa25a95ca4a261fa18bbfdaf55e0ae7c37388dc7b41ae9283b30a8263a15b8",
        ),
        (
            "company_course_offer_content_ready(uuid, uuid, text)",
            "1018829edb0a73c79c87d69fab8f400fca7af11923d8be9e0bdf3419aa13e5ae",
        ),
        (
            "course_json_direct_staffing(uuid, uuid)",
            "efbe2e15df8e0456bd14f0ea3563577de31b8ba7527a3c48ca1a2887e078b0df",
        ),
        (
            "guard_company_course_offer_content()",
            "c12e70c554a1dbb17e15ee10471562c76425f1dbaccddda21d28d959f6d9cdf7",
        ),
        (
            "guard_company_internal_job()",
            "9afe3999298211845949569e9a49a23a4bcdf31c403bcc09ff1e82869c900e2c",
        ),
        (
            "guard_training_block_offer()",
            "0da4db57263f4fd5252c881f4ef19fff08e62e503385a340958b23ce838a87e3",
        ),
        (
            "guard_training_block_template_reuse()",
            "fcf50c3e7b7738eebacaee8fca696716230ff6a02b6e9fe88b0e436743c5dbdd",
        ),
        (
            "guard_training_delivery_publication()",
            "f1f163cf3a9bfbf2025632296e39acb55618ee7bb320a9ccfa533af21a124bbe",
        ),
        (
            "lock_training_delivery(uuid)",
            "3ab9db5e927e3728891168eea79c2a28ba18659153786a953d0a7b84b792e371",
        ),
        (
            "readiness_https_url(text)",
            "0037f17147f3455e085e9bd7f6b54b2a1e7298917fe60a8376390420d40d9b91",
        ),
        (
            "training_delivery_complete(uuid)",
            "5f612882cf5220f8fc7f662dd69444c5f44902cefb7dd7ba419aa9007b7714be",
        ),
        (
            "training_effective_delivery(uuid)",
            "b0f2b193ff4a5661eaf70d453d55e117ebc6deb05ef6d856575ece827892a2ab",
        ),
    ];
    fn commands(queries: &[&str]) -> String {
        let list = queries
            .iter()
            .copied()
            .chain(
                queries
                    .contains(&REVIEWED_UPDATED_PLAN_CAT_RUNS)
                    .then(|| luminovia_db::invoice_repository::RecordedWrite::Publish.signature()),
            )
            .chain(
                queries
                    .iter()
                    .filter_map(|s| luminovia_db::invoice_repository::CourseWrite::replacement(s)),
            )
            .chain(
                queries
                    .iter()
                    .filter_map(|s| luminovia_db::invoice_repository::JobCommand::replacement(s)),
            )
            .map(|q| format!("'{}'", activity_fingerprint(q)))
            .collect::<Vec<_>>()
            .join(",");
        format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({list})")
    }

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        for (signature, hash) in FUNCTIONS {
            writeln!(
                out,
                "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{signature}'::regprocedure),'UTF8')),'hex')='{hash}' then '{login}' else '' end)::regrole;"
            )?;
        }
        let offer = format!(
            r#"new.id::text=current_setting('luminovia.author_job',true)
 and new.status::text=current_setting('luminovia.author_state',true)
 and coalesce(new.course_run_id::text,'')=current_setting('luminovia.author_link',true)
 and current_setting('request.path',true) in ('/rpc/manage_job_offer','/rpc/set_job_status','/rpc/review_training_block',
 '/rpc/job_publication_action','/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job',
 '/rpc/create_course_run_job','/rpc/create_training_offer_from_preset','/rpc/publish_client_request','/rpc/training_offer_creator_draft_action')
 and {}"#,
            commands(
                &[
                    OFFER,
                    &[
                        JobRevision::Created.signature(),
                        JobRevision::Transition.signature(),
                        JobRevision::Status.signature(),
                        JobRevision::Publish.signature()
                    ]
                ]
                .concat()
            )
        );
        let block = format!("{offer} and current_setting('luminovia.author_block',true)='checked'");
        let run = format!(
            r#"new.published and new.id::text=current_setting('luminovia.author_published',true)
 and current_setting('request.path',true) in ('/rpc/save_course_run','/rpc/course_creator_draft_action','/rpc/academy_create_course_draft',
 '/rpc/platform_json_plan','/rpc/import_course_json','/rpc/import_course_json_batch_item')
 and {}"#,
            commands(
                &[
                    PUBLISH_RUN,
                    &[luminovia_db::invoice_repository::IntakeWrite::Publish.signature()]
                ]
                .concat()
            )
        );
        let template = format!(
            r#"current_setting('luminovia.author_reuse',true)='checked'
 and new.template_id::text=current_setting('luminovia.author_template',true)
 and (current_setting('luminovia.author_existing',true)='' or new.id::text=current_setting('luminovia.author_existing',true))
 and current_setting('request.path',true) in ('/rpc/save_course_run','/rpc/course_creator_draft_action','/rpc/academy_create_course_draft',
 '/rpc/plan_course_series','/rpc/copy_training_course','/rpc/duplicate_course_run','/rpc/manage_job_offer')
 and {}"#,
            commands(TEMPLATE)
        );
        for (table, name, event, function, condition, handled) in [
            (
                "public.jobs",
                "company_course_offer_content_guard",
                "BEFORE INSERT OR UPDATE OF status",
                "guard_company_course_offer_content",
                "",
                &offer,
            ),
            (
                "public.jobs",
                "company_internal_job_guard",
                "BEFORE INSERT OR UPDATE OF company_internal, course_run_id, status",
                "guard_company_internal_job",
                "",
                &offer,
            ),
            (
                "public.jobs",
                "training_block_offer_guard",
                "BEFORE INSERT OR UPDATE",
                "guard_training_block_offer",
                "",
                &block,
            ),
            (
                "public.jobs",
                "structured_offer_publication",
                "BEFORE UPDATE OF status",
                "guard_training_delivery_publication",
                "(new.status IS DISTINCT FROM old.status)",
                &offer,
            ),
            (
                "public.course_runs",
                "structured_course_publication",
                "BEFORE UPDATE OF published",
                "guard_training_delivery_publication",
                "(new.published IS DISTINCT FROM old.published)",
                &run,
            ),
            (
                "public.course_runs",
                "training_block_template_reuse_guard",
                "BEFORE INSERT OR UPDATE OF template_id",
                "guard_training_block_template_reuse",
                "",
                &template,
            ),
        ] {
            let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
            let call = format!("EXECUTE FUNCTION private.{function}()");
            let old = if condition.is_empty() {
                String::new()
            } else {
                format!(" WHEN ({condition})")
            };
            let extra = if condition.is_empty() {
                String::new()
            } else {
                format!("{condition} and ")
            };
            let seal = format!(
                "'Luminovia Rust {name} {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
            );
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and (pg_get_triggerdef(t.oid)=$expected${shape}{old} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ({extra}((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and ({handled})) is not true))
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
            )?;
        }
        Ok(())
    }
}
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
