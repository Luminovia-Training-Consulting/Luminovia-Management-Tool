//! Typed verification for the restricted mail settings writer login.
use sea_query::{Expr, ExprTrait, Func, Query};

fn vault_procedures(login: Expr) -> sea_query::SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_proc"), "p")
        .and_where(Expr::col(("p", "pronamespace")).eq(Expr::val("vault").cast_as("regnamespace")))
        .and_where(
            Expr::col(("p", "oid"))
                .ne(Expr::val("vault.create_secret(text,text,text,uuid)").cast_as("regprocedure")),
        )
        .and_where(
            Func::cust("pg_catalog.has_function_privilege")
                .arg(login)
                .arg(Expr::col(("p", "oid")))
                .arg("EXECUTE")
                .into(),
        )
        .take()
}

fn vault_relations(login: Expr) -> sea_query::SelectStatement {
    let columns = Func::cust("pg_catalog.has_any_column_privilege")
        .arg(login.clone())
        .arg(Expr::col(("c", "oid")))
        .arg("SELECT,INSERT,UPDATE,REFERENCES");
    let table = Func::cust("pg_catalog.has_table_privilege")
        .arg(login)
        .arg(Expr::col(("c", "oid")))
        .arg("DELETE,TRUNCATE,TRIGGER");
    Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(Expr::col(("c", "relnamespace")).eq(Expr::val("vault").cast_as("regnamespace")))
        .and_where(Expr::col(("c", "relkind")).is_in(["r", "v", "m", "p"]))
        .and_where(columns.or(table))
        .take()
}

fn extra_memberships() -> sea_query::SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(Expr::col(("m", "member")).equals(("r", "oid")))
        .and_where(
            Expr::col(("m", "roleid"))
                .ne(Expr::val("authenticated").cast_as("regrole"))
                .or(Expr::col(("m", "admin_option")))
                .or(Expr::col(("m", "inherit_option"))),
        )
        .take()
}

/// Emit a fail-closed role check: an empty regrole cast aborts the installer.
pub(super) fn check(login: &str) -> String {
    let role = Expr::col(("r", "oid"));
    let allowed = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col(("r", "rolname")).eq(login.to_owned()))
        .and_where(Expr::col(("r", "rolcanlogin")))
        .and_where(Expr::col(("r", "rolname")).is_not_in([
            "anon",
            "authenticated",
            "service_role",
            "authenticator",
        ]))
        .and_where(
            Expr::col(("r", "rolsuper"))
                .or(Expr::col(("r", "rolinherit")))
                .or(Expr::col(("r", "rolcreatedb")))
                .or(Expr::col(("r", "rolcreaterole")))
                .or(Expr::col(("r", "rolreplication")))
                .or(Expr::col(("r", "rolbypassrls")))
                .not(),
        )
        .and_where(
            Func::cust("pg_catalog.pg_has_role")
                .arg(role.clone())
                .arg("authenticated")
                .arg("SET")
                .into(),
        )
        .and_where(Expr::exists(extra_memberships()).not())
        .and_where(Expr::exists(vault_procedures(role.clone())).not())
        .and_where(Expr::exists(vault_relations(role.clone())).not())
        .and_where(
            Expr::from(
                Func::cust("pg_catalog.has_schema_privilege")
                    .arg(role)
                    .arg("vault")
                    .arg("CREATE"),
            )
            .not(),
        )
        .take();
    crate::trigger_verification::role_check(login, Expr::exists(allowed))
}

#[test]
fn mail_writer_preflight_keeps_vault_privileges_fail_closed() {
    let sql = check("mail_writer_fixture");
    for fragment in [
        "mail_writer_fixture",
        "pg_roles",
        "rolcanlogin",
        "pg_auth_members",
        "authenticated",
        "pg_proc",
        "vault.create_secret(text,text,text,uuid)",
        "has_function_privilege",
        "pg_class",
        "has_any_column_privilege",
        "has_table_privilege",
        "has_schema_privilege",
        "regrole",
    ] {
        assert!(sql.contains(fragment), "missing {fragment}: {sql}");
    }
    for privilege in ["SELECT,INSERT,UPDATE,REFERENCES", "DELETE,TRUNCATE,TRIGGER"] {
        assert!(sql.contains(privilege));
    }
}
