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
 '/rpc/create_course_run_job','/rpc/create_training_offer_from_preset',
 '/rpc/platform_json_plan','/rpc/import_course_json','/rpc/import_course_json_batch_item')
 and (starts_with(current_query(),'insert into private.edit_run(')
 or starts_with(current_query(),'insert into private.calendar_new_run(')
 or starts_with(current_query(),'insert into private.block_load_runs(')
 or starts_with(current_query(),'insert into private.duplicate_target(')
 or starts_with(current_query(),'insert into private.create_job_runs(')
 or starts_with(current_query(),$import$insert into private.import_runs
            ($import$))"#;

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
 '/rpc/release_company_rejection','/rpc/resolve_company_invoice_rejection','/rpc/report_assignment_sick_day')
 and current_query()=$cancel$update private.release_write_claims set status='cancelled' where status='confirmed'$cancel$"#;

const DIRECTED: &str = r#"current_setting('request.path',true)='/rpc/respond_job_substitution'
 and old.status='accepting' and new.status='accepted' and old.id=new.id
 and new.id::text=current_setting('luminovia.substitution_id',true)
 and new.original_claim_id::text=current_setting('luminovia.release_id',true)
 and new.accepted_claim_id::text=current_setting('luminovia.reconciled_claim',true)
 and new.job_id::text=current_setting('luminovia.offer_id',true)
 and new.target_user_id::text=current_setting('luminovia.teacher_id',true)
 and current_query()=$directed$update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'$directed$"#;

const EMERGENCY: &str = r#"current_setting('request.path',true)='/rpc/report_assignment_sick_day'
 and new.source_claim_id::text=current_setting('luminovia.release_id',true)
 and new.source_claim_id::text=current_setting('luminovia.sick_day',true)
 and new.job_id::text=current_setting('luminovia.sick_job',true)
 and current_query()=$emergency$insert into private.sick_days(job_id,source_claim_id,teaching_date,released_count,released_gross) values($1::text::uuid,$2::text::uuid,$3::text::date,$4,$5::text::numeric)$emergency$"#;

pub(super) struct Effect(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static str,
);

impl Effect {
    pub(super) fn trigger_pin(&self) -> (String, String, String, String) {
        let Self(table, _, name, function, digest, _, _) = self;
        (
            (*table).to_owned(),
            (*name).to_owned(),
            (*function).to_owned(),
            (*digest).to_owned(),
        )
    }
}

