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
