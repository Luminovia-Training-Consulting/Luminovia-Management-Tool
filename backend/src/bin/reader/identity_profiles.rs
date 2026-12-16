//! Optional profile creation for a reserved, newly created provider identity.
//! GoTrue still provisions synchronously. Never disable its signup hook or
//! the public ID immutability check for an update.
use sha2::{Digest, Sha256};
use std::io::{self, Write};

// Digest of the immediately preceding identity worker's INITIALIZE statement.
// Keep rollout compatibility without retaining a second executable writer.
const PRIOR_INITIALIZE: &str = "83291995c8d68db514c173231802d632f78c8718bf15034b0ec8344c3a4a15b3";
fn signatures() -> [String; 2] {
    let current =
        luminovia_backend::invoice_repository::identity_worker::identity_profile_signature();
    [
        PRIOR_INITIALIZE.to_owned(),
        format!("{:x}", Sha256::digest(current.as_bytes())),
    ]
}

/// A managed refresh cannot authorize a new statement digest or reinstate
/// revoked profile writes. Check the prior grant and both guarded triggers.
pub(super) fn require_installed(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [statement, typed] = signatures();
    writeln!(
        out,
        r#"select 1/(case when strpos(pg_get_viewdef('private.identity_initial_target'::regclass,false),'{statement}')>0
 and strpos(pg_get_viewdef('private.identity_initial_target'::regclass,false),'{typed}')>0
 and has_column_privilege('{login}','private.identity_initial_profile','id','INSERT')
 and has_column_privilege('{login}','private.identity_initial_profile','luminovia_user_id','INSERT')
 and has_column_privilege('{login}','private.identity_initial_delivery','user_id','INSERT')
 and has_column_privilege('{login}','private.identity_initial_delivery','time_zone','INSERT')
 and has_column_privilege('{login}','private.identity_initial_inbox','user_id','INSERT')
 and 2=(select count(*) from pg_trigger t where t.tgrelid='public.profiles'::regclass
 and t.tgname in ('initialize_delivery_preferences','initialize_notification_preferences')
 and not t.tgisinternal and t.tgenabled='O' and strpos(pg_get_triggerdef(t.oid),'{statement}')>0
 and strpos(pg_get_triggerdef(t.oid),'{typed}')>0)
 then 1 else 0 end);"#
    )
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [statement, typed] = signatures();
    writeln!(
        out,
        r#"create or replace view private.identity_initial_target with (security_barrier=true) as
 select u.id from private.identity_scope s join auth.users u on u.id=s.target
 where s.provision_profiles and s.actor<>s.target
 and to_jsonb(u)->>'deleted_at' is null and coalesce((to_jsonb(u)->>'banned_until')::timestamptz<=now(),true)
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ('{statement}','{typed}')
 and not exists(select from public.profiles p where p.id=u.id)
 and not exists(select from public.user_roles r where r.user_id=u.id)
 and (
 (s.op='creation' and exists(select from private.account_creation_requests r
    where r.id=s.request_id and r.status='reserved' and r.auth_user_id is null
    and r.actor_id=s.actor and r.email=lower(u.email) and u.created_at>=r.created_at))
 or (s.op='invitation' and exists(select from public.invitation_requests r
    where r.id=s.invitation and r.id=s.request_id and r.status='reserved' and r.auth_user_id is null
    and r.actor_id=s.actor and r.email=lower(u.email) and u.created_at>=r.created_at))
 or (s.op='academy' and exists(select from private.academy_account_requests r
    where r.id=s.request_id and r.installation_id=s.installation_id and r.status='reserved'
    and r.user_id is null and r.actor_id=s.actor and r.email=lower(u.email) and u.created_at>=r.created_at)));
 revoke all on private.identity_initial_target from public,anon,authenticated,service_role;"#
    )?;
    for (name, columns, table, target, permissions) in [
        (
            "profile",
            "id,luminovia_user_id,time_zone,active",
            "public.profiles",
            "id",
            "select,insert(id,luminovia_user_id)",
        ),
        (
            "delivery",
            "user_id,time_zone",
            "private.delivery_preferences",
            "user_id",
            "select(user_id),insert(user_id,time_zone)",
        ),
        (
            "inbox",
            "user_id",
            "private.notification_preferences",
            "user_id",
            "select(user_id),insert(user_id)",
        ),
    ] {
        writeln!(
            out,
            r#"create or replace view private.identity_initial_{name} with (security_barrier=true) as
 select {columns} from {table} where {target} in(select id from private.identity_initial_target)
 with local check option;
 revoke all on private.identity_initial_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.identity_initial_{name} to "{login}";"#
        )?;
    }
    // An explicit reference leaves the INSERT generator idle. The original
    // BEFORE trigger remains responsible for enforcing immutable IDs.
    writeln!(
        out,
        r#"select (case when exists(select from pg_trigger t
 where t.tgrelid='public.profiles'::regclass and t.tgname='profiles_assign_luminovia_user_id'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.assign_luminovia_user_id()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='f5667a1509fc93cb3312dd2190741e11aabe2ca59a135b3fc5c31dd48c7a0cf9'
 and pg_get_triggerdef(t.oid)=$stock$CREATE TRIGGER profiles_assign_luminovia_user_id BEFORE INSERT OR UPDATE OF luminovia_user_id ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.assign_luminovia_user_id()$stock$)
 then '{login}' else '' end)::regrole;"#
    )?;
    for (name, digest) in [
        (
            "initialize_delivery_preferences",
            "6cdc8c9d8740bd526025b169af3f82ba011fc59fafbea6e8566a3778ecd469cf",
        ),
        (
            "initialize_notification_preferences",
            "9c4a7cc105fca3e5caaffe4910e301a667658632aef3eaeab0770735081aae4f",
        ),
    ] {
        let probe = "luminovia_profile_transition_check";
        let legacy = "luminovia_profile_transition_legacy";
        let prior = format!(
            r#"(session_user='{login}'::name and current_user=session_user and pg_trigger_depth()=0
 and current_setting('transaction_isolation')='serializable'
 and current_setting('luminovia.identity_op',true) in ('creation','invitation','academy')
 and new.id::text=current_setting('luminovia.identity_user',true)
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex')='{statement}') is not true"#
        );
        let guard = prior.replace(
            &format!("='{statement}'"),
            &format!(" in ('{statement}','{typed}')"),
        );
        writeln!(
            out,
            r#"create trigger {legacy} after insert on public.profiles for each row
 when ({prior}) execute function private.{name}();
create trigger {probe} after insert on public.profiles for each row
 when ({guard}) execute function private.{name}();
select (case when exists(select from pg_trigger t join pg_trigger probe on probe.tgrelid=t.tgrelid
 and probe.tgname in ('{probe}','{legacy}') where t.tgrelid='public.profiles'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{name}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$stock$CREATE TRIGGER {name} AFTER INSERT ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.{name}()$stock$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER '||probe.tgname||' ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {probe} on public.profiles;
drop trigger {legacy} on public.profiles;
create or replace trigger {name} after insert on public.profiles for each row
 when ({guard}) execute function private.{name}();"#
        )?;
    }
    Ok(())
}
#[test]
fn explicit_profile_installation_pins_both_worker_builds() {
    let mut plan = Vec::new();
    install(&mut plan, "test_identity").unwrap();
    let plan = String::from_utf8(plan).unwrap();
    let [legacy, typed] = signatures();
    assert_ne!(legacy, typed);
    assert_eq!(
        plan.matches(&format!("in ('{legacy}','{typed}')")).count(),
        5
    );
    let mut check = Vec::new();
    require_installed(&mut check, "test_identity").unwrap();
    let check = String::from_utf8(check).unwrap();
    assert!(check.contains(&typed) && check.contains(&legacy));
    assert!(!check.contains("grant "));
}
