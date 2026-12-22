//! One installer for plain row hooks migrated to Rust. Never disable a hook
//! globally. A regular PostgREST writer still runs the original function, as
//! does the command login outside the corresponding scoped operation.
use std::io::{self, Write};

mod academy_capacity {
    //! Two independently provisioned logins share a single enrolment trigger.
    //! Keep the other installer’s login in the verified trigger comment. Empty
    //! login slots never match a PostgreSQL session.
    use super::business_activity::sql;
    use luminovia_backend::invoice_repository::activity_fingerprint;
    use std::io::{self, Write};

    const FUNCTION_SHA: &str = "6469ba6184d9782dced9a30ee3513a684d1352a050269701da10d5cb2a551227";

    const LEGACY_INTEGRATION_ENROL_SHA: &str =
        "0068c47cc10d3ad985272a8dc0f196f590a1649c6cde4caa94124d1937230ff2";

    pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
        vec![(
            "public.course_enrolments".into(),
            "academy_course_capacity".into(),
            "guard_academy_course_capacity".into(),
            FUNCTION_SHA.into(),
        )]
    }

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        // The pin projection is scoped to the actor, route, run and learner.
        facts(
            out,
            login,
            "command",
            "authenticated",
            "select run_id,learner_id from private.learning_pin_scope",
        )?;
        trigger(out, login, true)
    }

    pub(crate) fn install_worker(out: &mut impl Write, login: &str) -> io::Result<()> {
        facts(
            out,
            login,
            "ciw",
            "service_role",
            "select course run_id,user_id learner_id from private.ciw_target",
        )?;
        trigger(out, login, false)
    }

    fn facts(
        out: &mut impl Write,
        login: &str,
        prefix: &str,
        role: &str,
        scope: &str,
    ) -> io::Result<()> {
        writeln!(
            out,
            r#"create or replace view private.{prefix}_course_capacity with(security_barrier=true) as
 select s.run_id,s.learner_id,i.edition::text edition,r.published,
        d.run_id is not null draft,d.learner_capacity
 from ({scope}) s join public.course_runs r on r.id=s.run_id
 left join private.academy_course_draft_requests d on d.run_id=s.run_id
 cross join private.installation_identity i
 where session_user='{login}'::name and current_user='{role}'::name and i.singleton;
create or replace view private.{prefix}_course_others with(security_barrier=true) as
 select true occupied from private.{prefix}_course_capacity c
 join public.course_enrolments e on e.course_run_id=c.run_id and e.user_id<>c.learner_id
 where e.status in ('enrolled','completed');
revoke all on private.{prefix}_course_capacity,private.{prefix}_course_others from public,anon,authenticated,service_role;
grant select on private.{prefix}_course_capacity,private.{prefix}_course_others to {role};"#
        )
    }

    fn digest(statement: &str) -> String {
        activity_fingerprint(statement)
    }

    fn trigger(out: &mut impl Write, login: &str, command: bool) -> io::Result<()> {
        let event = "BEFORE INSERT OR UPDATE OF status, course_run_id, user_id";
        let name = "academy_course_capacity";
        let table = "public.course_enrolments";
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let call = "EXECUTE FUNCTION private.guard_academy_course_capacity()";
        let function = FUNCTION_SHA;
        let [
            create_registration,
            update_registration,
            cancel_registration,
        ] = luminovia_backend::invoice_repository::registration_statements().map(digest);
        let manage = digest(sql::CREATED_ENROL_WRITE_REGISTRATION);
        let update = digest(sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION);
        use luminovia_backend::invoice_repository::ScopedWrite;
        let typed_assign = digest(ScopedWrite::Assign.signature());
        let typed_restore = digest(ScopedWrite::Restore.signature());
        let typed_remove = digest(ScopedWrite::Revoke.signature());
        let assign = digest(sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS);
        let restore = digest(sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS);
        let enrol = digest(sql::CREATED_PATH_ENROL_COURSES);
        let typed_path =
            digest(luminovia_backend::invoice_repository::ScopedWrite::path_signature());
        let cancel = digest(sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2);
        let remove = digest(sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS);
        let revoke = digest(sql::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS);
        let typed_revoke =
            digest(luminovia_backend::invoice_repository::academy_enrolment_signature());
        let integration = LEGACY_INTEGRATION_ENROL_SHA;
        let typed_integration =
            digest(luminovia_backend::invoice_repository::scoped_worker_dao::enrol_signature());
        let hash = "encode(sha256(convert_to(current_query(),'UTF8')),'hex')";
        let route = "current_setting('request.path',true)";
        let seal = "encode(sha256(convert_to(roles||':'||ddl,'UTF8')),'hex')";
        let marker = "Luminovia Rust academy capacity v1";
        let (slot, other) = if command {
            ("cap_api", "cap_worker")
        } else {
            ("cap_worker", "cap_api")
        };
        writeln!(
            out,
            r#"lock table {table} in share row exclusive mode;
with previous as (
 select pg_get_triggerdef(t.oid) ddl,obj_description(t.oid,'pg_trigger') marker
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.guard_academy_course_capacity()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{function}'
), known as (
 select *,split_part(marker,':',2)||':'||split_part(marker,':',3) roles from previous
), checked as (
 select case when ddl=$original${shape} {call}$original$ then ''
 else split_part(marker,':',{other_index}) end other_login
 from known where ddl=$original${shape} {call}$original$ or (
 starts_with(ddl,$start${shape} WHEN $start$)
 and roles ~ '^[a-z0-9_]*:[a-z0-9_]*$' and marker='{marker}:'||roles||':'||{seal})
)
select '{login}' {slot},(select other_login from checked) {other},
 (case when exists(select from checked) then '{login}' else '' end)::regrole cap_verified
 \gset
create or replace trigger {name} {event} on {table} for each row
 when ((pg_trigger_depth()=0 and (
  (session_user=:'cap_api'::name and current_user='authenticated'::name and new.status='removed' and (
    ({route}='/rpc/manage_course_enrolment' and {hash} in ('{manage}','{update}','{create_registration}','{update_registration}'))
    or ({route}='/rpc/cancel_own_course_enrolment' and {hash} in ('{cancel}','{cancel_registration}'))
    or ({route}='/rpc/remove_company_participant' and {hash} in ('{remove}','{typed_remove}'))
    or ({route}='/rpc/academy_set_member_role' and {hash} in ('{revoke}','{typed_revoke}'))))
  or (new.status in ('enrolled','completed')
   and current_setting('luminovia.capacity_checked',true)='v1/'||new.course_run_id::text||'/'||new.user_id::text||'/'||new.status::text
   and ((session_user=:'cap_api'::name and current_user='authenticated'::name and (
     ({route}='/rpc/manage_course_enrolment' and {hash} in ('{manage}','{update}','{create_registration}','{update_registration}'))
     or ({route}='/rpc/assign_company_participant_courses' and {hash} in ('{assign}','{restore}','{typed_assign}','{typed_restore}'))
     or ({route} in ('/rpc/enrol_learning_program','/rpc/start_learning_program_course') and {hash} in ('{enrol}','{typed_path}'))))
    or (session_user=:'cap_worker'::name and current_user='service_role'::name
     and current_setting('luminovia.ciw_purpose',true)='course-enrolment' and {hash} in ('{integration}','{typed_integration}'))))
 )) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L','{marker}:'||roles||':'||{seal})
 from (select pg_get_triggerdef(t.oid) ddl,:'cap_api'||':'||:'cap_worker' roles
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}') installed
 \gexec"#,
            other_index = if command { 3 } else { 2 }
        )?;
        super::participant_activity::install(out, login, command, integration)
    }
}
pub(super) use academy_capacity::install_worker as install_capacity_worker;
mod assignment_snapshot {
    use super::business_activity::sql as claims;
    use crate::participant_hooks::{Trigger, fingerprint, rolling_fingerprint};
    use std::io::{self, Write};
    // SHA-256 of the previous writer commands, retained only for rolling upgrades.
    const PRIOR_CHECK: &str = "0709473a81e06c0a10e582c5285ebdb32616826219366e1c1eb54c81335b7b47";
    const PRIOR_SAVE: &str = "972173688ea4a0d2e889d9c4f38cc850a024a09d49bed9eefcfc4b75fb093cb6";
    const PRIOR_COPY: &str = "bd2754e1adbacafeea1abf4d99eec88ee36d7af8d68fa358d53d7ee49c9b4b85";

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        let commands = fingerprint(&[
            claims::CREATED_ALLOCATE_CLAIMS,
            luminovia_backend::invoice_repository::JobCommand::Claim.signature(),
            claims::CREATED_PLAN_CAT_CLAIMS,
            luminovia_backend::invoice_repository::RecordedWrite::Claim.signature(),
            claims::CREATED_IMPORT_CLAIMS,
            luminovia_backend::invoice_repository::IntakeWrite::Claim.signature(),
            luminovia_backend::invoice_repository::AcademyWrite::Claim.signature(),
            claims::CREATED_ACADEMY_STAFF_CLAIM,
        ]);
        let [typed_read, typed_save, typed_copy] =
            luminovia_backend::invoice_repository::assignment_snapshot_signatures();
        let read = rolling_fingerprint(&[typed_read], &[PRIOR_CHECK]);
        let copy = rolling_fingerprint(&[typed_copy], &[PRIOR_COPY]);
        let save = rolling_fingerprint(&[typed_save, typed_copy], &[PRIOR_SAVE, PRIOR_COPY]);
        // The authoring installer verifies the common delivery helpers. Scope
        // the projection to our freshly inserted claim, including savepoints.
        writeln!(
            out,
            r#"create or replace view private.assignment_snapshot_claim with(security_barrier=true) as
 select c.id claim_id,c.job_id,j.course_run_id from public.job_claims c join public.jobs j on j.id=c.job_id
 where session_user='{login}'::name and current_user='authenticated'::name
 and c.id=nullif(current_setting('luminovia.delivery_claim',true),'')::uuid and c.status='confirmed'
 and c.xmin in(select transactionid from pg_locks where pid=pg_backend_pid() and locktype='transactionid'
 and mode='ExclusiveLock' and granted)
 and (c.id in(select id from private.allocate_claims)
 or c.id in(select id from private.import_claims)
 or c.id in(select id from private.plan_cat_claims)
 or c.id in(select id from private.academy_staff_claim));
drop view if exists private.assignment_session_checks, private.assignment_snapshot_payload;
drop view if exists private.assignment_snapshot_config;
-- Internal source only. A left join preserves unassigned sessions for
-- validation and preserves distinct job positions at the same course slot.
create or replace view private.assignment_snapshot_source with(security_barrier=true) as
 select c.claim_id,p.id position_id,s.id session_id,s.starts_at,s.ends_at,
 d.defaults base,o.config delta,m.company_platform
 from private.assignment_snapshot_claim c
 join public.course_sessions s on s.course_run_id=c.course_run_id
 join private.training_course_delivery d on d.course_run_id=s.course_run_id
 left join private.training_session_delivery o on d.overrides_enabled and o.course_session_id=s.id
 left join private.course_meeting_links m on m.course_run_id=s.course_run_id
 left join public.job_sessions p on p.job_id=c.job_id and p.course_session_id=s.id;
create or replace view private.assignment_snapshot_facts with(security_barrier=true) as
 select position_id,case when position_id is not null then session_id end session_id,
 case when position_id is not null then starts_at end starts_at,
 case when position_id is not null then ends_at end ends_at,
 base->'mode' base_mode,delta->'mode' slot_mode,
 case when company_platform is not true then base->'meeting_platform' end base_platform,
 case when company_platform is not true then delta->'meeting_platform' end slot_platform,
 case when company_platform is not true then coalesce(delta->'meeting_url',base->'meeting_url') end meeting_url,
 jsonb_typeof(base->'venue') base_venue,jsonb_typeof(delta->'venue') slot_venue,company_platform,
 case when position_id is not null then array(select jsonb_object_keys(base)) end base_keys,
 case when position_id is not null then array(select jsonb_object_keys(delta)) end slot_keys
 from private.assignment_snapshot_source where {read};
create or replace view private.assignment_snapshot_sealed with(security_barrier=true) as
 select claim_id,position_id,session_id,base,delta from private.assignment_snapshot_source
 where {copy} and position_id is not null;
create or replace view private.assignment_snapshot_write with(security_barrier=true) as
 select claim_id,sessions from private.training_assignment_delivery
 where {save} and claim_id in(select claim_id from private.assignment_snapshot_claim) with local check option;
revoke all on private.assignment_snapshot_claim,private.assignment_snapshot_source,private.assignment_snapshot_facts,
 private.assignment_snapshot_sealed,private.assignment_snapshot_write from public,anon,authenticated,service_role;
grant select on private.assignment_snapshot_claim,private.assignment_snapshot_facts,private.assignment_snapshot_sealed to authenticated;
grant insert(claim_id,sessions) on private.assignment_snapshot_write to authenticated;"#
        )?;
        Trigger {
            table: "public.job_claims",
            event: "AFTER INSERT",
            name: "training_assignment_delivery",
            function: "capture_training_assignment_delivery",
            args: "",
            digest: "a70f0245dde8f790b1f28efccc30b570d7076b1e895b28fb85e8b098f38b9d88",
            original: "",
        }
        .install(
            out,
            login,
            &format!(
                "current_user='authenticated'::name and new.status='confirmed' and {commands}"
            ),
        )
    }

    #[test]
    fn sealed_projection_remains_exclusive_to_the_two_copy_writers() {
        let mut buffer = Vec::new();
        install(&mut buffer, "fixture_login").unwrap();
        let ddl = String::from_utf8(buffer).unwrap();
        let sealed = ddl
            .split_once("create or replace view private.assignment_snapshot_sealed")
            .unwrap()
            .1
            .split_once("create or replace view private.assignment_snapshot_write")
            .unwrap()
            .0;
        let [read, save, copy] =
            luminovia_backend::invoice_repository::assignment_snapshot_signatures();
        assert!(sealed.contains(&rolling_fingerprint(&[copy], &[PRIOR_COPY])));
        assert!(!sealed.contains(PRIOR_SAVE));
        assert!(!sealed.contains(PRIOR_CHECK));
        assert!(ddl.contains(&rolling_fingerprint(&[read], &[PRIOR_CHECK])));
        assert!(ddl.contains(&rolling_fingerprint(
            &[save, copy],
            &[PRIOR_SAVE, PRIOR_COPY]
        )));
    }
}
#[path = "authoring.rs"]
mod authoring;
mod avatar {
    //! Only use the native reservation decision for the exact submitted metadata.
    //! Nested SQL and other writers retain the original metadata checks.
    use super::business_activity::sql;
    use luminovia_backend::invoice_repository::activity_fingerprint;
    use std::io::{self, Write};

