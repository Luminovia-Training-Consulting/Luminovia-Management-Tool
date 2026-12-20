//! Only message-derived tasks require these joins. No message bodies,
//! conversation lists or peer identities are granted to the service.
use super::Projection;
use crate::reader_scope::Source;

#[path = "chat/academy.rs"]
mod academy;
#[path = "chat/contacts.rs"]
mod contacts;
#[path = "chat/history.rs"]
mod history;
#[path = "chat/rooms.rs"]
mod rooms;
#[path = "chat/search.rs"]
mod search;

room_registry!(PROJECTIONS, {
    "reader_chat_runs" => academy::reader_chat_runs,
    "reader_chat_teachers" => academy::reader_chat_teachers,
    "reader_chat_peers" => academy::reader_chat_peers,
    "reader_chat_history" => history::reader_chat_history,
    "reader_chat_contacts" => contacts::reader_chat_contacts,
    "reader_task_rooms" => rooms::reader_task_rooms,
});

// Secrets are available only on a separate read-only connection. No login
// serving an authenticated transaction is granted access to this view.
pub(super) fn keys(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    let (guard, projection) = key_queries(login);
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 {guard};
 drop view if exists private.chat_backend_keys;
 create view private.chat_backend_keys with (security_barrier=true) as
 {projection};
 revoke all on private.chat_backend_keys from public,anon,authenticated,service_role;
 grant usage on schema private to "{login}";
 grant select on private.chat_backend_keys to "{login}";
 -- PostgreSQL checks function execution against the invoker of the view.
 -- Keep vault schema usage and all direct secret reads unavailable.
 grant execute on function vault._crypto_aead_det_decrypt(bytea,bytea,bigint,bytea,bytea) to "{login}";
 commit;"#
    )
}

fn key_queries(login: &str) -> (String, String) {
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
        extension::postgres::PgBinOper,
    };

    let membership = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(
            Expr::col(("r", "oid")).is_in([Expr::col(("m", "member")), Expr::col(("m", "roleid"))]),
        )
        .take();
    let elevated = Expr::col(("r", "rolsuper"))
        .or(Expr::col(("r", "rolcreatedb")))
        .or(Expr::col(("r", "rolcreaterole")))
        .or(Expr::col(("r", "rolreplication")))
        .or(Expr::col(("r", "rolbypassrls")))
        .or(Expr::col(("r", "rolinherit")));
    let vault_access = Expr::from(
        Func::cust("pg_catalog.has_table_privilege")
            .arg(Expr::col(("r", "oid")))
            .arg("vault.decrypted_secrets")
            .arg("SELECT"),
    );
    let safe = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col(("r", "rolname")).eq(login))
            .and_where(Expr::col(("r", "rolcanlogin")))
            .and_where(elevated.not())
            .and_where(Expr::exists(membership).not())
            .and_where(vault_access.not())
            .and_where(
                Expr::from(
                    Func::cust("pg_catalog.has_schema_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg("vault")
                        .arg("USAGE"),
                )
                .not(),
            )
            .take(),
    );
    let role: Expr = Expr::case(safe, login.to_owned()).finally("").into();
    let guard = Query::select()
        .expr(role.cast_as("regrole"))
        .to_string(PostgresQueryBuilder);

    let secret = |key| {
        Expr::col(("v", "decrypted_secret"))
            .cast_as("jsonb")
            .binary(PgBinOper::CastJsonField, key)
    };
    let projection = Query::select()
        .columns([("k", "version"), ("k", "active")])
        .expr_as(secret("encryption_key"), "encryption")
        .expr_as(secret("authentication_key"), "authentication")
        .expr_as(secret("request_hmac_key"), "retry")
        .from_as(("private", "chat_encryption_keys"), "k")
        .join_as(
            JoinType::InnerJoin,
            ("vault", "decrypted_secrets"),
            "v",
            Expr::col(("v", "id")).equals(("k", "secret_id")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::custom_keyword("SESSION_USER").eq(login))
        .to_string(PostgresQueryBuilder);
    (guard, projection)
}
pub(super) const SEARCH: &[Projection] =
    &[built_view!("chat_search_rows", search::chat_search_rows())];

#[test]
fn reviewer_room_queries_use_local_reader_views_and_keep_physical_tables() {
    use sea_query::PostgresQueryBuilder;

    let local = room_views(Source::Local);
    let private = room_views(Source::Private);
    for ((name, local), (private_name, private)) in local.zip(private) {
        assert_eq!(name, private_name);
        let local = local.to_string(PostgresQueryBuilder);
        let private = private.to_string(PostgresQueryBuilder);
        assert!(!local.contains(r#""private"."reader_"#), "{name}: {local}");
        if name == "reader_task_rooms" {
            assert!(local.contains(r#""reader_identity""#));
            assert!(private.contains(r#""private"."reader_identity""#));
            assert!(local.contains(r#""public"."chat_rooms""#));
        }
        if name == "reader_chat_history" {
            assert_eq!(local, private);
        }
    }
}

#[test]
fn chat_key_view_grants_only_its_required_vault_function() {
    let mut out = Vec::new();
    keys(&mut out, "isolated_chat").unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(sql.contains("has_schema_privilege"));
    assert!(sql.contains(r#"grant execute on function vault._crypto_aead_det_decrypt(bytea,bytea,bigint,bytea,bytea) to "isolated_chat";"#));
    assert!(!sql.contains("grant usage on schema vault"));
    assert!(!sql.contains("grant select on vault."));
}
