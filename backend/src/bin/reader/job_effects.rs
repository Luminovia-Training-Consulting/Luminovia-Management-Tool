//! Effect guards for the dedicated command login. Only certified function
//! definitions and known trigger definitions are eligible for replacement.
use std::io::{self, Write};

const ORIGIN: &str = r#"new.creation_origin in ('staff','company')
 and new.creation_origin=current_setting('luminovia.run_origin',true)
 and current_setting('request.path',true) in (
 '/rpc/save_course_run','/rpc/course_creator_draft_action','/rpc/academy_create_course_draft',
 '/rpc/plan_course_series','/rpc/copy_training_course','/rpc/import_training_blocks',
 '/rpc/duplicate_course_run','/rpc/manage_job_offer','/rpc/training_offer_creator_draft_action',
 '/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job','/rpc/publish_client_request',
 '/rpc/create_course_run_job','/rpc/create_training_offer_from_preset')
 and (starts_with(current_query(),'insert into private.edit_run(')
 or starts_with(current_query(),'insert into private.calendar_new_run(')
 or starts_with(current_query(),'insert into private.block_load_runs(')
 or starts_with(current_query(),'insert into private.duplicate_target(')
 or starts_with(current_query(),'insert into private.create_job_runs('))"#;

// Command views enforce the individual route and target. An update that
// omitted the exact next revision still runs the original hook.
const BUMP: &str = r#"new.lifecycle_version::bigint=old.lifecycle_version::bigint+1
 and (starts_with(current_query(),'update private.allocate_jobs set ')
 or starts_with(current_query(),'update private.release_write_jobs set ')
 or starts_with(current_query(),'update private.dispatch_write_jobs set ')
 or starts_with(current_query(),'update private.create_job_jobs set ')
 or starts_with(current_query(),'update private.market_write_jobs set ')
 or starts_with(current_query(),'update private.market_write_offers set ')
 or starts_with(current_query(),'update private.correct_jobs set ')
 or starts_with(current_query(),'update private.replan_jobs set ')
 or starts_with(current_query(),'update private.lifecycle_offer set '))"#;

const CANCEL: &str = r#"old.status='confirmed' and new.status='cancelled'
 and old.id=new.id and new.id::text=current_setting('luminovia.release_id',true)
 and new.id::text=current_setting('luminovia.retired_claim',true)
 and current_setting('luminovia.handoff',true)='rust-v1'
 and current_setting('request.path',true) in ('/rpc/claim_replacement','/rpc/respond_job_substitution',
 '/rpc/request_assignment_withdrawal','/rpc/cancel_job_assignment','/rpc/review_assignment_withdrawal',
 '/rpc/replace_job_lecturer','/rpc/assignment_change_action','/rpc/decide_company_lecturer',
 '/rpc/release_company_rejection','/rpc/resolve_company_invoice_rejection')
 and current_query()=$cancel$update private.release_write_claims set status='cancelled' where status='confirmed'$cancel$"#;

struct Effect(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static str,
);

const EFFECTS: &[Effect] = &[
    Effect(
        "public.jobs",
        "BEFORE UPDATE",
        "job_lifecycle_revision",
        "bump_job_lifecycle_version",
        "58bef9d6f2f31729a9b733e7e89a6bb485fe45c7f4560d9e203250ea71adb170",
        Some(("offer_revision", "lifecycle")),
        BUMP,
    ),
    Effect(
        "public.course_runs",
        "BEFORE INSERT OR UPDATE OF creation_origin",
        "course_run_origin_capture",
        "record_course_run_origin",
        "7ef4d5f534b2b6331f693fc3f004169fb7d7f690140508f5a2b04dd03bdf49ae",
        None,
        ORIGIN,
    ),
    Effect(
        "public.job_claims",
        "AFTER UPDATE OF status",
        "close_cancelled_substitutions",
        "close_cancelled_substitutions",
        "fac2365f60de8f491d035ce24b80c82fc3f05d178af15f732c9663551d73b64a",
        Some(("handoff", "handoff")),
        CANCEL,
    ),
    Effect(
        "public.job_claims",
        "AFTER UPDATE OF status",
        "supersede_assignment_withdrawals",
        "supersede_assignment_withdrawals",
        "878c786cbde3a9931116865772e999ee3af2642c3209ccc9e7fc242a1aebd49f",
        Some(("handoff", "handoff")),
        CANCEL,
    ),
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for Effect(table, event, name, function, digest, legacy, handled) in EFFECTS {
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let call = format!("EXECUTE FUNCTION private.{function}()");
        let old=legacy.map(|(flag,marker)|format!(
        r#"or (obj_description(t.oid,'pg_trigger')='Luminovia Rust {marker} v1'
 and pg_get_triggerdef(t.oid)=$v1${shape} WHEN (((SESSION_USER <> '{login}'::name) OR (current_setting('luminovia.{flag}'::text, true) IS DISTINCT FROM 'rust-v1'::text))) {call}$v1$)"#)).unwrap_or_default();
        let seal = format!(
            "'Luminovia Rust {name} {login} v2 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{function}()')
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$original${shape} {call}$original$
 {old}
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and ({handled})) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )?;
    }
    Ok(())
}
