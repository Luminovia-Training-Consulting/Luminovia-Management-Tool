//! Offline operator commands. No worker has role administration, DDL, or a
//! grant to delete from a physical table.
use crate::commands::{path, setting, uid};
use luminovia_backend::invoice_repository::removal::fence;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use sqlx::{Connection, postgres::PgConnectOptions};
use std::io::{self, Write};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn namespaces<const N: usize>(schemas: [&str; N]) -> Expr {
    c("c", "relnamespace").is_in(schemas.map(|s| Expr::val(s).cast_as("regnamespace")))
}

fn preflight(worker: &str) -> String {
    let schemas = ["private", "auth", "storage", "public"];
    let creates = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_namespace"), "n")
        .and_where(c("n", "nspname").is_in(schemas))
        .and_where(
            Func::cust("pg_catalog.has_schema_privilege")
                .arg(c("r", "oid"))
                .arg(c("n", "oid"))
                .arg("CREATE")
                .into(),
        )
        .take();
    let writable = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(namespaces(schemas))
        .and_where(
            c("c", "relowner").equals(("r", "oid")).or(c("c", "relkind")
                .is_in(["r", "p", "f"])
                .and(
                    Func::cust("pg_catalog.has_table_privilege")
                        .arg(c("r", "oid"))
                        .arg(c("c", "oid"))
                        .arg("DELETE,TRUNCATE"),
                )),
        )
        .take();
    let mut role = crate::worker_login::removal(worker);
    role.and_where(
        Expr::from(
            Func::cust("pg_catalog.has_database_privilege")
                .arg(c("r", "oid"))
                .arg(Func::cust("pg_catalog.current_database"))
                .arg("CREATE"),
        )
        .not(),
    )
    .and_where(Expr::exists(creates).not())
    .and_where(Expr::exists(writable).not())
    .and_where(
        Expr::from(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(c("r", "oid"))
                .arg("private.deletion_operations")
                .arg("scope")
                .arg("INSERT,UPDATE"),
        )
        .not(),
    );
    crate::trigger_verification::role_check(worker, Expr::exists(role))
}

fn grants(reviewer: &str, worker: &str) -> [String; 3] {
    let inherits = |acl| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_function(Func::cust("pg_catalog.aclexplode").arg(acl), "g")
                .and_where(c("g", "grantee").eq(Expr::val(reviewer).cast_as("regrole")))
                .and_where(c("g", "privilege_type").eq("SELECT"))
                .take(),
        )
    };
    let relation = || c("c", "oid").cast_as("regclass");
    let base = || {
        Query::select()
            .from_as(("pg_catalog", "pg_class"), "c")
            .and_where(namespaces(["private", "public"]))
            .and_where(c("c", "relkind").is_in(["r", "p"]))
            .take()
    };
    let tables = base()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant select on %s to %I")
                .arg(relation())
                .arg(worker),
        )
        .and_where(inherits(c("c", "relacl")))
        .to_string(PostgresQueryBuilder);
    let columns = base()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant select(%I) on %s to %I")
                .arg(c("a", "attname"))
                .arg(relation())
                .arg(worker),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_attribute"),
            "a",
            c("a", "attrelid").equals(("c", "oid")),
        )
        .and_where(c("a", "attnum").gt(0))
        .and_where(c("a", "attisdropped").not())
        .and_where(inherits(c("a", "attacl")))
        .to_string(PostgresQueryBuilder);
    let locks = Query::select()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant update on %s to %I")
                .arg(relation())
                .arg(worker),
        )
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(namespaces(["private"]))
        .and_where(c("c", "relkind").eq("v"))
        .and_where(c("c", "relname").binary(PgBinOper::Regex, "^deletion_lock_[0-9]+$"))
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(reviewer)
                .arg(c("c", "oid"))
                .arg("UPDATE")
                .into(),
        )
        .and_where(
            Func::cust("pg_catalog.pg_relation_is_updatable")
                .arg(c("c", "oid"))
                .arg(false)
                .eq(0),
        )
        .to_string(PostgresQueryBuilder);
    [tables, columns, locks]
}

