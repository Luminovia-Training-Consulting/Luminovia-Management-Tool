//! The offline installer never executes its output. Provisioning leaves
//! GoTrue untouched. A separate opt-in handoff seeds receipts and disables
//! exactly the attested application trigger in a single transaction.
use super::{EVENTS, LOGIN, dao};
// Exact SHA-256 pins from 453991a. Each applies only to its own projection.
const PRIOR_READ: &str = "d8165490ab04bfdb2afc2bf36a2a4c886e5d9c1093684c419a7dd0bcb4955f67";
const PRIOR_ACK: &str = "c05447729b94d235cbbb6c827c0cab80f16d569311838a859eaa60886402b623";
const PRIOR_WRITE: &str = "090d114883bc6dd1fbaf8f5cccd8582ab153bac16d5350388d803bcd00fd13d7";
const PRIOR_CONSUME: &str = "a3df58f60fc67b0877353c7fc6db4023b37378058abfcf0f0bc38c20443da92d";

mod clear_views {
    use super::event_views::{source_entry, source_has_receipt};
    use sea_query::{
        BinOper, Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    use crate::maintenance::scheduler::setting;
    pub(super) fn clear_gate(clear: Expr) -> SelectStatement {
        let source = Func::cust("pg_catalog.to_regclass").arg("private.journal_event");
        let comment = Expr::from(
            Func::cust("pg_catalog.obj_description")
                .arg(source)
                .arg("pg_class"),
        )
        .binary(BinOper::Custom("COLLATE"), Expr::col("C"));
        let expected = Expr::val("Luminovia Rust audit producer v1 ").binary(
            PgBinOper::Concatenate,
            Expr::custom_keyword("SESSION_USER").cast_as("text"),
        );
        let oversight = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "oversight_actor"))
                .and_where(Expr::col("can_clear"))
                .take(),
        );
        Query::select()
            .column(("s", "enabled"))
            .from_as(("portal_auth_events", "schedule"), "s")
            .join_as(
                InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::col(("i", "installation_id"))
                    .equals(("s", "installation_id"))
                    .and(Expr::col(("i", "singleton"))),
            )
            .and_where(Expr::col(("s", "singleton")))
            .and_where(clear)
            .and_where(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")),
            )
            .and_where(setting("request.method").eq("POST"))
            .and_where(setting("request.path").eq("/rpc/clear_administration_activity"))
            .and_where(comment.eq(expected))
            .and_where(oversight)
            .take()
    }

    fn enabled() -> Expr {
        Expr::from(
            Query::select()
                .column("enabled")
                .from(("private", "auth_clear_gate"))
                .take(),
        )
    }

    pub(super) fn clear_pending() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .from_as(("auth", "audit_log_entries"), "a")
            .and_where(enabled())
            .and_where(source_has_receipt().not())
            .take()
    }

    pub(super) fn clear_receipts() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .from_as(("portal_auth_events", "receipts"), "s")
            .and_where(enabled())
            .and_where(source_entry())
            .take()
    }

    #[test]
    fn clear_requires_producer_seal_and_current_oversight_permission() {
        let sql = clear_gate(Expr::val(true)).to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#"COLLATE "C""#));
        assert!(sql.contains(" || CAST(SESSION_USER AS text)"));
        assert!(sql.contains("can_clear"));
        assert!(sql.contains("/rpc/clear_administration_activity"));
    }
}
mod event_views {
    use super::EVENTS;
    use sea_query::{
        BinOper, Expr, ExprTrait, Func, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    use crate::maintenance::scheduler;
    pub(super) fn source_entry() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("auth", "audit_log_entries"), "a")
                .and_where(Expr::col(("a", "id")).equals(("s", "id")))
                .take(),
        )
    }

    pub(super) fn source_has_receipt() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("portal_auth_events", "receipts"), "s")
                .and_where(Expr::col(("s", "id")).equals(("a", "id")))
                .take(),
        )
    }

    pub(super) fn source_lock() -> SelectStatement {
        Query::select()
            .distinct()
            .expr_as(Expr::val(true), "lock_only")
            .from(("auth", "audit_log_entries"))
            .and_where(Expr::val(false))
            .take()
    }

    pub(super) fn pending(gate: Expr) -> SelectStatement {
        let payload = |field| Expr::col(("a", "payload")).binary(PgBinOper::CastJsonField, field);
        let canonical = |expr: Expr| expr.binary(BinOper::Custom("COLLATE"), Expr::col("C"));
        let action = payload("action");
        let actor = payload("actor_id");
        let action_valid = canonical(action.clone()).is_in(EVENTS.iter().map(|(tag, _, _)| *tag));
        let actor_valid = canonical(action.clone())
            .is_in(
                EVENTS
                    .iter()
                    .filter(|(_, _, actor)| *actor)
                    .map(|(tag, _, _)| *tag),
            )
            .and(canonical(actor.clone()).binary(
                PgBinOper::Regex,
                r"^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$",
            ));
        Query::select()
            .column(("a", "id"))
            .expr_as(Expr::case(action_valid, action), "tag")
            .expr_as(Expr::case(actor_valid, actor), "actor")
            .expr_as(Expr::col(("a", "created_at")), "occurred")
            .from_as(("auth", "audit_log_entries"), "a")
            .and_where(gate)
            .and_where(scheduler::ready("portal_auth_events"))
            .and_where(source_has_receipt().not())
            .take()
    }

    pub(super) fn acknowledge(gate: Expr) -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .from_as(("portal_auth_events", "receipts"), "s")
            .and_where(gate)
            .and_where(scheduler::ready("portal_auth_events"))
            .and_where(source_entry())
            .take()
    }

    pub(super) fn orphans() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .from_as(("portal_auth_events", "receipts"), "s")
            .and_where(scheduler::ready("portal_auth_events"))
            .and_where(source_entry().not())
            .take()
    }

    pub(super) fn journal(gate: Expr) -> SelectStatement {
        let labels = EVENTS.iter().map(|(_, label, _)| *label);
        let anonymous = EVENTS
            .iter()
            .filter(|(_, _, actor)| !*actor)
            .map(|(_, label, _)| *label);
        Query::select()
            .columns(["actor_id", "action", "created_at"])
            .from(("private", "administration_activity"))
            .and_where(gate)
            .and_where(scheduler::ready("portal_auth_events"))
            .and_where(Expr::col("action").is_in(labels))
            .and_where(
                Expr::col("actor_id")
                    .is_null()
                    .or(Expr::col("action").is_not_in(anonymous)),
            )
            .and_where(Expr::col("created_at").lte(Func::cust("pg_catalog.clock_timestamp")))
            .take()
    }
}
mod identity_view {
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

