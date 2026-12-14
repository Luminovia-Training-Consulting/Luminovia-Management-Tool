//! Offline installer. Preserve timing, legacy WHEN clauses and every
//! unrelated writer. Only the exact native command family handles its event.
use std::io::{self, Write};

const FUNCTIONS: &[(&str, &str)] = &[
    (
        "customer_request_submitted_receipt()",
        "f8468b6c049853f7b25f13e7461557f724da63c6ff79842e080d1100fd3aa0b4",
    ),
    (
        "customer_lecturer_confirmed_receipt()",
        "9725fb9bd712c196ba1f2552bc2c2fee8bbbf5e6440f2549e42ac83b3925f36a",
    ),
    (
        "dispatch_contact(uuid)",
        "6fd1340e1b0ccd24268ff93b67bdce22919e46cf075fe85fa021194563fefe16",
    ),
    (
        "record_client_request_revision()",
        "0b6ecaac65bf6b74178a72b03a366c553c38aff8536fe3fc52839074ed2452e3",
    ),
    (
        "company_default_job_contact(uuid)",
        "6d26f2bd6510c420d5523a96430854b963d31bc35dfc278b21f6439a697fb2fa",
    ),
    (
        "customer_order_job_organisation(uuid)",
        "b67a3fd81cddd94f4eac4cf5923f30b1ad88b67e8af796cc6114bf3fc805ab9a",
    ),
    (
        "customer_order_contact_accounts(uuid)",
        "c0c90076a0af7b9d35ec2749beb3ec6dd07aab3c081a73e11400bdfa815d38f8",
    ),
    (
        "queue_customer_order_receipt(uuid,uuid,uuid,uuid)",
        "e19e3b853fa2fa6e793f3858820490d11b08e3849b87e08dd3ce18d04a6c7697",
    ),
];

const JOB_PATHS: &str = "current_setting('request.path',true) in ('/rpc/training_offer_creator_draft_action','/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job','/rpc/publish_client_request','/rpc/create_course_run_job','/rpc/create_training_offer_from_preset')";
const REQUEST_PATHS: &str = "current_setting('request.path',true) in ('/rpc/company_import_course_json','/rpc/company_import_course_json_batch_item','/rpc/create_client_request','/rpc/create_client_request_with_brief','/rpc/repeat_client_request')";
const CLAIM: &str = r#"((starts_with(current_query(),'insert into private.allocate_claims(') or starts_with(current_query(),'with changed as (insert into private.allocate_claims('))
 and current_setting('request.path',true) in ('/rpc/claim_job','/rpc/claim_replacement','/rpc/respond_job_substitution',
 '/rpc/confirm_training_block_assignment','/rpc/manual_assign_job','/rpc/manual_assign_job_with_exception','/rpc/replace_job_lecturer')
 and new.job_id::text=lower(current_setting('luminovia.offer_id',true))
 and new.lecturer_id::text=lower(current_setting('luminovia.teacher_id',true)))
 or ((starts_with(current_query(),'insert into private.import_claims(') or starts_with(current_query(),'with changed as (insert into private.import_claims('))
 and current_setting('request.path',true) in ('/rpc/import_course_json','/rpc/import_course_json_batch_item'))
 or ((starts_with(current_query(),'insert into private.plan_cat_claims(') or starts_with(current_query(),'with changed as (insert into private.plan_cat_claims('))
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and new.job_id::text=lower(current_setting('luminovia.plan_job',true))
 and new.lecturer_id::text=lower(current_setting('luminovia.plan_lecturer',true)))"#;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (signature, digest) in FUNCTIONS {
        writeln!(
            out,
            "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{signature}'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
        )?;
    }
    let submitted=format!("({JOB_PATHS} and (starts_with(current_query(),'insert into private.create_job_requests(') or starts_with(current_query(),'with changed as (insert into private.create_job_requests(')))
 or ({REQUEST_PATHS} and (starts_with(current_query(),'insert into private.request_write_submissions(') or starts_with(current_query(),'with changed as (insert into private.request_write_submissions(')))");
    let revision=format!("{submitted}
 or ({JOB_PATHS} and starts_with(current_query(),'update private.create_job_requests set job_id=') and new.status='published')
 or (current_setting('request.path',true)='/rpc/publish_client_request' and starts_with(current_query(),'update private.request_write_publication set ') and new.status='published')
 or (current_setting('request.path',true)='/rpc/cancel_client_request' and starts_with(current_query(),'update private.request_write_requests set ') and new.status='cancelled')");
    let brief=format!("({REQUEST_PATHS} or current_setting('request.path',true)='/rpc/save_client_request_brief')
 and (starts_with(current_query(),'insert into private.request_write_briefs(') or starts_with(current_query(),'update private.request_write_briefs set '))");

    for (name, table, event, function, condition, deferred, scope) in [
        (
            "client_brief_revision",
            "private.client_request_briefs",
            "AFTER INSERT OR UPDATE",
            "record_client_request_revision",
            "",
            false,
            brief.as_str(),
        ),
        (
            "client_request_revision",
            "private.client_course_requests",
            "AFTER INSERT OR UPDATE OF payload, status, job_id",
            "record_client_request_revision",
            "",
            false,
            revision.as_str(),
        ),
        (
            "customer_request_submitted_receipt",
            "private.client_course_requests",
            "AFTER INSERT",
            "customer_request_submitted_receipt",
            "(new.status = 'submitted'::text)",
            false,
            submitted.as_str(),
        ),
        (
            "customer_lecturer_confirmed_receipt",
            "public.job_claims",
            "AFTER INSERT OR UPDATE OF status",
            "customer_lecturer_confirmed_receipt",
            "(new.status = 'confirmed'::text)",
            true,
            CLAIM,
        ),
    ] {
        let scope = super::super::writers::activity_guard(scope);
        let trigger = if deferred {
            "CONSTRAINT TRIGGER"
        } else {
            "TRIGGER"
        };
        let timing = if deferred {
            " DEFERRABLE INITIALLY DEFERRED"
        } else {
            ""
        };
        let shape = format!("CREATE {trigger} {name} {event} ON {table}{timing} FOR EACH ROW");
        let call = format!("EXECUTE FUNCTION private.{function}()");
        let original = if condition.is_empty() {
            String::new()
        } else {
            format!(" WHEN ({condition})")
        };
        let v1 = format!(
            "((SESSION_USER <> '{login}'::name) OR (current_setting('luminovia.order_receipts'::text, true) IS DISTINCT FROM 'rust-v1'::text))"
        );
        let old = if condition.is_empty() {
            v1
        } else {
            format!("({condition} AND {v1})")
        };
        let extra = if condition.is_empty() {
            String::new()
        } else {
            format!("{condition} and ")
        };
        let seal = format!(
            "'Luminovia Rust {name} {login} v2 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and (pg_get_triggerdef(t.oid)=$expected${shape}{original} {call}$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust order receipts v1'
 and pg_get_triggerdef(t.oid)=$legacy${shape} WHEN ({old}) {call}$legacy$)
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
drop trigger {name} on {table};
{shape} when ({extra}((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('luminovia.order_receipts',true)='rust-v1'
 and ({scope})) is not true))
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )?;
    }
    Ok(())
}