fn account() -> Expr {
    let role = c("u", "role");
    let rank = c("o", "target_rank");
    let permitted = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .and_where(c("u", "user_id").eq(uid()))
        .and_where(
            role.clone()
                .eq("admin")
                .or(role.clone().eq("management").and(rank.clone().lt(2)))
                .or(role
                    .is_in(["lecturer", "senior_lecturer", "client"])
                    .and(rank.clone().eq(0))),
        )
        .take();
    c("o", "kind")
        .eq("account")
        .and(c("o", "authority").eq("admin"))
        .and(c("o", "target_id").ne(uid()))
        .and(rank.between(0, 3))
        .and(c("o", "organisation_id").is_null())
        .and(crate::removal_auth::active_manager(uid()))
        .and(Expr::exists(permitted))
}

fn operations(worker: &str, accounts: bool) -> SelectStatement {
    let mut kinds = c("o", "kind").is_not_in(["payment", "account"]);
    if accounts {
        kinds = kinds.or(account());
    }
    Query::select()
        .column(sea_query::Asterisk)
        .from_as(("private", "deletion_operations"), "o")
        .and_where(crate::participant_hooks::worker_session(worker, false))
        .and_where(path().eq("/rpc/deletion_execution"))
        .and_where(
            c("o", "id")
                .cast_as("text")
                .eq(setting("luminovia.removal_operation")),
        )
        .and_where(c("o", "actor_id").eq(uid()))
        .and_where(kinds)
        .take()
}

fn permits() -> SelectStatement {
    let operation = Query::select()
        .expr(1)
        .from_as(("private", "removal_operations"), "o")
        .and_where(c("o", "id").equals(("p", "operation_id")))
        .take();
    Query::select()
        .columns(["id", "operation_id", "actor_id"])
        .from_as(("private", "deletion_permits"), "p")
        .and_where(c("p", "actor_id").eq(uid()))
        .and_where(Expr::exists(operation))
        .take()
}

fn invalid() -> io::Error {
    io::Error::other("expected distinct dedicated review and execution logins")
}

pub(super) fn pin(login: &str, socket: &str, database: &str) -> io::Result<()> {
    if !fence::valid(login) || !std::path::Path::new(socket).is_absolute() || database.is_empty() {
        return Err(invalid());
    }
    let opt = PgConnectOptions::new_without_pgpass()
        .username(login)
        .socket(socket)
        .database(database);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let error = |_| io::Error::other("removal policy inspection failed");
            let mut db = sqlx::PgConnection::connect_with(&opt)
                .await
                .map_err(error)?;
            let hash = fence::inspect(&mut db, login)
                .await
                .map_err(|_| io::Error::other("unrecognized removal policy"))?;
            writeln!(io::stdout().lock(), "{hash}")
        })
}

// Only the pinned definition or an exact reinstallation of the same
// execution login can be accepted by the offline schema owner.
fn patch_fence(condition: &str) -> String {
    use crate::statement_digest::signature_hash;
    let definition = Query::select()
        .expr_as(
            Func::cust("pg_catalog.pg_get_functiondef")
                .arg(Expr::val("private.deletion_row_fenced(text,jsonb)").cast_as("regprocedure")),
            "def",
        )
        .take();
    let source = || c("src", "def");
    let replace = |old: &str, new: &str| {
        Expr::from(
            Func::cust("pg_catalog.replace")
                .arg(source())
                .arg(old.to_owned())
                .arg(new.to_owned()),
        )
    };
    let installed = Func::cust("pg_catalog.strpos")
        .arg(source())
        .arg(condition.to_owned())
        .gt(0)
        .and(signature_hash(replace(condition, fence::ORIGINAL)).eq(fence::BASE));
    let patch = Expr::case(
        signature_hash(source()).eq(fence::BASE),
        replace(fence::ORIGINAL, condition),
    )
    .case(
        installed,
        Query::select().expr(1).to_string(PostgresQueryBuilder),
    )
    .finally(
        Query::select()
            .expr(Expr::val(1).div(0))
            .to_string(PostgresQueryBuilder),
    );
    Query::select()
        .expr(patch)
        .from_subquery(definition, "src")
        .to_string(PostgresQueryBuilder)
}