    const LEGACY_FUNCTION_SHA256: &str =
        "8c14cfd6e2a15a2e8f4ca0f5e4c3bf696284b53c990f30b3e9b483297cbea541";

    use crate::maintenance::scheduler;

    /// A helper login is admitted only if it cannot inherit privileges, create
    /// objects, or mutate the auth and private relation families directly.
    pub(super) fn restricted_role() -> Expr {
        let schema_creation = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_namespace"), "n")
                .and_where(Expr::col(("n", "nspname")).is_in([
                    "private",
                    "auth",
                    "public",
                    "portal_auth_events",
                ]))
                .and_where(
                    Func::cust("pg_catalog.has_schema_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg(Expr::col(("n", "oid")))
                        .arg("CREATE")
                        .into(),
                )
                .take(),
        );
        let table_mutation = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_class"), "c")
                .join_as(
                    InnerJoin,
                    ("pg_catalog", "pg_namespace"),
                    "n",
                    Expr::col(("n", "oid")).eq(Expr::col(("c", "relnamespace"))),
                )
                .and_where(Expr::col(("n", "nspname")).is_in([
                    "auth",
                    "private",
                    "portal_auth_events",
                ]))
                .and_where(Expr::col(("c", "relkind")).is_in(["r", "p"]))
                .and_where(
                    Expr::col(("r", "oid"))
                        .eq(Expr::col(("c", "relowner")))
                        .or(Func::cust("pg_catalog.has_any_column_privilege")
                            .arg(Expr::col(("r", "oid")))
                            .arg(Expr::col(("c", "oid")))
                            .arg("SELECT,INSERT,UPDATE,REFERENCES"))
                        .or(Func::cust("pg_catalog.has_table_privilege")
                            .arg(Expr::col(("r", "oid")))
                            .arg(Expr::col(("c", "oid")))
                            .arg("DELETE,TRUNCATE,TRIGGER")),
                )
                .take(),
        );
        scheduler::restricted_role()
            .and(Expr::not(schema_creation))
            .and(Expr::not(table_mutation))
    }

    pub(super) fn trigger_match() -> Expr {
        let function_oid =
            Expr::val("private.capture_auth_account_activity()").cast_as("regprocedure");
        let function_def =
            Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        let fingerprint = Func::cust("pg_catalog.encode")
            .arg(
                Func::cust("pg_catalog.sha256").arg(
                    Func::cust("pg_catalog.convert_to")
                        .arg(function_def)
                        .arg("UTF8"),
                ),
            )
            .arg("hex");
        (Expr::col(("t", "tgrelid")).eq(Expr::val("auth.audit_log_entries").cast_as("regclass")))
        .and(Expr::col(("t", "tgname")).eq("capture_auth_account_activity"))
        .and(Expr::col(("t", "tgisinternal")).eq(false))
        .and(Expr::col(("t", "tgfoid")).eq(function_oid))
        .and(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))).eq(
            "CREATE TRIGGER capture_auth_account_activity AFTER INSERT ON auth.audit_log_entries FOR EACH ROW EXECUTE FUNCTION private.capture_auth_account_activity()"))
        .and(fingerprint.eq(LEGACY_FUNCTION_SHA256))
    }

    fn trigger_attestation() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_trigger"), "t")
                .and_where(trigger_match())
                .and_where(Expr::col(("t", "tgenabled")).eq("D"))
                .take(),
        )
    }

    pub(super) fn no_legacy_clear() -> Expr {
        let clear_exec = |grantee: &'static str| {
            Func::cust("pg_catalog.has_function_privilege")
                .arg(grantee)
                .arg(Expr::col(("p", "oid")))
                .arg("EXECUTE")
        };
        Expr::not(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_proc"), "p")
                .join_as(
                    InnerJoin,
                    ("pg_catalog", "pg_namespace"),
                    "n",
                    Expr::col(("n", "oid")).eq(Expr::col(("p", "pronamespace"))),
                )
                .and_where(Expr::col(("n", "nspname")).is_in(["public", "private"]))
                .and_where(Expr::col(("p", "proname")).eq("clear_administration_activity"))
                .and_where(
                    clear_exec("anon")
                        .or(clear_exec("authenticated"))
                        .or(clear_exec("service_role")),
                )
                .take(),
        ))
    }

    pub(super) fn identity() -> SelectStatement {
        let role = scheduler::login(super::LOGIN)
            .and(scheduler::setting("role").eq("none"))
            .and(scheduler::setting("session_replication_role").eq("origin"));
        let role_ok = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_roles"), "r")
                .and_where(Expr::col(("r", "rolname")).eq(Expr::custom_keyword("SESSION_USER")))
                .and_where(restricted_role())
                .take(),
        );
        let installation = scheduler::parameter("luminovia.auth_event_installation", "uuid");
        Query::select()
            .expr_as(
                role.and(role_ok)
                    .and(trigger_attestation())
                    .and(no_legacy_clear())
                    .and(Expr::col(("s", "enabled"))),
                "ready",
            )
            .from_as(("portal_auth_events", "schedule"), "s")
            .join_as(
                InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::col(("i", "installation_id")).eq(Expr::col(("s", "installation_id"))),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("s", "singleton")))
            .and_where(Expr::col(("i", "installation_id")).eq(installation))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn identity_keeps_catalogue_trigger_and_clear_fences() {
            let sql = identity().to_string(PostgresQueryBuilder);
            assert!(sql.contains("pg_trigger"));
            assert!(sql.contains("pg_get_triggerdef"));
            assert!(sql.contains("capture_auth_account_activity"));
            assert!(sql.contains("clear_administration_activity"));
            assert!(sql.contains("pg_auth_members"));
            assert!(sql.contains("auth_event_installation"));
        }
    }
}
#[path = "provision_dao.rs"]
mod provision_dao;

