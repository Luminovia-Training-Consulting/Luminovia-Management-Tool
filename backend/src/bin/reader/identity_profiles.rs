//! Optional profile creation for a reserved, newly created provider identity.
//! GoTrue still provisions synchronously. Never disable its signup hook or
//! the public ID immutability check for an update.
use sha2::{Digest, Sha256};
use std::io::{self, Write};

use sea_query::PostgresQueryBuilder;

#[path = "identity_profiles/installed.rs"]
mod installed;
#[path = "identity_profiles/target.rs"]
mod target;
#[path = "identity_profiles/targets.rs"]
mod targets;
#[path = "identity_profiles/triggers.rs"]
mod triggers;

// Digest of the immediately preceding identity worker's INITIALIZE statement.
// Keep rollout compatibility without retaining a second executable writer.
const PRIOR_INITIALIZE: &str = "83291995c8d68db514c173231802d632f78c8718bf15034b0ec8344c3a4a15b3";
fn signatures() -> [String; 2] {
    let current =
        luminovia_backend::invoice_repository::identity_worker::identity_profile_signature();
    [
        PRIOR_INITIALIZE.to_owned(),
        luminovia_backend::hex::encode_lower(&Sha256::digest(current.as_bytes())),
    ]
}

/// A managed refresh cannot authorize a new statement digest or reinstate
/// revoked profile writes. Check the prior grant and both guarded triggers.
pub(super) fn require_installed(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [statement, typed] = signatures();
    let check = installed::statement(login, [&statement, &typed]).to_string(PostgresQueryBuilder);
    writeln!(out, "{check};")
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [statement, typed] = signatures();
    let target = target::statement([&statement, &typed]).to_string(PostgresQueryBuilder);
    writeln!(out, "create or replace view private.identity_initial_target with (security_barrier=true) as {target};
 revoke all on private.identity_initial_target from public,anon,authenticated,service_role;")?;
    for (name, query, permissions) in targets::statements() {
        let query = query.to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"create or replace view private.identity_initial_{name} with (security_barrier=true) as
 {query} with local check option;
 revoke all on private.identity_initial_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.identity_initial_{name} to "{login}";"#
        )?;
    }
    // An explicit reference leaves the INSERT generator idle. The original
    // BEFORE trigger remains responsible for enforcing immutable IDs.
    let stock = triggers::stock(login);
    writeln!(out, "{stock};")?;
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
        let transition = triggers::transition(login, name, digest, probe, legacy);
        writeln!(
            out,
            r#"create trigger {legacy} after insert on public.profiles for each row
 when ({prior}) execute function private.{name}();
create trigger {probe} after insert on public.profiles for each row
 when ({guard}) execute function private.{name}();
{transition};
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
    assert!(plan.contains(&format!("IN ('{legacy}', '{typed}')")));
    assert_eq!(
        plan.matches(&format!("in ('{legacy}','{typed}')")).count(),
        4
    );
    let mut check = Vec::new();
    require_installed(&mut check, "test_identity").unwrap();
    let check = String::from_utf8(check).unwrap();
    assert!(check.contains(&typed) && check.contains(&legacy));
    assert!(!check.contains("grant "));
}

#[test]
fn profile_refresh_keeps_column_privileges_and_fail_closed_trigger_checks() {
    let mut buffer = Vec::new();
    require_installed(&mut buffer, "identity_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert_eq!(sql.matches("pg_catalog.has_column_privilege(").count(), 5);
    assert_eq!(sql.matches("pg_catalog.pg_get_viewdef(").count(), 2);
    assert_eq!(sql.matches("pg_catalog.pg_get_triggerdef(").count(), 2);
    assert!(sql.contains("ELSE 0"));
    assert!(sql.contains(r#""t"."tgenabled" = 'O'"#));
    let stock = triggers::stock("identity_fixture");
    assert!(stock.contains("BEFORE INSERT OR UPDATE OF luminovia_user_id"));
    assert!(stock.contains("ELSE ''"));
    assert!(stock.contains("regrole"));
}
