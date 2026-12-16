//! Only validated changes made through the locked commission_job path.
//! Other billing tables, defaults, emergency days and copies retain the guards.
use std::io::{self, Write};
// SHA-256 of the previous writer commands, retained only for rolling upgrades.
const PRIOR_INSERT: &str = "49a87de5b3d48beb6d4e31f4f82335dc5c54a7003af63e892825ecf176ea288d";
const PRIOR_UPDATE: &str = "15cd3febbfb46abef3847d8c7178e95de8c521ae829cecf706e06160882acba8";
pub(super) fn cleared_rate() -> String {
    let [insert, update] = luminovia_backend::invoice_repository::commission_quote_signatures();
    let allowed = crate::participant_hooks::rolling_fingerprint(
        &[insert, update],
        &[PRIOR_INSERT, PRIOR_UPDATE],
    );
    format!(
        r#"current_setting('request.path',true) in ('/rpc/set_job_commission','/rpc/set_job_commission_daily','/rpc/set_job_commission_fixed_total')
 and current_setting('luminovia.offer_split',true)='rust-v1'
 and new.job_id::text=current_setting('luminovia.commission_job',true)
 and new.organisation_id::text=current_setting('luminovia.commission_org',true)
 and new.pricing_mode='role_split'
 and {allowed}"#
    )
}
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let handled = cleared_rate();
    for &(name, event, func, digest) in HOOKS {
        let table = TABLE;
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let call = format!("EXECUTE FUNCTION private.{func}()");
        let seal = format!(
            "'Luminovia Rust {name} {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{func}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0
 and {handled}) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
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
    assert!(
        gate.contains(&crate::participant_hooks::rolling_fingerprint(
            &current,
            &[PRIOR_INSERT, PRIOR_UPDATE]
        ))
    );
    for scope in [
        "luminovia.commission_job",
        "luminovia.commission_org",
        "luminovia.offer_split",
    ] {
        assert!(gate.contains(scope));
    }
}
