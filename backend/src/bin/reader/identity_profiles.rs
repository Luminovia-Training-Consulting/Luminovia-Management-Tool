//! Optional profile creation for a reserved, newly created provider identity.
//! GoTrue still provisions synchronously. Never disable its signup hook or
//! the public ID immutability check for an update.
use sha2::{Digest, Sha256};
use std::io::{self, Write};

use sea_query::PostgresQueryBuilder;

mod installed {
    //! Typed verification that profile provisioning is still installed safely.
    use sea_query::BinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn trigger_signature(signature: &str) -> Expr {
        Func::cust("pg_catalog.strpos")
            .arg(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))))
            .arg(signature)
            .gt(0)
    }

    fn view_signature(signature: &str) -> Expr {
        Func::cust("pg_catalog.strpos")
            .arg(
                Func::cust("pg_catalog.pg_get_viewdef")
                    .arg(Expr::val("private.identity_initial_target").cast_as("regclass"))
                    .arg(false),
            )
            .arg(signature)
            .gt(0)
    }

    fn privilege(login: &str, relation: &'static str, column: &'static str) -> Expr {
        Func::cust("pg_catalog.has_column_privilege")
            .arg(login)
            .arg(relation)
            .arg(column)
            .arg("INSERT")
            .into()
    }

    pub(super) fn statement(login: &str, signatures: [&str; 2]) -> SelectStatement {
        let enabled_triggers = Query::select()
            .expr(Func::cust("count").arg(Expr::col(("t", "oid"))))
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(
                Expr::col(("t", "tgrelid")).eq(Expr::val("public.profiles").cast_as("regclass")),
            )
            .and_where(Expr::col(("t", "tgname")).is_in([
                "initialize_delivery_preferences",
                "initialize_notification_preferences",
            ]))
            .and_where(Expr::col(("t", "tgisinternal")).eq(false))
            .and_where(Expr::col(("t", "tgenabled")).eq("O"))
            .and_where(trigger_signature(signatures[0]))
            .and_where(trigger_signature(signatures[1]))
            .take();
        let installed = view_signature(signatures[0])
            .and(view_signature(signatures[1]))
            .and(privilege(login, "private.identity_initial_profile", "id"))
            .and(privilege(
                login,
                "private.identity_initial_profile",
                "luminovia_user_id",
            ))
            .and(privilege(
                login,
                "private.identity_initial_delivery",
                "user_id",
            ))
            .and(privilege(
                login,
                "private.identity_initial_delivery",
                "time_zone",
            ))
            .and(privilege(
                login,
                "private.identity_initial_inbox",
                "user_id",
            ))
            .and(Expr::SubQuery(None, Box::new(enabled_triggers.into())).eq(2));
        let failed: Expr = Expr::case(installed, 1).finally(0).into();
        Query::select()
            .expr(Expr::val(1).binary(BinOper::Div, failed))
            .take()
    }
}
mod target {
    use sea_query::JoinType::InnerJoin;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn request(schema: &'static str, table: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as((schema, table), "r")
            .and_where(c("r", "id").equals(("s", "request_id")))
            .and_where(c("r", "status").eq("reserved"))
            .and_where(c("r", "actor_id").equals(("s", "actor")))
            .and_where(c("r", "email").eq(Func::lower(c("u", "email"))))
            .and_where(c("u", "created_at").gte(c("r", "created_at")))
            .take()
    }
    pub(super) fn statement(signatures: [&str; 2]) -> SelectStatement {
        let creation = request("private", "account_creation_requests")
            .and_where(c("r", "auth_user_id").is_null())
            .take();
        let invitation = request("public", "invitation_requests")
            .and_where(c("r", "id").equals(("s", "invitation")))
            .and_where(c("r", "auth_user_id").is_null())
            .take();
        let academy = request("private", "academy_account_requests")
            .and_where(c("r", "installation_id").equals(("s", "installation_id")))
            .and_where(c("r", "user_id").is_null())
            .take();
        let absent = |table, field| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", table), "p")
                    .and_where(c("p", field).equals(("u", "id")))
                    .take(),
            )
            .not()
        };
        let json: Expr = Func::cust("to_jsonb").arg(Expr::col("u")).into();
        let banned = json
            .clone()
            .binary(PgBinOper::CastJsonField, "banned_until")
            .cast_as("timestamptz")
            .lte(Func::cust("now"));
        let digest =
            crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into());
        let operation = c("s", "op");
        Query::select()
            .column(("u", "id"))
            .from_as(("private", "identity_scope"), "s")
            .join_as(
                InnerJoin,
                ("auth", "users"),
                "u",
                c("u", "id").equals(("s", "target")),
            )
            .and_where(c("s", "provision_profiles"))
            .and_where(c("s", "actor").ne(c("s", "target")))
            .and_where(
                json.binary(PgBinOper::CastJsonField, "deleted_at")
                    .is_null(),
            )
            .and_where(Expr::from(Func::coalesce([banned, Expr::val(true)])))
            .and_where(digest.is_in(signatures))
            .and_where(absent("profiles", "id"))
            .and_where(absent("user_roles", "user_id"))
            .and_where(
                operation
                    .clone()
                    .eq("creation")
                    .and(Expr::exists(creation))
                    .or(operation
                        .clone()
                        .eq("invitation")
                        .and(Expr::exists(invitation)))
                    .or(operation.eq("academy").and(Expr::exists(academy))),
            )
            .take()
    }
}
mod targets {
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    fn target() -> Expr {
        Expr::col("id").in_subquery(
            Query::select()
                .column("id")
                .from(("private", "identity_initial_target"))
                .take(),
        )
    }

    pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let profile = Query::select()
            .columns(["id", "luminovia_user_id", "time_zone", "active"])
            .from(("public", "profiles"))
            .and_where(target())
            .take();
        let delivery = Query::select()
            .columns(["user_id", "time_zone"])
            .from(("private", "delivery_preferences"))
            .and_where(
                Expr::col("user_id").in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "identity_initial_target"))
                        .take(),
                ),
            )
            .take();
        let inbox = Query::select()
            .column("user_id")
            .from(("private", "notification_preferences"))
            .and_where(
                Expr::col("user_id").in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "identity_initial_target"))
                        .take(),
                ),
            )
            .take();
        vec![
            ("profile", profile, "select,insert(id,luminovia_user_id)"),
            (
                "delivery",
                delivery,
                "select(user_id),insert(user_id,time_zone)",
            ),
            ("inbox", inbox, "select(user_id),insert(user_id)"),
        ]
    }
}
mod triggers {
    use crate::trigger_verification::{role_check, verified_probe};
    use sea_query::{Expr, ExprTrait, Func, Query};

    pub(super) fn stock(login: &str) -> String {
        let function = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        let exact = "CREATE TRIGGER profiles_assign_luminovia_user_id BEFORE INSERT OR UPDATE OF luminovia_user_id ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.assign_luminovia_user_id()";
        let installed = Query::select()
            .expr(Expr::val(1))
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(
                Expr::col(("t", "tgrelid")).eq(Expr::val("public.profiles").cast_as("regclass")),
            )
            .and_where(Expr::col(("t", "tgname")).eq("profiles_assign_luminovia_user_id"))
            .and_where(Expr::col(("t", "tgisinternal")).not())
            .and_where(Expr::col(("t", "tgenabled")).eq("O"))
            .and_where(
                Expr::col(("t", "tgfoid"))
                    .eq(Expr::val("private.assign_luminovia_user_id()").cast_as("regprocedure")),
            )
            .and_where(
                crate::trigger_catalogue::signature_hash(function.into())
                    .eq("f5667a1509fc93cb3312dd2190741e11aabe2ca59a135b3fc5c31dd48c7a0cf9"),
            )
            .and_where(crate::trigger_verification::trigger_definition().eq(exact))
            .take();
        role_check(login, Expr::exists(installed))
    }

    pub(super) fn transition(
        login: &str,
        name: &str,
        digest: &str,
        probe: &'static str,
        legacy: &'static str,
    ) -> String {
        let original = format!(
            "CREATE TRIGGER {name} AFTER INSERT ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.{name}()"
        );
        let mut probes = verified_probe("public.profiles", name, name, &original, [probe, legacy]);
        let body = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        probes.and_where(crate::trigger_catalogue::signature_hash(body.into()).eq(digest));
        role_check(login, Expr::exists(probes))
    }
}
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