const EFFECTS: &[Effect] = &[
    Effect(
        "public.jobs",
        "BEFORE UPDATE",
        "bump_job_terms",
        "bump_terms_version",
        "2d423576a222030cdca75483c9d78f40b6484c186ee39749946d4befa4be9eaa",
        Some(("offer_revision", "lifecycle")),
        "new.id=old.id and new.terms_version::bigint=old.terms_version::bigint+1",
    ),
    Effect(
        "private.job_commission_offers",
        "AFTER INSERT OR UPDATE",
        "clear_role_offer_public_rate",
        "clear_role_offer_public_rate",
        "9aaa263aef5b987ffa0f6f4d119492374835ecc9c119c283aa550eca79706ac3",
        Some(("offer_split", "replacement day")),
        "false",
    ),
    Effect::new(
        "public.lecturer_topics",
        "AFTER DELETE",
        "qualification_deselected",
        "withdraw_deselected_qualification",
        "f11bbb7c2617fcf5e832ce33973fbf417aa7e3831ba29bb49ee90cbca6f1dead",
        r#"not old.verified and old.user_id::text=current_setting('luminovia.deselect_user',true)
 and old.topic_id::text=current_setting('luminovia.deselect_topic',true)
 and ((current_setting('request.path',true) in ('/rpc/course_catalogue_json_apply','/rpc/set_lecturer_expertise')
       and current_query()=$command$delete from private.catalogue_edit_expertise where user_id=$1::text::uuid and topic_id=$2::text::uuid and not verified$command$)
   or (current_setting('request.path',true)='/rpc/save_own_expertise' and old.user_id=auth.uid()
       and current_query()=$command$delete from private.own_expertise_links where user_id=$1::text::uuid and topic_id=$2::text::uuid and not verified$command$))"#,
    ),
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
    Effect(
        "private.job_substitutions",
        "AFTER UPDATE OF status",
        "reconcile_directed_marketplace_offer",
        "reconcile_directed_marketplace_offer_trigger",
        "2fa164d7f95f77c040145e18518e540da7802420630d9e439aa4f7474a2d968e",
        Some(("handoff", "handoff")),
        DIRECTED,
    ),
    Effect(
        "private.emergency_assignment_days",
        "AFTER INSERT",
        "retire_emergency_legacy_handover",
        "retire_new_emergency_legacy_handover",
        "f8631119c9f6cf92399d0ca0e315a848383adc7b7413acc51f3349659a436f81",
        Some(("sick_day", "replacement day")),
        EMERGENCY,
    ),
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // The trigger wrappers delegate to these functions. A changed helper
    // invalidates the native implementation even if its wrapper is intact.
    for (name, digest) in [
        (
            "reconcile_directed_marketplace_offer",
            "1c3b56d292e20f525a35a98aae76c02784085b67cec855c9337c8283b9c10a00",
        ),
        (
            "retire_emergency_legacy_handover",
            "e6e6038ec914a96906974d2035fc6aea422ec1c332af270249aa5d60ae74c62a",
        ),
    ] {
        writeln!(
            out,
            "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{name}(uuid)'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
        )?;
    }
    guard(out, login, EFFECTS)
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    EFFECTS.iter().map(Effect::trigger_pin).collect()
}
impl Effect {
    pub(super) const fn new(
        table: &'static str,
        event: &'static str,
        name: &'static str,
        function: &'static str,
        digest: &'static str,
        handled: &'static str,
    ) -> Self {
        Self(table, event, name, function, digest, None, handled)
    }
}
pub(super) fn guard(out: &mut impl Write, login: &str, effects: &[Effect]) -> io::Result<()> {
    for effect in effects {
        guard_retaining(out, login, effect, "")?;
    }
    Ok(())
}

pub(super) fn guard_retaining(
    out: &mut impl Write,
    login: &str,
    effect: &Effect,
    condition: &str,
) -> io::Result<()> {
    let Effect(table, event, name, function, digest, legacy, handled) = effect;
    let original_when = if condition.is_empty() {
        String::new()
    } else {
        format!(" WHEN ({condition})")
    };
    let retained = if condition.is_empty() {
        String::new()
    } else {
        format!("({condition}) and ")
    };
    let handled = match *name {
        "bump_job_terms" => format!(
            "({handled}) and ({})",
            super::business_activity::terms_commands()
        ),
        "guard_course_dedicated_document" | "support_course_resource_guard" => {
            super::course_ownership::command(handled)
        }
        "clear_role_offer_public_rate" => super::commission_hooks::cleared_rate(),
        _ => super::activity_guard(handled),
    };
    let scheduled = if *name == "job_lifecycle_revision" {
        // Recreate the historical trigger exactly for upgrades. Only the
        // typed publication DAO issues updates in the maintenance process.
        const SCHEDULED_OFFER_UPDATE: &str = "update portal_publication.publish set status=$1,lifecycle_version=$3 where lifecycle_version=$2 and status='draft'";
        format!(
            "or (session_user='luminovia_publication'::name and current_user=session_user
            and pg_trigger_depth()=0 and old.status='draft' and new.status in ('published','filled')
            and new.id=old.id and new.lifecycle_version::bigint=old.lifecycle_version::bigint+1
            and old.id::text=current_setting('luminovia.publication_target',true)
            and current_setting('luminovia.publication_stage',true)='open'
            and current_query() collate \"C\" in ($scheduled${}$scheduled$, $scheduled${}$scheduled$))",
            SCHEDULED_OFFER_UPDATE,
            luminovia_backend::invoice_repository::worker_receipts_dao::publication_signature()
        )
    } else {
        String::new()
    };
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
 and (pg_get_triggerdef(t.oid)=$original${shape}{original_when} {call}$original$
 {old}
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ({retained}((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and ({handled})) {scheduled}) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
    )
}
