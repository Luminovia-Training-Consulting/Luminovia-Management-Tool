//! Optional object permissions for the restricted native removal executor.
//! Existing Storage policies and callers continue to use their assigned roles.
use std::io::{self, Write};

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, QueryBuilder};

mod access {
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{
        BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
        WithClause,
    };

    fn current_setting(name: &'static str) -> Expr {
        Func::cust("pg_catalog.current_setting")
            .arg(name)
            .arg(true)
            .into()
    }

    fn json_header(field: &'static str) -> Expr {
        Expr::col(("headers", "body")).binary(BinOper::Custom("->>"), field)
    }

    fn parse_uuid(field: &'static str) -> Expr {
        let value = json_header(field);
        Expr::case(
            value.clone().binary(
                PgBinOper::Regex,
                "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
            ),
            value.cast_as("uuid"),
        )
        .finally(Expr::val(None::<String>).cast_as("uuid"))
        .into()
    }

    fn cte(
        name: &'static str,
        query: SelectStatement,
        materialized: bool,
    ) -> CommonTableExpression {
        let mut cte = CommonTableExpression::new();
        cte.table_name(name).query(query);
        if materialized {
            cte.materialized(true);
        }
        cte
    }

    pub(super) fn statement(accounts: bool) -> SelectStatement {
        let headers = Query::select()
            .expr_as(
                Expr::from(
                    Func::cust("NULLIF")
                        .arg(current_setting("request.headers"))
                        .arg(""),
                )
                .cast_as("jsonb"),
                "body",
            )
            .take();
        let ids = Query::select()
            .expr_as(parse_uuid("x-luminovia-removal-permit"), "permit_id")
            .expr_as(parse_uuid("x-luminovia-removal-operation"), "operation_id")
            .from("headers")
            .take();

        let expected_object = Func::cust("pg_catalog.jsonb_build_array").arg(
            Func::cust("pg_catalog.jsonb_build_object")
                .arg("bucket")
                .arg(Expr::col(("m", "bucket")))
                .arg("path")
                .arg(Expr::col(("m", "path"))),
        );
        Query::select()
            .columns([("m", "bucket"), ("m", "path")])
            .expr_as(Expr::col(("o", "applied")).not(), "removable")
            .from("ids")
            .join_as(
                JoinType::InnerJoin,
                ("private", "native_removal_storage_permits"),
                "m",
                Expr::col(("m", "permit_id")).equals(("ids", "permit_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_permits"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "permit_id"))
                    .and(Expr::col(("p", "operation_id")).equals(("ids", "operation_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_operations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("p", "operation_id"))
                    .and(Expr::col(("o", "actor_id")).equals(("p", "actor_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_storage_fences"),
                "f",
                Expr::tuple([Expr::col(("f", "bucket")), Expr::col(("f", "path"))]).eq(
                    Expr::tuple([Expr::col(("m", "bucket")), Expr::col(("m", "path"))]),
                ),
            )
            .join_as(
                JoinType::InnerJoin,
                ("storage", "buckets"),
                "b",
                Expr::col(("b", "id"))
                    .equals(("m", "bucket"))
                    .and(super::preflight::nonpublic()),
            )
            .and_where(
                Expr::custom_keyword("SESSION_USER")
                    .eq(Expr::val("supabase_storage_admin").cast_as("name")),
            )
            .and_where(
                Expr::custom_keyword("CURRENT_USER")
                    .eq(Expr::val("luminovia_removal_storage").cast_as("name")),
            )
            .and_where(current_setting("role").eq("luminovia_removal_storage"))
            .and_where(current_setting("request.method").is_in(["GET", "DELETE"]))
            .and_where(
                Expr::col(("p", "expires_at")).gt(Func::cust("pg_catalog.statement_timestamp")),
            )
            .and_where(Expr::col(("o", "status")).is_in(["pending", "failed"]))
            .and_where(if accounts {
                Expr::col(("o", "kind")).ne("payment")
            } else {
                Expr::col(("o", "kind")).is_not_in(["account", "payment"])
            })
            .and_where(super::preflight::unversioned())
            .and_where(Expr::col(("o", "objects")).binary(PgBinOper::Contains, expected_object))
            .with_cte(
                WithClause::new()
                    .cte(
                        CommonTableExpression::new()
                            .table_name("headers")
                            .materialized(true)
                            .query(headers)
                            .to_owned(),
                    )
                    .cte(cte("ids", ids, false))
                    .to_owned(),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn access_is_bound_to_permit_operation_and_unapplied_object() {
            let sql = statement(false)
                .to_string(PostgresQueryBuilder)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            for expected in [
                r#""headers" AS MATERIALIZED"#,
                r#""ids" AS"#,
                "x-luminovia-removal-permit",
                "x-luminovia-removal-operation",
                r#""p"."operation_id" = "ids"."operation_id""#,
                r#""o"."actor_id" = "p"."actor_id""#,
                "supabase_storage_admin",
                "luminovia_removal_storage",
                "versioning_status",
                r#""o"."kind" NOT IN ('account', 'payment')"#,
                r#"NOT "o"."applied" AS "removable""#,
            ] {
                assert!(sql.contains(expected), "{expected} missing from {sql}");
            }
        }

        #[test]
        fn account_mode_excludes_only_payment_operations() {
            let sql = statement(true).to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#""o"."kind" <> 'payment'"#));
            assert!(!sql.contains("'account'"));
        }
    }
}
mod preflight {
    use crate::{trigger_verification::role_check, worker_login};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

    pub(super) const ROLE: &str = "luminovia_removal_storage";
    const STORAGE_ADMIN: &str = "supabase_storage_admin";
    pub(super) const BUCKETS: [&str; 2] = ["portal-clean", "portal-quarantine"];

    pub(super) fn executor(login: &str) -> String {
        let mut role = worker_login::removal(login);
        role.and_where(Expr::col(("r", "rolname")).is_not_in([
            STORAGE_ADMIN,
            "service_role",
            "authenticated",
            "authenticator",
            "anon",
        ]));
        role_check(login, Expr::exists(role))
    }

    fn versioning() -> Expr {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col("b")))
            .binary(PgBinOper::CastJsonField, "versioning_status")
    }

    pub(super) fn unversioned() -> Expr {
        Func::coalesce([versioning(), Expr::val("DISABLED")]).eq("DISABLED")
    }

    pub(super) fn nonpublic() -> Expr {
        Expr::from(Func::coalesce([
            Expr::col(("b", "public")),
            Expr::val(false),
        ]))
        .not()
    }

    pub(super) fn buckets() -> SelectStatement {
        Query::select()
            .columns([("b", "id"), ("b", "public")])
            .expr_as(versioning(), "versioning_status")
            .from_as(("storage", "buckets"), "b")
            .and_where(Expr::col(("b", "id")).is_in(BUCKETS))
            .take()
    }

    pub(super) fn environment() -> String {
        let internal = Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let rls = Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_class"))
            .and_where(Expr::col("oid").eq(Expr::val("storage.objects").cast_as("regclass")))
            .and_where(Expr::col("relrowsecurity"))
            .take();
        let mut check = Expr::exists(internal).and(Expr::exists(rls));
        for bucket in BUCKETS {
            check = check.and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("storage", "buckets"), "b")
                    .and_where(Expr::col(("b", "id")).eq(bucket))
                    .and_where(nonpublic())
                    .and_where(unversioned())
                    .take(),
            ));
        }
        role_check(STORAGE_ADMIN, check)
    }

    fn storage_role() -> SelectStatement {
        Query::select()
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col(("r", "rolname")).eq(ROLE))
            .take()
    }