    const LEGACY_INSERT_VERSION_SHA: &str =
        "c3a2fc644c4960dbdbe086513b4ae4b78c5510a878d081be49450174b6e8e5c2";

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        let [create, edit, _, insert] =
            luminovia_backend::invoice_repository::reservation_signatures();
        let document_writes = [
            sql::CREATED_RESERVATION_WRITE_DOCUMENT,
            sql::REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT,
            create,
            edit,
        ]
        .map(activity_fingerprint);
        let version_writes = [
            LEGACY_INSERT_VERSION_SHA.to_owned(),
            activity_fingerprint(insert),
        ];
        for (table, event, name, function, digest, fingerprints, identity) in [
            (
                "public.documents",
                "BEFORE INSERT OR UPDATE OF kind, scope, owner_id, uploaded_by, mime_type, size_bytes",
                "documents_avatar_metadata",
                "validate_avatar_document_metadata",
                "b4ed906eb5795064d2d9f2dd915746873ae6a2642f9159bb0d7c9b33f1410ff7",
                document_writes.as_slice(),
                "new.id::text=current_setting('luminovia.resv_document',true)
 and new.kind=current_setting('luminovia.resv_kind',true)
 and new.scope=current_setting('luminovia.resv_scope',true)
 and new.owner_id::text=current_setting('luminovia.resv_owner',true)
 and (new.kind<>'avatar' or new.uploaded_by=auth.uid() and new.owner_id=auth.uid())",
            ),
            (
                "public.document_versions",
                "BEFORE INSERT OR UPDATE OF document_id, mime_type, size_bytes",
                "versions_avatar_metadata",
                "validate_avatar_version_metadata",
                "f2e54d09f5f83ebd8e18519794fb9ddd019f52f6ecf425107c4999626411ee14",
                version_writes.as_slice(),
                "new.id::text=current_setting('luminovia.resv_version',true)
 and new.document_id::text=current_setting('luminovia.resv_document',true)
 and new.uploaded_by=auth.uid()",
            ),
        ] {
            let hashes = fingerprints
                .iter()
                .map(|pin| format!("'{pin}'"))
                .collect::<Vec<_>>()
                .join(",");
            let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
            let call = format!("EXECUTE FUNCTION private.{function}()");
            let seal = format!(
                "'Luminovia Rust {name} {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
            );
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST'
 and auth.uid() is not null and ({identity})
 and new.mime_type=current_setting('luminovia.resv_checked_mime',true)
 and new.size_bytes::text=current_setting('luminovia.resv_checked_size',true)
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
            )?;
        }
        Ok(())
    }
}
#[path = "business_activity.rs"]
mod business_activity;
mod native_zones;
pub(super) use business_activity::{activity_guard, activity_view, prior_pin_guard};
#[path = "claim_rules.rs"]
mod claim_rules;
mod commission_hooks {
    //! Only validated changes made through the locked commission_job path.
    //! Other billing tables, defaults, emergency days and copies retain the guards.
    use std::io::{self, Write};
    // SHA-256 of the previous writer commands, retained only for rolling upgrades.
    const PRIOR_INSERT: &str = "49a87de5b3d48beb6d4e31f4f82335dc5c54a7003af63e892825ecf176ea288d";
    const PRIOR_UPDATE: &str = "15cd3febbfb46abef3847d8c7178e95de8c521ae829cecf706e06160882acba8";
    use crate::{
        commands::{path, setting},
        trigger_catalogue::signature_hash,
        trigger_verification::{Guard, Trigger},
    };
    use luminovia_backend::invoice_repository::{
        activity_fingerprint, commission_quote_signatures,
    };
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, QueryBuilder};
    fn cleared() -> Expr {
        let [insert, update] = commission_quote_signatures();
        let allowed = signature_hash(Func::cust("pg_catalog.current_query").into()).is_in([
            activity_fingerprint(insert),
            activity_fingerprint(update),
            PRIOR_INSERT.to_owned(),
            PRIOR_UPDATE.to_owned(),
        ]);
        path()
            .is_in([
                "/rpc/set_job_commission",
                "/rpc/set_job_commission_daily",
                "/rpc/set_job_commission_fixed_total",
            ])
            .and(setting("luminovia.offer_split").eq("rust-v1"))
            .and(
                Expr::col(("new", "job_id"))
                    .cast_as("text")
                    .eq(setting("luminovia.commission_job")),
            )
            .and(
                Expr::col(("new", "organisation_id"))
                    .cast_as("text")
                    .eq(setting("luminovia.commission_org")),
            )
            .and(Expr::col(("new", "pricing_mode")).eq("role_split"))
            .and(allowed)
    }
    fn render(expr: Expr) -> String {
        let mut output = String::new();
        PostgresQueryBuilder.prepare_expr(&expr, &mut output);
        output
    }
    pub(super) fn cleared_rate() -> String {
        render(cleared())
    }
    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        let handled = Expr::custom_keyword("SESSION_USER")
            .eq(Expr::val(login).cast_as("name"))
            .and(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")),
            )
            .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
            .and(cleared());
        let predicate = render(handled.is_not(true));
        for &(name, event, function, digest) in HOOKS {
            let table = TABLE;
            let trigger = Trigger {
                table,
                name,
                event,
                function,
                guard: Guard::Commission { digest },
            };
            let verify = trigger.verify(login, "");
            let seal = trigger.comment(login);
            writeln!(
                out,
                r#"{verify};
create or replace trigger {name} {event} on {table} for each row
 when ({predicate})
 EXECUTE FUNCTION private.{function}();
{seal}
 \gexec"#
            )?;
        }
        Ok(())
    }
    const TABLE: &str = "private.job_commission_offers";
    const HOOKS: &[(&str, &str, &str, &str)] = &[
        (
            "company_internal_billing_guard",
            "BEFORE INSERT OR UPDATE OF job_id",
            "guard_company_internal_billing",
            "e337aa51b21f01e558aa5e895552d7cd7940e487eecdbade573b7bc25fce981f",
        ),
        (
            "training_block_commission_guard",
            "BEFORE INSERT OR UPDATE",
            "guard_training_block_commission",
            "43949c6f6f4aef9a9ea7289acedd996b0d3073a265359e737849b914cd13e383",
        ),
    ];
    pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
        HOOKS
            .iter()
            .map(|&(name, _, func, hash)| (TABLE.into(), name.into(), func.into(), hash.into()))
            .collect()
    }

    #[test]
    fn quote_gate_retains_previous_and_current_writers_under_the_same_scope() {
        let gate = cleared_rate();
        let current = luminovia_backend::invoice_repository::commission_quote_signatures();
        let gate = gate.as_str();
        for pin in current
            .map(activity_fingerprint)
            .iter()
            .map(String::as_str)
            .chain([PRIOR_INSERT, PRIOR_UPDATE])
        {
            assert_eq!(gate.matches(pin).count(), 1);
        }
        for scope in [
            "luminovia.commission_job",
            "luminovia.commission_org",
            "luminovia.offer_split",
        ] {
            assert!(gate.contains(scope));
        }
    }
}
#[path = "course_hooks.rs"]
mod course_hooks;
#[path = "course_ownership.rs"]
mod course_ownership;
mod invoice_authority {
    //! Only the native writer can handle active lines after it validated all
    //! claim terms in this serializable transaction. Preserve the original check
    //! on other statements, earlier binaries, nested writes and other logins.
    use super::business_activity::sql;
    use std::io::{self, Write};

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        let insert = sql::CREATED_SUBMISSION_WRITE_ITEMS;
        let typed_insert = luminovia_backend::invoice_repository::invoice_item_statement();
        let review = luminovia_backend::invoice_repository::invoice_review_statement();
        let shape = "CREATE TRIGGER invoice_item_active_claim BEFORE INSERT OR UPDATE OF active, claim_id, interim ON public.invoice_items FOR EACH ROW";
        let call = "EXECUTE FUNCTION private.invoice_item_requires_confirmed_claim()";
        let seal = format!(
            "'Luminovia Rust invoice authority {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"lock table public.invoice_items in share row exclusive mode;
select (case when exists(select from pg_trigger t
 where t.tgrelid='public.invoice_items'::regclass and t.tgname='invoice_item_active_claim'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.invoice_item_requires_confirmed_claim()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='30be5163b6f1be99f08a6dfa6b1eaf1be5524d99a1a2b76cb8efc120a188d8b3'
 and (pg_get_triggerdef(t.oid)=$original${shape} {call}$original$
 or (starts_with(pg_get_triggerdef(t.oid),$prefix${shape} WHEN $prefix$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
CREATE OR REPLACE TRIGGER invoice_item_active_claim BEFORE INSERT OR UPDATE OF active, claim_id, interim ON public.invoice_items FOR EACH ROW
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and auth.uid() is not null and current_setting('request.method',true)='POST'
 and current_setting('transaction_isolation')='serializable' and pg_trigger_depth()=0
 and new.active and new.invoice_id::text=current_setting('luminovia.authorised_invoice',true)
 and ((current_setting('request.path',true) in ('/rpc/submit_invoice','/rpc/submit_exception_invoice','/rpc/submit_invoice_series_entry')
       and (current_query() collate "C"=$submit${typed_insert}$submit$
            or encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate "C"='{insert}'))
   or (current_setting('request.path',true)='/rpc/review_invoice'
       and new.invoice_id::text=current_setting('luminovia.review_invoice',true)
       and current_query() collate "C"=$review${review}$review$))) is not true)
 {call};
select format('comment on trigger invoice_item_active_claim on public.invoice_items is %L',{seal})
 from pg_trigger t where t.tgrelid='public.invoice_items'::regclass and t.tgname='invoice_item_active_claim'
\gexec"#
        )
    }

    #[test]
    fn previous_submission_is_pinned_and_current_write_stays_exact() {
        let mut output = Vec::new();
        install(&mut output, "writer_login").unwrap();
        let rendered = String::from_utf8(output).unwrap();
        let prior = sql::CREATED_SUBMISSION_WRITE_ITEMS;
        let current = luminovia_backend::invoice_repository::invoice_item_statement();
        assert_eq!(prior.len(), 64);
        assert_eq!(rendered.matches(prior).count(), 1);
        assert!(rendered.contains(&format!(
            "encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate \"C\"='{prior}'"
        )));
        assert!(rendered.contains(&format!(
            "current_query() collate \"C\"=$submit${current}$submit$"
        )));
    }
}
#[path = "job_effects.rs"]
mod job_effects;
mod participant_activity {
    //! Installed alongside the paired enrolment writers. The academy capacity
    //! installer has already verified both login slots in this transaction.
    use super::business_activity::sql;
    use crate::participant_hooks::{Trigger, fingerprint, worker_fingerprint};
    use std::io::{self, Write};

    const DIGEST: &str = "2269a14116d884de3148b56e3d501d08a2a6f717eeb2e828350e5b2d6b093b4b";

    pub(super) fn install(
        out: &mut impl Write,
        login: &str,
        command: bool,
        integration: &'static str,
    ) -> io::Result<()> {
        let removal = fingerprint(&[
            sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP_2,
            luminovia_backend::invoice_repository::ScopedWrite::Remove.signature(),
            sql::UPDATED_ACADEMY_ROLE_PARTICIPANT_2,
            luminovia_backend::invoice_repository::academy_removal_signature(),
        ]);
        let [create, update, cancel] =
            *luminovia_backend::invoice_repository::registration_statements();
        let enrolment = fingerprint(&[
            create,
            update,
            cancel,
            sql::CREATED_ENROL_WRITE_REGISTRATION,
            sql::CREATED_PATH_ENROL_COURSES,
            luminovia_backend::invoice_repository::ScopedWrite::path_signature(),
            sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,
            luminovia_backend::invoice_repository::ScopedWrite::Assign.signature(),
            sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
            sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,
            sql::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS,
            luminovia_backend::invoice_repository::academy_enrolment_signature(),
            sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS,
            luminovia_backend::invoice_repository::ScopedWrite::Revoke.signature(),
            sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS,
            luminovia_backend::invoice_repository::ScopedWrite::Restore.signature(),
        ]);
        let worker = worker_fingerprint(
            &[integration],
            &[luminovia_backend::invoice_repository::scoped_worker_dao::enrol_signature()],
        );
        let (prefix, role, writes) = if command {
            (
                "command",
                "authenticated",
                format!("({enrolment} or {removal})"),
            )
        } else {
            ("ciw", "service_role", worker.clone())
        };
        writeln!(
            out,
            r#"select (case when encode(sha256(convert_to(pg_get_functiondef(
 'private.active_company_participant(uuid,uuid)'::regprocedure),'UTF8')),'hex')='e265a1d4dd9c6e275313d28da01d3a88f36793e5734d547c6189ae7ebf31599f'
 then '{login}' else '' end)::regrole;