use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
include!("policy.rs");

fn predicate(expr: Expr) -> String {
    use sea_query::QueryBuilder;
    let mut sql = String::new();
    PostgresQueryBuilder.prepare_expr(&expr, &mut sql);
    sql
}
fn begin(w: &mut impl Write, refresh: bool) -> io::Result<()> {
    let legacy = predicate(identity_view::trigger_match());
    let restricted = predicate(identity_view::restricted_role());
    luminovia_backend::transaction_dao::ScriptProfile::Provision.begin(w)?;
    provision_dao::write_begin_guard(w, LOGIN, &restricted, &legacy, refresh)?;
    verify_activity(w, LOGIN)
}
fn rolling_gate(previous: &'static str, current: &str) -> Expr {
    let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(current.as_bytes()));
    let source = Func::cust("pg_catalog.convert_to")
        .arg(Func::cust("pg_catalog.current_query"))
        .arg("UTF8");
    let hash = Func::cust("pg_catalog.encode")
        .arg(Func::cust("pg_catalog.sha256").arg(source))
        .arg("hex");
    Expr::from(hash).is_in([Expr::val(previous), Expr::val(digest)])
}

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    begin(w, false)?;
    provision_dao::write_emit_schema(w, LOGIN)?;
    projections(w)
}
/// Update existing gates without reseeding receipts or switching trigger ownership.
pub(crate) fn refresh(w: &mut impl Write) -> io::Result<()> {
    begin(w, true)?;
    let legacy = predicate(identity_view::trigger_match());
    provision_dao::write_refresh_guard(w, LOGIN, &legacy)?;
    projections(w)
}

