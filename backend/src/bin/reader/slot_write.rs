use super::revision_compat::query_predicate;
use luminovia_backend::invoice_repository::slot_write::{self, Target};
use std::io::{self, Write};

const LEGACY_PROFILE_HASH: &str =
    "80f72ca34a0a822b21e6d920fa2b063eced10c65c1bcfee3588bbec4168fe851";
const LEGACY_BUSY_HASH: &str = "4557090b4e251980569b6113c60bf51e385f624bddbcb48598a84a4c8e90c5bb";

const LEGACY_ACADEMY_HASH: &str =
    "badf0f8f0c40ed6db98a2b6af6a866fcfbe8aeafeac89da9b049b3a70b559009";

pub(super) fn academy_predicate() -> io::Result<String> {
    query_predicate(
        "academy_staff_boundaries",
        &[&slot_write::academy_signature()],
        &[LEGACY_ACADEMY_HASH],
    )
}

fn legacy_insert_hash(target: Target) -> &'static str {
    match target {
        Target::Allocate => "35a51ae6a92424f2ec66768fcb61860466e633e320ac86366caaf1a262817366",
        Target::Import => "aa2d7ef0ec34abf71eab911f098baba5939fc8a411b65d9c0cf9604e3b0a5b96",
        Target::Recorded => "acda637252bd978fa4305c03d55adccb5ab406234a911bc406bb2bf0b9dd1970",
        Target::Correction => "fbbb68ce8dbc88f7ffa8c2a7d02bb706505c672ee74607a42df10b1600391e5c",
        Target::Consent => "69c1bb5cf200f1283532756a43f818deeeab04116d0dacdfd6c5fc7df0ab216a",
        Target::Academy => "041c7f71e7c85b0a28c443c1e80db619b4aa1d4ced7b56a2f72a5249474f702e",
    }
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut claims = Vec::new();
    let mut commands = Vec::new();
    for t in Target::ALL {
        let (source, slots) = t.views();
        claims.push(format!("(current_setting('luminovia.slot_source',true)='{source}' and exists(select from private.{source} a where a.id=c.id and a.lecturer_id=c.lecturer_id))"));
        let command = query_predicate(
            slots,
            &[&slot_write::insert_signature(t)],
            &[legacy_insert_hash(t)],
        )?;
        commands.push(format!(
            "(current_setting('luminovia.slot_source',true)='{source}' and {command})"
        ));
    }
    let claims = claims.join(" or ");
    let commands = commands.join(" or ");
    let profile = query_predicate(
        "slot_writer_profile",
        &[&slot_write::profile_signature()],
        &[LEGACY_PROFILE_HASH],
    )?;
    let busy = query_predicate(
        "slot_writer_busy",
        &[&slot_write::busy_signature()],
        &[LEGACY_BUSY_HASH],
    )?;
    writeln!(
        out,
        r#"create or replace view private.slot_writer_target with(security_barrier=true) as
 select c.lecturer_id from public.job_claims c
 where session_user='{login}'::name and current_user='authenticated'::name
 and auth.uid() is not null and current_setting('request.method',true)='POST'
 and c.id=nullif(current_setting('luminovia.slot_claim',true),'')::uuid
 and c.lecturer_id=nullif(current_setting('luminovia.slot_teacher',true),'')::uuid
 and c.status='confirmed' and ({claims});
create or replace view private.slot_writer_profile with(security_barrier=true) as
 select id from public.profiles where active and id in(select lecturer_id from private.slot_writer_target)
 and {profile} with local check option;
create or replace view private.slot_writer_busy with(security_barrier=true) as
 select starts_at,ends_at from public.lecturer_availability where kind='unavailable'
 and user_id in(select lecturer_id from private.slot_writer_target) and {busy};
revoke all on private.slot_writer_profile,private.slot_writer_busy,private.slot_writer_target from public,anon,authenticated,service_role;
grant select,update(id) on private.slot_writer_profile to authenticated;
grant select on private.slot_writer_busy to authenticated;
select (case when exists(select from pg_trigger t where t.tgrelid='public.assignment_sessions'::regclass
 and t.tgname='assignment_availability_guard' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.check_assignment_availability()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='75344c94b99e3792ce829a0653a47271d5e45f40d6cd5a590f31d832c2911d62'
 and (pg_get_triggerdef(t.oid)='CREATE TRIGGER assignment_availability_guard BEFORE INSERT OR UPDATE OF lecturer_id, starts_at, ends_at, released_at ON public.assignment_sessions FOR EACH ROW EXECUTE FUNCTION private.check_assignment_availability()'
 or obj_description(t.oid,'pg_trigger')='Luminovia Rust session admission v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')))
 then '{login}' else '' end)::regrole;
create or replace trigger assignment_availability_guard before insert or update of lecturer_id,starts_at,ends_at,released_at on public.assignment_sessions
for each row when ((session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0
 and new.claim_id::text=current_setting('luminovia.slot_claim',true) and new.lecturer_id::text=current_setting('luminovia.slot_teacher',true)
 and ({commands})) is not true) execute function private.check_assignment_availability();
select format('comment on trigger assignment_availability_guard on public.assignment_sessions is %L',
 'Luminovia Rust session admission v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex'))
 from pg_trigger t where t.tgrelid='public.assignment_sessions'::regclass and t.tgname='assignment_availability_guard'
\gexec"#
    )
}

#[test]
fn installer_gates_the_generated_and_previous_slot_commands() {
    let mut output = Vec::new();
    install(&mut output, "slot_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    for target in Target::ALL {
        let (source, _) = target.views();
        let current = slot_write::insert_signature(target);
        let digest = legacy_insert_hash(target);
        assert!(output.contains(&format!(
            "current_setting('luminovia.slot_source',true)='{source}' and {}",
            query_predicate("fixture", &[&current], &[digest]).unwrap()
        )));
    }
    for (current, digest) in [
        (slot_write::profile_signature(), LEGACY_PROFILE_HASH),
        (slot_write::busy_signature(), LEGACY_BUSY_HASH),
    ] {
        assert!(output.contains(&query_predicate("fixture", &[&current], &[digest]).unwrap()));
    }
    assert!(
        academy_predicate()
            .unwrap()
            .contains(&slot_write::academy_signature())
    );
    assert!(academy_predicate().unwrap().contains(LEGACY_ACADEMY_HASH));
}