    pub(super) fn create_role() -> String {
        let ddl = "create role luminovia_removal_storage nologin noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls";
        Query::select()
            .expr(ddl)
            .and_where(Expr::exists(storage_role().expr(1).take()).not())
            .to_string(PostgresQueryBuilder)
    }

    pub(super) fn role_privileges() -> String {
        let oid = ("r", "oid");
        let membership = Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_auth_members"), "m")
            .and_where(
                Expr::col(("m", "member"))
                    .equals(oid)
                    .or(Expr::col(("m", "roleid")).equals(oid).and(
                        Expr::col(("m", "member"))
                            .ne(Expr::val(STORAGE_ADMIN).cast_as("regrole"))
                            .or(Expr::col(("m", "inherit_option")))
                            .or(Expr::col(("m", "admin_option")))
                            .or(Expr::col(("m", "set_option")).not()),
                    )),
            )
            .take();
        let owns = Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_class"), "c")
            .and_where(Expr::col(("c", "relowner")).equals(oid))
            .take();
        let mut role = storage_role();
        role.expr(1);
        for flag in [
            "rolcanlogin",
            "rolinherit",
            "rolsuper",
            "rolcreaterole",
            "rolcreatedb",
            "rolreplication",
            "rolbypassrls",
        ] {
            role.and_where(Expr::col(("r", flag)).not());
        }
        role.and_where(Expr::exists(membership).not())
            .and_where(Expr::exists(owns).not());
        for schema in ["storage", "private"] {
            role.and_where(
                Expr::from(
                    Func::cust("pg_catalog.has_schema_privilege")
                        .arg(Expr::col(oid))
                        .arg(schema)
                        .arg("CREATE"),
                )
                .not(),
            );
        }
        role.and_where(
            Expr::from(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(Expr::col(oid))
                    .arg("storage.objects")
                    .arg("TRUNCATE,TRIGGER"),
            )
            .not(),
        );
        role_check(ROLE, Expr::exists(role))
    }
}
fn predicate(removable: bool) -> Expr {
    let mut access = Query::select();
    access
        .expr(1)
        .from_as(("private", "removal_storage_access"), "a")
        .and_where(Expr::col(("a", "bucket")).equals(("objects", "bucket_id")))
        .and_where(Expr::col(("a", "path")).equals(("objects", "name")));
    if removable {
        access.and_where(Expr::col(("a", "removable")));
    }
    Expr::exists(access)
}