create or replace view private.{prefix}_participant_internal with(security_barrier=true) as
 select true enabled from private.installation_identity where singleton and edition='internal'
 and session_user='{login}'::name and current_user='{role}'::name and {writes};
create or replace view private.{prefix}_participant_courses with(security_barrier=true) as
 select c.id course_run_id,m.user_id,c.organisation_id from public.course_runs c
 join private.company_participant_memberships m on m.organisation_id=c.organisation_id and m.status='active'
 join public.profiles p on p.id=m.user_id and p.active
 where exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.{prefix}_participant_internal);
create or replace view private.{prefix}_participant_events with(security_barrier=true) as
 select organisation_id,kind,occurred_at from private.company_participant_activity
 where exists(select from private.{prefix}_participant_internal)
 and kind in('course_enrolment_changed','association_removed') with local check option;
revoke all on private.{prefix}_participant_courses,private.{prefix}_participant_internal,
 private.{prefix}_participant_events from public,anon,authenticated,service_role;
grant select on private.{prefix}_participant_courses,private.{prefix}_participant_internal to {role};
grant insert(organisation_id,kind,occurred_at) on private.{prefix}_participant_events to {role};"#
        )?;
        let base = Trigger {
            table: "public.course_enrolments",
            event: "AFTER INSERT OR UPDATE OF status",
            name: "capture_company_participant_enrolment_change",
            function: "capture_company_participant_activity",
            args: "",
            digest: DIGEST,
            original: "",
        };
        let paired = format!(
            "(session_user=:'cap_api'::name and current_user='authenticated'::name and {enrolment})
     or (session_user=:'cap_worker'::name and current_user='service_role'::name and {worker})"
        );
        base.paired(out, login, &paired)?;
        if command {
            Trigger {
                table: "private.company_participant_memberships",
                event: "AFTER UPDATE OF status",
                name: "capture_consented_company_participant_removal",
                original: "((old.status = 'active'::text) AND (new.status = 'removed'::text))",
                ..base
            }
            .install(
                out,
                login,
                &format!("current_user='authenticated'::name and {removal}"),
            )?;
        }
        Ok(())
    }
}
mod role_locks {
    use std::io::{self, Write};

