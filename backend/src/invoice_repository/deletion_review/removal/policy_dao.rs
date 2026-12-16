//! Recheck the execution login and the three pinned cleanup triggers in one snapshot.
use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::{
    builder::{statement, uuid},
    context_dao::{self, Marker},
};
use sea_query::{Cond, Expr, ExprTrait, Func, LockType, Query, SelectStatement};

fn literal(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn role() -> Expr {
    Expr::col(("r", "oid"))
}
fn table_privilege(table: Expr, access: &'static str) -> Expr {
    Func::cust("pg_catalog.has_table_privilege")
        .arg(role())
        .arg(table)
        .arg(access)
        .into()
}
fn column_privilege(table: &'static str, column: &'static str, access: &'static str) -> Expr {
    Func::cust("pg_catalog.has_column_privilege")
        .arg(role())
        .arg(table)
        .arg(column)
        .arg(access)
        .into()
}
fn schemas(storage: bool) -> Vec<Expr> {
    ["public", "private", "auth", "storage"]
        .into_iter()
        .take(if storage { 4 } else { 3 })
        .map(|s| literal(s).cast_as("regnamespace"))
        .collect()
}
fn hooks_query(login: &str) -> SelectStatement {
    let membership = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .eq(role())
                .or(Expr::col("roleid").eq(role())),
        )
        .take();
    let owned = Query::select()
        .column("oid")
        .from(("pg_catalog", "pg_class"))
        .and_where(Expr::col("relowner").eq(role()))
        .and_where(Expr::col("relnamespace").is_in(schemas(false)))
        .take();
    let writable = Query::select()
        .column("oid")
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(Expr::col("relkind").is_in(["r", "p", "f"].map(literal)))
        .and_where(Expr::col("relnamespace").is_in(schemas(true)))
        .and_where(table_privilege(Expr::col(("c", "oid")), "DELETE,TRUNCATE"))
        .take();
    let create = Query::select()
        .column("oid")
        .from_as(("pg_catalog", "pg_namespace"), "n")
        .and_where(Expr::col("nspname").is_in(["private", "auth", "storage", "public"]))
        .and_where(
            Func::cust("pg_catalog.has_schema_privilege")
                .arg(role())
                .arg(Expr::col(("n", "oid")))
                .arg("CREATE")
                .into(),
        )
        .take();
    let mut q = Query::select();
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    q.expr(
        Func::cust("pg_catalog.obj_description")
            .arg(Expr::col(("t", "oid")))
            .arg("pg_trigger"),
    )
    .expr(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))))
    .from_as(("pg_catalog", "pg_roles"), "r")
    .from_as(("pg_catalog", "pg_trigger"), "t")
    .and_where(Expr::col("rolname").eq(session.clone()))
    .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
    .and_where(Expr::col("rolname").eq(login.to_owned()))
    .and_where(Expr::col("rolname").is_not_in([
        "authenticated",
        "anon",
        "authenticator",
        "service_role",
        "postgres",
    ]))
    .and_where(Expr::col("rolcanlogin"))
    .and_where(Expr::col("rolbypassrls"));
    for (name, value) in [("role", "none"), ("session_replication_role", "origin")] {
        q.and_where(Expr::from(Func::cust("pg_catalog.current_setting").arg(name)).eq(value));
    }
    for flag in [
        "rolsuper",
        "rolinherit",
        "rolcreaterole",
        "rolcreatedb",
        "rolreplication",
    ] {
        q.and_where(Expr::col(flag).not());
    }
    for check in [membership, owned, writable, create] {
        q.and_where(Expr::exists(check).not());
    }
    // The namespace check covers both private and public CREATE rights.
    q.and_where(table_privilege(literal("auth.users"), "DELETE").not())
        .and_where(
            Expr::from(
                Func::cust("pg_catalog.has_database_privilege")
                    .arg(role())
                    .arg(Func::cust("pg_catalog.current_database"))
                    .arg("CREATE"),
            )
            .not(),
        );
    for name in ["private.removal_permits", "private.removal_plans"] {
        q.and_where(table_privilege(literal(name), "DELETE"));
    }
    q.and_where(column_privilege(
        "private.removal_operations",
        "applied",
        "UPDATE",
    ));
    for column in ["scope", "status"] {
        q.and_where(column_privilege("private.removal_operations", column, "UPDATE").not());
    }
    for name in [
        "private.deletion_operations",
        "private.removal_completion_guard",
    ] {
        q.and_where(
            Expr::from(
                Func::cust("pg_catalog.has_any_column_privilege")
                    .arg(role())
                    .arg(name)
                    .arg("UPDATE"),
            )
            .not(),
        );
    }
    for column in ["scope", "status", "completed_at", "objects"] {
        q.and_where(column_privilege(
            "private.removal_completion",
            column,
            "UPDATE",
        ));
    }
    let mut triggers = Cond::any();
    for (table, name) in [
        ("public.jobs", "clean_deleted_job_notifications"),
        (
            "private.customer_order_receipts",
            "clean_customer_order_receipt",
        ),
        (
            "private.deletion_operations",
            "clear_completed_deletion_review",
        ),
    ] {
        triggers = triggers.add(
            Expr::col("tgrelid")
                .eq(literal(table).cast_as("regclass"))
                .and(Expr::col("tgname").eq(name)),
        );
    }
    q.cond_where(triggers)
        .and_where(Expr::col("tgenabled").eq(literal("O")))
        .and_where(Expr::col("tgisinternal").not())
        .and_where(column_privilege("storage.objects", "name", "SELECT"))
        .limit(4)
        .take()
}
pub(super) async fn hooks(
    db: &mut PgConnection,
    login: &str,
) -> Result<Vec<(Option<String>, String)>> {
    context_dao::apply(
        db,
        [
            Marker::text("search_path", ""),
            Marker::text("row_security", "off"),
            Marker::text("TimeZone", "UTC"),
            Marker::text("DateStyle", "ISO, YMD"),
            Marker::text("lock_timeout", "2s"),
            Marker::text("statement_timeout", "5s"),
            Marker::text("idle_in_transaction_session_timeout", "15s"),
            Marker::text("jit", "off"),
        ],
    )
    .await?;
    sqlx::query("set constraints all immediate")
        .execute(&mut *db)
        .await?;
    let (sql, args) = statement(&hooks_query(login));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn actor(db: &mut PgConnection, key: &str) -> Result<()> {
    let internal = Query::select()
        .column("edition")
        .from(("private", "installation_identity"))
        .and_where(Expr::col("edition").eq(literal("internal")))
        .take();
    let user = Expr::col(("p", "id"));
    let setup = Query::select()
        .column("user_id")
        .from(("private", "account_password_setup"))
        .and_where(Expr::col("user_id").eq(user.clone()))
        .take();
    let roles = Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").eq(user.clone()))
        .and_where(
            Expr::col("role").is_in(
                [
                    "owner",
                    "admin",
                    "management",
                    "lecturer",
                    "senior_lecturer",
                    "client",
                ]
                .map(literal),
            ),
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .and_where(user.clone().eq(Func::cust("auth.uid")))
            .and_where(user.eq(uuid(key)))
            .and_where(Expr::col("active"))
            .and_where(Expr::exists(internal))
            .and_where(Expr::exists(setup).not())
            .and_where(Expr::exists(roles)),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn permit(db: &mut PgConnection, key: &str, operation: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_permits"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("operation_id").eq(uuid(operation)))
            .and_where(Expr::col("actor_id").eq(Func::cust("auth.uid")))
            .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
