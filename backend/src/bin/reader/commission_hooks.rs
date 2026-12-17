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
use luminovia_backend::invoice_repository::{activity_fingerprint, commission_quote_signatures};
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
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")))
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