fn projections(w: &mut impl Write) -> io::Result<()> {
    let [typed_read, typed_ack, typed_write] = dao::signatures();
    let read = rolling_gate(PRIOR_READ, &typed_read);
    let ack = rolling_gate(PRIOR_ACK, &typed_ack);
    let write = rolling_gate(PRIOR_WRITE, &typed_write);
    let clear = rolling_gate(
        PRIOR_CONSUME,
        &luminovia_backend::invoice_repository::auth_clear_signature(),
    );
    for (name, query, check) in [
        ("source_lock", event_views::source_lock(), false),
        ("identity", identity_view::identity(), false),
        ("pending", event_views::pending(read), false),
        ("acknowledge", event_views::acknowledge(ack), true),
        ("orphans", event_views::orphans(), false),
        ("journal", event_views::journal(write), true),
    ] {
        provision_dao::write_view(w, "portal_auth_events", name, query, check)?;
    }
    provision_dao::write_portal_auth_events_grants(w, LOGIN)?;
    for (name, query, check) in [
        ("auth_clear_gate", clear_views::clear_gate(clear), false),
        ("auth_clear_pending", clear_views::clear_pending(), false),
        ("auth_clear_receipts", clear_views::clear_receipts(), true),
    ] {
        provision_dao::write_view(w, "private", name, query, check)?;
    }
    provision_dao::write_private_auth_clear_grants(w, LOGIN)
}

pub(crate) fn handoff(w: &mut impl Write) -> io::Result<()> {
    let legacy = predicate(identity_view::trigger_match());
    let no_clear = predicate(identity_view::no_legacy_clear());
    begin(w, false)?;
    provision_dao::write_handoff(w, LOGIN, &legacy, &no_clear)
}

#[test]
fn refresh_keeps_each_pair_of_grants_and_all_receipts() {
    let mut bytes = Vec::new();
    refresh(&mut bytes).unwrap();
    let script = String::from_utf8(bytes).unwrap();
    let previous = [PRIOR_READ, PRIOR_ACK, PRIOR_WRITE, PRIOR_CONSUME];
    assert_eq!(
        luminovia_backend::hex::encode_lower(&Sha256::digest(previous.concat())),
        "7acfd1ccdc52462e21224ced279575f26b5b43caded58e17aba35fc77b133b0f"
    );
    let current = dao::signatures()
        .into_iter()
        .chain([luminovia_backend::invoice_repository::auth_clear_signature()]);
    for ((name, prior), current) in ["pending", "acknowledge", "journal", "auth_clear_gate"]
        .into_iter()
        .zip(previous)
        .zip(current)
    {
        let marker = format!(".{name} with(security_barrier=true)");
        let body = script
            .split_once(&marker)
            .unwrap()
            .1
            .split(';')
            .next()
            .unwrap();
        assert!(body.contains(&format!("'{prior}'")));
        assert!(body.contains(&format!(
            "'{}'",
            luminovia_backend::hex::encode_lower(&Sha256::digest(current.as_bytes()))
        )));
        assert_eq!(body.matches("pg_catalog.current_query()").count(), 1);
    }
    for forbidden in [
        "disable trigger",
        "create table",
        "insert into portal_auth_events.receipts",
        "update portal_auth_events.schedule",
        "delete from",
    ] {
        assert!(!script.contains(forbidden));
    }
}
