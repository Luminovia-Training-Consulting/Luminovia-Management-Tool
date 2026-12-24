//! Installation only. No runtime execution.
use super::super::scheduler;
use super::LOGIN;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use std::io::{self, Write};
pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    let preflight = super::super::scheduler::local_install(LOGIN);
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(scheduler::current_installation(
            "luminovia.push_installation",
        ))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let configuration = Query::select()
        .columns(["singleton", "public_key", "enabled"])
        .from(("private", "push_configuration"))
        .and_where(Expr::col("singleton"))
        .and_where(scheduler::login(LOGIN))
        .and_where(Expr::from(Func::cust("pg_catalog.inet_server_addr")).is_null())
        .and_where(Expr::exists(internal))
        .to_string(PostgresQueryBuilder);
    let devices = Query::select()
        .columns(["id", "active", "updated_at", "consent_generation"])
        .from(("private", "push_subscriptions"))
        .and_where(Expr::exists(
            Query::select()
                .expr(1)
                .from(("portal_push", "configuration"))
                .take(),
        ))
        .to_string(PostgresQueryBuilder);
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';
{preflight};
create schema portal_push;
revoke all on schema portal_push from public,anon,authenticated,service_role;
grant usage on schema portal_push to {LOGIN};
create view portal_push.configuration with(security_barrier=true) as
 {configuration}
 with local check option;
create view portal_push.devices with(security_barrier=true) as
 {devices}
 with local check option;
revoke all on portal_push.configuration,portal_push.devices from public,anon,authenticated,service_role;
grant select,update(public_key,enabled) on portal_push.configuration to {LOGIN};
grant select(id,active,consent_generation),update(active,updated_at,consent_generation) on portal_push.devices to {LOGIN};
commit;"#
    )
}
