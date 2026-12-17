//! Only the exact checked status and template changes bypass these hooks.
use luminovia_backend::invoice_repository::JobRevision;
use luminovia_backend::invoice_repository::activity_fingerprint;
use luminovia_backend::invoice_repository::business_activity as statements;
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
                .then(|| luminovia_backend::invoice_repository::RecordedWrite::Publish.signature()),
        )
        .chain(
            queries
                .iter()
                .filter_map(|s| luminovia_backend::invoice_repository::CourseWrite::replacement(s)),
        )
        .chain(
            queries
                .iter()
                .filter_map(|s| luminovia_backend::invoice_repository::JobCommand::replacement(s)),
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
                &[luminovia_backend::invoice_repository::IntakeWrite::Publish.signature()]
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