pub(super) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    if reviewer == worker || !fence::valid(reviewer) {
        return Err(invalid());
    }
    let condition = fence::condition(worker).ok_or_else(invalid)?;
    let patch = patch_fence(&condition);
    let role = preflight(worker);
    let [tables, columns, locks] = grants(reviewer, worker);
    let operations = operations(worker, accounts).to_string(PostgresQueryBuilder);
    let permits = permits().to_string(PostgresQueryBuilder);
    let mode = Query::select()
        .expr_as(accounts, "enabled")
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::custom_keyword("SESSION_USER").is_in([worker, reviewer]))
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"\set ON_ERROR_STOP 1
begin;
set local search_path='';
set local lock_timeout='3s';
{role};
-- Preserve the existing checks for other roles, unrelated operations and completed identities.
{patch}
\gexec
-- Reassert the actor lookup after upgrades that reset auth schema grants.
grant usage on schema auth to "{reviewer}";
grant execute on function auth.uid() to "{reviewer}";
grant usage on schema public,auth,private,storage to "{worker}";
grant execute on function auth.uid() to "{worker}";
grant select(user_id) on private.account_password_setup to "{worker}";
grant select(bucket_id,name) on storage.objects to "{worker}";
grant select(id,actor_id,operation_id,expires_at),update(id) on private.deletion_permits to "{worker}";
grant insert(actor_id,action,resource_id,details) on public.audit_events to "{worker}";
-- Review data only. Do not copy insert, delete, plan administration or handover.
{tables}
\gexec
{columns}
\gexec
{locks}
\gexec
grant update(id) on public.profiles,public.organisations to "{worker}";
grant update(user_id) on public.user_roles,public.client_organisation_memberships to "{worker}";
create or replace view private.removal_operations with(security_barrier=true) as
 {operations} with local check option;
create or replace view private.removal_account_mode with(security_barrier=true) as
 {mode};
revoke all on private.removal_account_mode from public,anon,authenticated,service_role;
grant select on private.removal_account_mode to "{worker}","{reviewer}";
create or replace view private.removal_permits with(security_barrier=true) as
 {permits} with local check option;
revoke all on private.removal_operations,private.removal_permits from public,anon,authenticated,service_role;
grant select,update(applied) on private.removal_operations to "{worker}";
grant select,insert(actor_id,operation_id),delete on private.removal_permits to "{worker}";
"#
    )?;
    super::deletion_review::execution::install(out, reviewer, worker, accounts)?;
    if accounts {
        super::removal_account::install(out, reviewer, worker)?;
        super::removal_dependents::install(out, worker)?;
        super::removal_auth::install(out, reviewer, worker)?;
    }
    super::removal_assignment::install(out, worker)?;
    super::audit_producers::REMOVAL.target(out, worker)?;
    super::audit_producers::install(out, worker)?;
    super::removal_cleanup::install(out, worker)?;
    writeln!(out, "{}\n\\gexec", targets::statement(reviewer, worker))?;
    writeln!(out, "commit;")
}
pub(super) mod targets {
    //! Only catalogue identifiers and fixed DDL slots are substituted by PostgreSQL
    //! format(). No request data is part of the installer template.
    use super::{
        Expr, ExprTrait, Func, JoinType, PgBinOper, PostgresQueryBuilder, Query, SelectStatement,
        c, setting,
    };
    use sea_query::{Order, QueryBuilder, extension::postgres::PgExpr};

    /// The caller joins pg_constraint as k. A missing primary key yields NULL.
    /// Use the x qualifier for lateral references to avoid an outer column match.
    pub(crate) fn primary_key(qualified: bool) -> Expr {
        // Preserve constraint order even when physical column order differs.
        let position = || {
            Expr::from(
                Func::cust("pg_catalog.array_position")
                    .arg(c("k", "conkey"))
                    .arg(c("a", "attnum")),
            )
        };
        let key = Expr::from(Func::cust("pg_catalog.quote_ident").arg(c("a", "attname")));
        let key = if qualified {
            Expr::val("x.").concatenate(key)
        } else {
            key
        };
        let ordered = Query::select()
            .expr_as(key, "key")
            .from_as(("pg_catalog", "pg_attribute"), "a")
            .and_where(c("a", "attrelid").equals(("k", "conrelid")))
            .and_where(position().is_not_null())
            .order_by_expr(position(), Order::Asc)
            .take();
        let keys = Query::select()
            .expr(
                Func::cust("pg_catalog.string_agg")
                    .arg(c("parts", "key"))
                    .arg(","),
            )
            .from_subquery(ordered, "parts")
            .take();
        Expr::SubQuery(None, Box::new(keys.into()))
    }