    // The five native command statements already lock the target profile before
    // modifying roles. Account replacement closes all active client links; the
    // Academy command closes the selected link and removes the client role only
    // after the last company assignment. Keep nested, Auth and legacy paths on
    // the original lock_compensation_role trigger. The MFA fence is never skipped.
    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        use super::business_activity::sql;
        use luminovia_backend::invoice_repository::activity_fingerprint;
        let [grant, revoke] =
            luminovia_backend::invoice_repository::academy_assignment_signatures();
        let allowed = [
        ("set_account_roles_checked", sql::REVIEWED_REPLACE_ROLES),
        ("set_account_roles_checked", luminovia_backend::invoice_repository::role_signature()),
        ("academy_set_management", luminovia_backend::invoice_repository::AcademyWrite::Grant.signature()),
        ("academy_set_management", luminovia_backend::invoice_repository::AcademyWrite::Revoke.signature()),
        ("academy_set_management", sql::CREATED_ACADEMY_MANAGE_MANAGEMENT_ROLE),
        ("academy_set_management", sql::DELETED_ACADEMY_MANAGE_MANAGEMENT_ROLE),
        ("academy_set_member_role", sql::CREATED_ACADEMY_ROLE_ASSIGNMENT),
        ("academy_set_member_role", sql::DELETED_ACADEMY_ROLE_ASSIGNMENT),
        ("academy_set_member_role", grant),
        ("academy_set_member_role", revoke),
    ].into_iter().map(|(route, statement)| {
        let digest = activity_fingerprint(statement);
        format!("(current_setting('request.path',true)='/rpc/{route}' and encode(sha256(convert_to(current_query(),'UTF8')),'hex')='{digest}')")
    }).collect::<Vec<_>>().join("\n or ");
        let seal = format!(
            "'Luminovia Rust role locks {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        let shape = "CREATE TRIGGER lock_compensation_role BEFORE INSERT OR DELETE OR UPDATE ON public.user_roles FOR EACH ROW";
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.user_roles'::regclass
 and t.tgname='lock_compensation_role' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.lock_compensation_role()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='6038adb212143036fcb61b17186561e122845084928b7c8fe4e9a2d038952e6a'
 and (pg_get_triggerdef(t.oid)='{shape} EXECUTE FUNCTION private.lock_compensation_role()'
 or (starts_with(pg_get_triggerdef(t.oid),'{shape} WHEN ') and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger lock_compensation_role before insert or delete or update on public.user_roles for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0
 and current_setting('request.method',true)='POST' and auth.uid() is not null and ({allowed})) is not true)
 execute function private.lock_compensation_role();
select format('comment on trigger lock_compensation_role on public.user_roles is %L',{seal})
 from pg_trigger t where t.tgrelid='public.user_roles'::regclass and t.tgname='lock_compensation_role'
 \gexec"#
        )
    }
}
#[path = "schedule_webhooks.rs"]
mod schedule_webhooks;
#[path = "single_capacity.rs"]
mod single_capacity;
#[path = "taxonomy.rs"]
mod taxonomy;
mod transition_activity {
    //! Claims and contact changes produce both a resource event and a specific
    //! state event. Both projections admit the same compiled statement only.
    use super::business_activity::sql;
    use crate::participant_hooks::{Trigger, fingerprint};
    use std::io::{self, Write};