pub(super) fn install(out: &mut impl Write, login: &str, accounts: bool) -> io::Result<()> {
    let executor = preflight::executor(login);
    let environment = preflight::environment();
    let create_role = preflight::create_role();
    let role_privileges = preflight::role_privileges();
    let mode = Query::select()
        .expr_as(Expr::val(accounts).cast_as("boolean"), "enabled")
        .to_string(PostgresQueryBuilder);
    let access = access::statement(accounts).to_string(PostgresQueryBuilder);
    let buckets = preflight::buckets().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';

-- The role is assigned by the Storage service only. PostgREST and GoTrue
-- must never be able to assume it on behalf of a client.
{executor};
{environment};
{create_role} \gexec
{role_privileges};

grant luminovia_removal_storage to supabase_storage_admin with inherit false, set true;
grant usage on schema storage,private to luminovia_removal_storage;

create table if not exists private.native_removal_storage_permits (
  permit_id uuid primary key references private.deletion_permits(id) on delete cascade,
  bucket text not null check (bucket in ('portal-clean','portal-quarantine')),
  path text not null,
  foreign key (bucket,path) references private.deletion_storage_fences(bucket,path)
);
revoke all on private.native_removal_storage_permits from public,anon,authenticated,service_role,luminovia_removal_storage;
grant insert(permit_id,bucket,path) on private.native_removal_storage_permits to "{login}";

create or replace view private.removal_storage_mode with(security_barrier=true) as {mode};
revoke all on private.removal_storage_mode from public,anon,authenticated,service_role;
grant select on private.removal_storage_mode to "{login}";
create or replace view private.removal_storage_access with(security_barrier=true) as {access};
revoke all on private.removal_storage_access from public,anon,authenticated,service_role;
grant select on private.removal_storage_access to luminovia_removal_storage;
revoke all on storage.objects from luminovia_removal_storage;
grant select,delete on storage.objects to luminovia_removal_storage;"#
    )?;

    // A public permissive policy cannot widen these rights. An inherited
    // grant also cannot add insert or update authority for this role.
    for (suffix, policy, operation) in [
        ("read", "permissive", "select"),
        ("read_limit", "restrictive", "select"),
        ("delete", "permissive", "delete"),
        ("delete_limit", "restrictive", "delete"),
        ("block_insert", "restrictive", "insert"),
        ("block_update", "restrictive", "update"),
    ] {
        let condition = match operation {
            "insert" => "with check (false)".to_owned(),
            "update" => "using (false) with check (false)".to_owned(),
            _ => {
                let mut sql = String::new();
                PostgresQueryBuilder.prepare_expr(&predicate(operation == "delete"), &mut sql);
                format!("using ({sql})")
            }
        };
        writeln!(
            out,
            r#"drop policy if exists native_removal_{suffix} on storage.objects;
create policy native_removal_{suffix} on storage.objects as {policy}
  for {operation} to luminovia_removal_storage {condition};"#
        )?;
    }
    writeln!(
        out,
        r#"create or replace view private.removal_storage_buckets with(security_barrier=true) as {buckets};
revoke all on private.removal_storage_buckets from public,anon,authenticated,service_role;
grant select on private.removal_storage_buckets to "{login}";
commit;"#
    )
}
