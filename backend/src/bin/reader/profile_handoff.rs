//! Offline, explicit handoff for a closed internal installation. Never called
//! by the updater. The connection must be the operator, never an API role.
use super::{identity_profiles, identity_worker};
use luminovia_backend::identifiers::UserId;
use std::io::{self, Write};

const SIGNUP: &str = "37318b2bab678a5941302b4e7103fba939ff2b64b304f3bc6f23a2e9fddb6759";
#[path = "../storage/auth_fences.rs"]
mod auth_fences;
use auth_fences::PASSWORD;

use sea_query::{BinOper, Expr, ExprTrait, Func, PostgresQueryBuilder, Query};

pub(super) fn required(condition: Expr) -> Expr {
    let denominator: Expr = Expr::case(condition, 1).finally(0).into();
    Expr::val(1).binary(BinOper::Div, denominator)
}

pub(super) fn view_definition(view: &str) -> Expr {
    Func::cust("pg_catalog.pg_get_viewdef")
        .arg(Expr::val(view).cast_as("regclass"))
        .arg(false)
        .into()
}

pub(super) fn readable(login: &str, view: &str) -> Expr {
    Func::cust("pg_catalog.has_table_privilege")
        .arg(login)
        .arg(view)
        .arg("SELECT")
        .into()
}

fn auth_hook(name: &str, event: &str, function: &str, digest: &str) -> Expr {
    let body = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let definition = format!(
        "CREATE TRIGGER {name} {event} ON auth.users FOR EACH ROW EXECUTE FUNCTION private.{function}()"
    );
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val("auth.users").cast_as("regclass")))
            .and_where(Expr::col(("t", "tgname")).eq(name))
            .and_where(Expr::col(("t", "tgisinternal")).not())
            .and_where(Expr::col(("t", "tgenabled")).eq("O"))
            .and_where(
                Expr::col(("t", "tgfoid"))
                    .eq(Expr::val(format!("private.{function}()")).cast_as("regprocedure")),
            )
            .and_where(crate::trigger_catalogue::signature_hash(body.into()).eq(digest))
            .and_where(crate::trigger_verification::trigger_definition().eq(definition))
            .take(),
    )
}

fn check(condition: Expr) -> String {
    Query::select()
        .expr(required(condition))
        .to_string(PostgresQueryBuilder)
}

fn operator(login: &str, key: &str) -> String {
    let superuser = Query::select()
        .expr(1)
        .from(("pg_catalog", "pg_roles"))
        .and_where(Expr::col("rolname").eq(Expr::custom_keyword("CURRENT_USER")))
        .and_where(Expr::col("rolsuper"))
        .take();
    // psql quotes this operator-provided confirmation as a string literal.
    check(
        Expr::custom_keyword(":'approved_profile_handoff'")
            .eq(format!("closed-internal:{key}:{login}"))
            .and(Expr::custom_keyword("SESSION_USER").eq(Expr::custom_keyword("CURRENT_USER")))
            .and(
                Func::cust("pg_catalog.current_setting")
                    .arg("session_replication_role")
                    .eq("origin"),
            )
            .and(Expr::exists(superuser))
            .and(Expr::exists(crate::worker_login::standalone(login))),
    )
}

fn ready(login: &str, key: &str) -> String {
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("installation_id").eq(Expr::val(key).cast_as("uuid")))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let mut gate = Expr::exists(internal)
        .and(
            view_definition("private.identity_scope")
                .eq(view_definition("pg_temp.lv_required_scope")),
        )
        .and(readable(login, "private.identity_scope"))
        .and(readable(login, "private.identity_password_facts"))
        .and(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(login)
                .arg("private.identity_password_gate")
                .arg("user_id")
                .arg("INSERT"),
        );
    for (schema, table) in [
        ("private", "account_creation_requests"),
        ("public", "invitation_requests"),
        ("private", "academy_account_requests"),
    ] {
        let status = Expr::col("status");
        let pending = if table == "academy_account_requests" {
            status.is_in(["reserved", "cleanup"])
        } else {
            status.eq("reserved")
        };
        gate = gate.and(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from((schema, table))
                    .and_where(pending)
                    .take(),
            )
            .not(),
        );
    }
    let profile = Query::select()
        .expr(1)
        .from(("public", "profiles"))
        .and_where(Expr::col("id").equals(("u", "id")))
        .take();
    let incompatible = Query::select()
        .expr(1)
        .from_as(("auth", "users"), "u")
        .and_where(Expr::col(("u", "deleted_at")).is_null())
        .and_where(
            Expr::col(("u", "is_sso_user"))
                .or(Expr::col(("u", "is_anonymous")))
                .or(Expr::exists(profile).not()),
        )
        .take();
    check(
        gate.and(Expr::exists(incompatible).not())
            .and(password_hook()),
    )
}

pub(super) fn password_hook() -> Expr {
    auth_hook(
        "portal_z_password_setup_after_auth_change",
        "AFTER INSERT OR UPDATE",
        "track_auth_account_password_setup",
        PASSWORD,
    )
}

/// Disabling profile provisioning on a site that has handed off signup would
/// strand fresh Auth accounts. This gate also covers an older controller
/// attempting to bootstrap with a missing identity scope.
pub(super) fn require_signup(out: &mut impl Write) -> io::Result<()> {
    let signup = auth_hook(
        "portal_profile_after_signup",
        "AFTER INSERT",
        "on_auth_user_created",
        SIGNUP,
    );
    writeln!(out, "{};", check(signup))
}

pub(super) fn emit(out: &mut impl Write, login: &str, installation: &str) -> io::Result<()> {
    let key = installation
        .parse::<UserId>()
        .map_err(|_| io::Error::other("invalid installation UUID"))?;
    if key.to_string() != installation || key.as_bytes() == &[0; 16] {
        return Err(io::Error::other("canonical installation UUID required"));
    }
    let operator = operator(login, installation);
    let ready = ready(login, installation);
    let scope = identity_worker::scope(login, true);
    writeln!(
        out,
        r#"\set ON_ERROR_STOP on
begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';
set local statement_timeout='60s';
{operator};
lock table auth.users in access exclusive mode;
lock table private.installation_identity,public.profiles,public.invitation_requests,
 private.account_creation_requests,private.academy_account_requests in share mode;
create temporary view lv_required_scope as {scope};
{ready};
drop view pg_temp.lv_required_scope;"#
    )?;
    identity_profiles::require_installed(out, login)?;
    require_signup(out)?;
    writeln!(
        out,
        "drop trigger portal_profile_after_signup on auth.users restrict;
drop function private.on_auth_user_created() restrict;
commit;"
    )
}