    fn catalogue(reviewer: &str) -> SelectStatement {
        let trigger = Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_trigger"), "g")
            .and_where(c("g", "tgrelid").equals(("c", "oid")))
            .and_where(c("g", "tgisinternal").not())
            .and_where(c("g", "tgenabled").is_in(["O", "A"]))
            .and_where(
                c("g", "tgfoid")
                    .eq(Expr::val("private.guard_permanent_deletion()").cast_as("regprocedure")),
            )
            .take();
        let lock = Func::cust("pg_catalog.to_regclass")
            .arg(Expr::val("private.deletion_lock_").concatenate(c("c", "oid").cast_as("text")));
        Query::select()
            .column(("c", "oid"))
            .expr_as(c("c", "oid").cast_as("regclass"), "rel")
            .expr_as(
                c("n", "nspname")
                    .concatenate(".")
                    .concatenate(c("c", "relname")),
                "label",
            )
            .expr_as(
                c("c", "oid").eq(Expr::val("public.documents").cast_as("regclass")),
                "documents",
            )
            .expr_as(primary_key(false), "keys")
            .from_as(("pg_catalog", "pg_class"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "n",
                c("n", "oid").equals(("c", "relnamespace")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_constraint"),
                "k",
                c("k", "conrelid")
                    .equals(("c", "oid"))
                    .and(c("k", "contype").eq("p")),
            )
            .and_where(c("n", "nspname").is_in(["private", "public"]))
            .and_where(c("c", "relkind").is_in(["r", "p"]))
            .and_where(c("c", "relname").binary(PgBinOper::Regex, "^[a-z][a-z0-9_]*$"))
            .and_where(
                c("c", "relname")
                    .binary(PgBinOper::Regex, "^(deletion_|removal_)")
                    .not(),
            )
            .and_where(c("c", "relname").is_not_in([
                "payment_records",
                "profiles",
                "user_roles",
                "audit_events",
                "installation_identity",
            ]))
            .and_where(Expr::exists(trigger))
            .and_where(
                Func::cust("pg_catalog.has_any_column_privilege")
                    .arg(reviewer)
                    .arg(c("c", "oid"))
                    .arg("SELECT")
                    .into(),
            )
            .and_where(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(reviewer)
                    .arg(lock)
                    .arg("UPDATE")
                    .into(),
            )
            .take()
    }

    pub(crate) fn predicate(account: bool) -> String {
        let keys = Query::select()
            .expr(
                Func::cust("pg_catalog.jsonb_array_elements_text").arg(
                    Expr::from(
                        Func::cust("NULLIF")
                            .arg(setting("private.removal_keys"))
                            .arg(""),
                    )
                    .cast_as("jsonb"),
                ),
            )
            .take();
        let scope = Query::select()
            .expr(1)
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements").arg(c("o", "scope")),
                "e",
            )
            .and_where(
                Expr::col("e")
                    .cast_json_field("table")
                    .eq(Expr::custom_keyword("%5$L")),
            )
            .take();
        let mut op = Query::select();
        op.expr(1)
            .from_as(("private", "removal_operations"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_permits"),
                "p",
                c("p", "operation_id")
                    .equals(("o", "id"))
                    .and(c("p", "actor_id").equals(("o", "actor_id"))),
            )
            .and_where(c("o", "status").is_in(["pending", "failed"]))
            .and_where(c("o", "applied").not())
            .and_where(c("p", "expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
            .and_where(
                c("o", "id")
                    .cast_as("text")
                    .eq(setting("private.deletion_operation")),
            )
            .and_where(
                c("p", "id")
                    .cast_as("text")
                    .eq(setting("private.deletion_permit")),
            )
            .and_where(Expr::exists(scope));
        if account {
            let snapshot = |key| c("plan", "snapshot").get_json_field(key);
            op.join_as(
                JoinType::InnerJoin,
                ("private", "deletion_plans"),
                "plan",
                c("plan", "id")
                    .equals(("o", "plan_id"))
                    .and(c("plan", "actor_id").equals(("o", "actor_id")))
                    .and(c("plan", "target_id").equals(("o", "target_id")))
                    .and(c("plan", "kind").equals(("o", "kind"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_account_target"),
                "a",
                c("a", "id").equals(("o", "target_id")),
            )
            .and_where(c("o", "kind").eq("account"))
            .and_where(c("o", "target_id").eq(Expr::custom_keyword("%4$s")))
            .and_where(
                c("o", "target_id")
                    .cast_as("text")
                    .eq(setting("luminovia.removal_account")),
            )
            .and_where(snapshot("scope").equals(("o", "scope")))
            .and_where(snapshot("blockers").eq(Expr::val("[]").cast_as("jsonb")))
            .and_where(
                snapshot("hashes")
                    .cast_json_field("auth.users")
                    .binary(PgBinOper::Regex, "^[0-9a-f]{64}$"),
            );
        }
        let row = Expr::from(Func::cust("ROW").arg(Expr::custom_keyword("%2$s"))).cast_as("text");
        let mut out = String::new();
        PostgresQueryBuilder.prepare_expr(&row.in_subquery(keys).and(Expr::exists(op)), &mut out);
        out
    }

    pub(super) fn statement(reviewer: &str, worker: &str) -> String {
        let template = format!(
            "create or replace view private.removal_%1$s with(security_barrier=true) as select %2$s%3$s from %4$s x where {} %6$s",
            predicate(false)
        );
        let field = |key| c("targets", key);
        let doc = |value: &str| -> Expr {
            Expr::case(field("documents"), value.to_owned())
                .finally("")
                .into()
        };
        let format = |pattern: &str| {
            Func::cust("pg_catalog.format")
                .arg(pattern.to_owned())
                .arg(field("oid"))
        };
        Query::select()
            .expr(
                format(&template)
                    .arg(field("keys"))
                    .arg(doc(",current_version_id"))
                    .arg(field("rel"))
                    .arg(field("label"))
                    .arg(doc("with local check option")),
            )
            .expr(format(
                "revoke all on private.removal_%s from public,anon,authenticated,service_role",
            ))
            .expr(format("grant select,delete on private.removal_%s to %I").arg(worker))
            .expr(Expr::case(
                field("documents"),
                format("grant update(current_version_id) on private.removal_%s to %I").arg(worker),
            ))
            .from_subquery(catalogue(reviewer), "targets")
            .order_by(("targets", "oid"), Order::Asc)
            .to_string(PostgresQueryBuilder)
    }

    #[cfg(test)]
    mod tests {
        use super::{PostgresQueryBuilder, catalogue, predicate};
        #[test]
        fn only_guarded_keyed_relations_with_lock_access_are_exposed() {
            let sql = catalogue("review_login").to_string(PostgresQueryBuilder);
            for term in [
                "pg_catalog.array_position",
                "pg_catalog.quote_ident",
                "ORDER BY",
                "private.guard_permanent_deletion()",
                "private.deletion_lock_",
                "pg_catalog.has_any_column_privilege",
                "pg_catalog.has_table_privilege",
                "payment_records",
                "installation_identity",
            ] {
                assert!(sql.contains(term), "{term} missing from {sql}");
            }
        }

        #[test]
        fn account_targets_also_require_plan_digest_and_pinned_target() {
            for account in [false, true] {
                let sql = predicate(account);
                for term in [
                    "private.removal_keys",
                    "private.deletion_operation",
                    "private.deletion_permit",
                    "pg_catalog.clock_timestamp()",
                    "%5$L",
                ] {
                    assert!(sql.contains(term), "{term} missing from {sql}");
                }
                for term in [
                    "%4$s",
                    "luminovia.removal_account",
                    "deletion_account_target",
                    "auth.users",
                    "blockers",
                    "^[0-9a-f]{64}$",
                ] {
                    assert_eq!(sql.contains(term), account, "{term} in {sql}");
                }
            }
        }
    }
}
#[test]
fn template_removal_checks_actor_and_password_setup() {
    let mut output = Vec::new();
    install(
        &mut output,
        "luminovia_deletion",
        "luminovia_removal",
        false,
    )
    .unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains(r#"grant usage on schema auth to "luminovia_deletion";"#));
    assert!(sql.contains(r#"grant execute on function auth.uid() to "luminovia_deletion";"#));
    assert!(sql.contains(
        r#"grant select(user_id) on private.account_password_setup to "luminovia_removal";"#
    ));
}