    type JournalSource<'a> = (&'a str, &'a str, &'a str, &'a str, &'a [&'a str]);

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        let defaults = super::business_activity::statements_for(
            luminovia_backend::invoice_repository::class_activity_hooks(),
            "private.company_dispatch_settings",
        )?;
        let workspace_settings = super::business_activity::statement_for(
            luminovia_backend::invoice_repository::created_ws_edit_settings_hooks(),
            "private.course_workspace_settings",
        )?;
        let workspace_contact_update = super::business_activity::statement_for(
            luminovia_backend::invoice_repository::updated_ws_edit_settings_hooks(),
            "private.course_workspace_settings",
        )?;
        let hooks: &[JournalSource<'_>] = &[
            (
                "claim",
                "public.job_claims",
                "INSERT",
                "claim.confirmed",
                &[
                    luminovia_backend::invoice_repository::AcademyWrite::Claim.signature(),
                    sql::CREATED_ACADEMY_STAFF_CLAIM,
                    sql::CREATED_ALLOCATE_CLAIMS,
                    luminovia_backend::invoice_repository::JobCommand::Claim.signature(),
                    sql::CREATED_IMPORT_CLAIMS,
                    luminovia_backend::invoice_repository::IntakeWrite::Claim.signature(),
                    sql::CREATED_PLAN_CAT_CLAIMS,
                    luminovia_backend::invoice_repository::RecordedWrite::Claim.signature(),
                ],
            ),
            (
                "dispatch_contact",
                "private.company_dispatch_settings",
                "INSERT OR DELETE OR UPDATE OF contact_id",
                "company.dispatch_contact_changed",
                &[
                    sql::CREATED_CLASS_WRITE_DEFAULTS,
                    defaults[0],
                    defaults[1],
                    sql::REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS,
                ],
            ),
            (
                "course_contact",
                "private.course_workspace_settings",
                "INSERT OR DELETE OR UPDATE OF contact_id",
                "course.contact_changed",
                &[
                    sql::CREATED_OPERATIONAL_WORKSPACE,
                    luminovia_backend::invoice_repository::CourseWrite::operational_signature(),
                    sql::CREATED_CALENDAR_WORKSPACE,
                    luminovia_backend::invoice_repository::CourseWrite::workspace_signature(),
                    sql::CREATED_WS_EDIT_SETTINGS,
                    workspace_settings,
                    sql::UPDATED_WS_EDIT_SETTINGS,
                    workspace_contact_update,
                ],
            ),
        ];
        let mut permitted = Vec::new();
        crate::delivery_events::verify_activity(out, login)?;
        for &(suffix, table, event, action, queries) in hooks {
            let signed = format!(
                "current_user='authenticated'::name and {}",
                fingerprint(queries)
            );
            permitted.push(format!("(action='{action}' and {signed})"));
            Trigger {
                name: &format!("administration_activity_{suffix}"),
                table,
                event: &format!("AFTER {event}"),
                original: "",
                args: "",
                function: "capture_activity_state",
                digest: "0f99bb489f2a803503c78c2901521b0ef6ea8dacd3c18a3a54c7d4ffa74602c3",
            }
            .install(out, login, &signed)?;
        }
        // All four claims omit status. Refuse a schema that would create an
        // unconfirmed claim or suppress one of the original audit labels.
        let allow = permitted.join(" or ");
        writeln!(
            out,
            r#"select (case when exists(select from pg_attribute a join pg_attrdef d on d.adrelid=a.attrelid and d.adnum=a.attnum
 where a.attrelid='public.job_claims'::regclass and a.attname='status'
 and pg_get_expr(d.adbin,d.adrelid)=$status$'confirmed'::text$status$)
 then '{login}' else '' end)::regrole;
create or replace view private.command_transitions with(security_barrier=true) as
 select actor_id,action,resource_id from private.administration_activity
 where session_user='{login}'::name and pg_trigger_depth()=0 and actor_id=auth.uid() and resource_id is not null
 and ({allow}) with local check option;
 revoke all on private.command_transitions from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.command_transitions to authenticated;"#
        )
    }
}
struct Hook(&'static str, &'static str, &'static str, &'static str);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    authoring::install(out, login)?;
    avatar::install(out, login)?;
    assignment_snapshot::install(out, login)?;
    commission_hooks::install(out, login)?;
    invoice_authority::install(out, login)?;
    job_effects::install(out, login)?;
    single_capacity::install(out, login)?;
    business_activity::install(out, login)?;
    native_zones::install(out, login)?;
    transition_activity::install(out, login)?;
    course_hooks::install(out, login)?;
    course_ownership::install(out, login)?;
    schedule_webhooks::install(out, login)?;
    taxonomy::install(out, login)?;
    claim_rules::install(out, login)?;
    academy_capacity::install(out, login)?;
    super::role_admission::account(out, login)?;
    role_locks::install(out, login)?;
    for (flag, marker, hooks) in GROUPS {
        for Hook(table, event, name, func) in *hooks {
            let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
            writeln!(
                out,
                r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust {marker} v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.{flag}',true) is distinct from 'rust-v1')
 execute function private.{func}();
comment on trigger {name} on {table} is 'Luminovia Rust {marker} v1';"#
            )?;
        }
    }
    Ok(())
}
// Markers persist across upgrades, including the first two price triggers
// initially installed with replacement-day commands.
const GROUPS: &[(&str, &str, &[Hook])] = &[
    (
        "billing_event",
        "invoice commands",
        &[
            Hook(
                "public.invoices",
                "AFTER INSERT OR UPDATE OF status",
                "invoice_inbox_activity",
                "notify_invoice_activity",
            ),
            Hook(
                "public.invoices",
                "AFTER INSERT OR UPDATE OF status",
                "invoice_submission_review_receipt",
                "notify_invoice_submission_review",
            ),
            Hook(
                "public.payment_records",
                "AFTER INSERT",
                "payment_inbox_activity",
                "notify_invoice_payment",
            ),
        ],
    ),
    (
        "financial_amendment",
        "correction",
        &[Hook(
            "private.assignment_amendments",
            "AFTER INSERT",
            "capture_assignment_financial_amendment",
            "capture_assignment_financial_amendment",
        )],
    ),
    (
        "offer_split",
        "replacement day",
        &[Hook(
            "private.job_commission_offers",
            "BEFORE INSERT OR UPDATE",
            "normalize_role_offer",
            "normalize_role_offer",
        )],
    ),
];

pub(super) fn trigger_pins() -> Vec<(String, String, String, String)> {
    let mut pins = job_effects::trigger_pins();
    pins.extend(course_hooks::trigger_pins());
    pins.extend(taxonomy::trigger_pins());
    pins.extend(academy_capacity::trigger_pins());
    pins.extend(single_capacity::trigger_pins());
    pins.extend(business_activity::trigger_pins());
    pins.extend(commission_hooks::trigger_pins());
    pins.extend(claim_rules::trigger_pins());
    pins
}
