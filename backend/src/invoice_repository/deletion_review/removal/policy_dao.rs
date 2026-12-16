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

pub async fn check_identity(db: &mut PgConnection, installation: &str) -> Result<()> {
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    let isolated = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .eq(role())
                .or(Expr::col("roleid").eq(role())),
        )
        .take();
    let mut q = Query::select();
    q.column(("r", "oid"))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(session.clone()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::col("rolbypassrls"))
        .and_where(Expr::exists(isolated).not())
        .and_where(Expr::exists(
            super::super::confirm_dao::internal()
                .and_where(Expr::col("installation_id").eq(uuid(installation)))
                .take(),
        ));
    for flag in [
        "rolsuper",
        "rolinherit",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
    ] {
        q.and_where(Expr::col(flag).not());
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub async fn require_account_storage(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column(("a", "enabled"))
            .from_as(("private", "removal_account_mode"), "a")
            .from_as(("private", "removal_storage_mode"), "s")
            .and_where(Expr::col(("a", "enabled")))
            .and_where(Expr::col(("s", "enabled"))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn require_audit_attribution(db: &mut PgConnection) -> Result<()> {
    use sea_query::{JoinType, extension::postgres::PgFunc};
    let mut q = Query::select();
    q.column(("k", "oid"))
        .from_as(("pg_catalog", "pg_constraint"), "k")
        .and_where(Expr::col("conname").eq("audit_events_actor_id_fkey"))
        .and_where(Expr::col("contype").eq(literal("f")))
        .and_where(Expr::col("convalidated"))
        .and_where(Expr::col("confdeltype").eq(literal("n")))
        .and_where(Expr::col(("a", "attnotnull")).not());
    for (alias, relation, key, table, column) in [
        ("a", "conrelid", "conkey", "public.audit_events", "actor_id"),
        ("b", "confrelid", "confkey", "public.profiles", "id"),
    ] {
        let keys = Expr::col(("k", key));
        q.join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_attribute"),
            alias,
            Expr::col((alias, "attrelid"))
                .equals(("k", relation))
                .and(Expr::col((alias, "attnum")).eq(PgFunc::any(keys.clone()))),
        )
        .and_where(Expr::col(("k", relation)).eq(literal(table).cast_as("regclass")))
        .and_where(Expr::from(Func::cust("pg_catalog.cardinality").arg(keys)).eq(1i32))
        .and_where(Expr::col((alias, "attname")).eq(column));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(super::CHANGED)?;
    Ok(())
}

fn object_policies() -> SelectStatement {
    let filter = |name| {
        Func::cust("pg_catalog.pg_get_expr")
            .arg(Expr::col(name))
            .arg(Expr::col("polrelid"))
    };
    Query::select()
        .expr(Expr::col("polname").cast_as("text"))
        .expr(Expr::col("polcmd").cast_as("text"))
        .column("polpermissive")
        .expr(filter("polqual"))
        .expr(filter("polwithcheck"))
        .from(("pg_catalog", "pg_policy"))
        .and_where(Expr::col("polrelid").eq(literal("storage.objects").cast_as("regclass")))
        .and_where(
            Func::cust("pg_catalog.starts_with")
                .arg(Expr::col("polname"))
                .arg("native_removal_")
                .into(),
        )
        .take()
}
type Policy = (String, String, bool, Option<String>, Option<String>);
pub(super) async fn storage_settings(db: &mut PgConnection) -> Result<Vec<Policy>> {
    use sea_query::{JoinType, extension::postgres::PgFunc};
    let other = Query::select()
        .column(("o", "roleid"))
        .from_as(("pg_catalog", "pg_auth_members"), "o")
        .and_where(
            Expr::col(("o", "member"))
                .eq(role())
                .or(Expr::col(("o", "roleid"))
                    .eq(role())
                    .and(Expr::col(("o", "member")).ne(Expr::col(("m", "member"))))),
        )
        .take();
    let rls = Query::select()
        .column("oid")
        .from(("pg_catalog", "pg_class"))
        .and_where(Expr::col("oid").eq(literal("storage.objects").cast_as("regclass")))
        .and_where(Expr::col("relrowsecurity"))
        .take();
    let mut q = Query::select();
    q.column(("r", "oid"))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_auth_members"),
            "m",
            Expr::col(("m", "roleid")).eq(role()),
        )
        .and_where(
            Expr::col(("m", "member")).eq(literal("supabase_storage_admin").cast_as("regrole")),
        )
        .and_where(Expr::col("rolname").eq("luminovia_removal_storage"))
        .and_where(Expr::col(("m", "set_option")))
        .and_where(Expr::exists(other).not())
        .and_where(Expr::exists(rls))
        .and_where(
            table_privilege(literal("storage.objects"), "INSERT,UPDATE,TRUNCATE,TRIGGER").not(),
        )
        .and_where(table_privilege(literal("storage.objects"), "SELECT"))
        .and_where(table_privilege(literal("storage.objects"), "DELETE"));
    for flag in [
        "inherit_option",
        "admin_option",
        "rolcanlogin",
        "rolinherit",
        "rolsuper",
        "rolcreaterole",
        "rolcreatedb",
        "rolreplication",
        "rolbypassrls",
    ] {
        q.and_where(Expr::col(flag).not());
    }
    for column in ["permit_id", "bucket", "path"] {
        q.and_where(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(Func::cust("pg_catalog.session_user"))
                .arg("private.native_removal_storage_permits")
                .arg(column)
                .arg("INSERT")
                .into(),
        );
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (sql, args) = statement(
        object_policies()
            .and_where(
                Expr::from(Func::cust("pg_catalog.cardinality").arg(Expr::col("polroles")))
                    .eq(1i32),
            )
            .and_where(
                literal("luminovia_removal_storage")
                    .cast_as("regrole")
                    .cast_as("oid")
                    .eq(PgFunc::any(Expr::col("polroles"))),
            )
            .limit(7),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn inspect(db: &mut PgConnection, login: &str) -> Result<String> {
    use sqlx::Connection;
    let mut tx = db
        .begin_with("begin isolation level repeatable read, read only")
        .await?;
    context_dao::apply(
        &mut tx,
        [
            Marker::text("search_path", ""),
            Marker::text("statement_timeout", "5s"),
        ],
    )
    .await?;
    let hash = super::fence::fingerprint(&mut tx, login).await?;
    tx.rollback().await?;
    Ok(hash)
}
pub(super) async fn policy_body(db: &mut PgConnection) -> Result<String> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("pg_catalog.pg_get_functiondef")
                .arg(literal("private.deletion_row_fenced(text,jsonb)").cast_as("regprocedure")),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

fn triggers() -> SelectStatement {
    Query::select()
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "c",
            Expr::col(("c", "oid")).equals(("t", "tgrelid")),
        )
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("c", "relnamespace")).is_in(schemas(false)))
        .take()
}

pub(super) enum Definition {
    Triggers,
    Functions,
    Views,
    Policies,
}
impl Definition {
    pub(super) async fn read(self, db: &mut PgConnection) -> Result<Vec<(String, String)>> {
        use super::{LIMIT, checked};
        use sea_query::Order;
        let mut q = Query::select();
        let limit = LIMIT as u64 + 1;
        match self {
            Self::Triggers => {
                let (sql, args) = statement(
                    triggers()
                        .expr(Expr::col(("c", "oid")).cast_as("regclass").cast_as("text"))
                        .expr(Expr::col(("t", "tgname")).cast_as("text"))
                        .expr(Expr::col(("t", "tgenabled")).cast_as("text"))
                        .expr(
                            Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))),
                        )
                        .limit(limit),
                );
                let mut rows: Vec<(String, String, String, String)> =
                    checked(sqlx::query_as_with(sql, args).fetch_all(db).await?)?;
                // Byte order is the original C collation, independent of server locale.
                rows.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
                return Ok(rows
                    .into_iter()
                    .map(|(_, _, enabled, body)| (enabled, body))
                    .collect());
            }
            Self::Functions => {
                let signature = Expr::col("oid").cast_as("regprocedure").cast_as("text");
                q.expr(signature.clone())
                    .expr(Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col("oid")))
                    .from(("pg_catalog", "pg_proc"))
                    .and_where(
                        Expr::col("oid").in_subquery(triggers().column(("t", "tgfoid")).take()),
                    )
                    .order_by_expr(signature, Order::Asc);
            }
            Self::Views => {
                let prefix = |p: &'static str| {
                    Expr::from(
                        Func::cust("pg_catalog.starts_with")
                            .arg(Expr::col("relname"))
                            .arg(p),
                    )
                };
                q.expr(Expr::col("relname").cast_as("text"))
                    .expr(
                        Func::cust("pg_catalog.pg_get_viewdef")
                            .arg(Expr::col("oid"))
                            .arg(false),
                    )
                    .from(("pg_catalog", "pg_class"))
                    .and_where(
                        Expr::col("relnamespace").eq(literal("private").cast_as("regnamespace")),
                    )
                    .and_where(Expr::col("relkind").eq(literal("v")))
                    .and_where(prefix("removal_").or(prefix("deletion_")));
            }
            Self::Policies => {
                let filter = |name: &'static str| {
                    Func::cust("pg_catalog.pg_get_expr")
                        .arg(Expr::col(name))
                        .arg(Expr::col("polrelid"))
                };
                q.expr(Expr::col("polname").cast_as("text"))
                    .expr(
                        Func::cust("pg_catalog.json_build_array")
                            .arg(Expr::col("polcmd").cast_as("text"))
                            .arg(Expr::col("polpermissive"))
                            .arg(Expr::col("polroles"))
                            .arg(filter("polqual"))
                            .arg(filter("polwithcheck"))
                            .cast_as("text"),
                    )
                    .from(("pg_catalog", "pg_policy"))
                    .and_where(
                        Expr::col("polrelid").eq(literal("storage.objects").cast_as("regclass")),
                    )
                    .and_where(
                        Func::cust("pg_catalog.starts_with")
                            .arg(Expr::col("polname"))
                            .arg("native_removal_")
                            .into(),
                    );
            }
        }
        let (sql, args) = statement(q.limit(limit));
        let mut rows: Vec<(String, String)> =
            checked(sqlx::query_as_with(sql, args).fetch_all(db).await?)?;
        if !matches!(self, Self::Functions) {
            rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        Ok(rows)
    }
}

pub(super) async fn begin_worker(pool: &sqlx::PgPool) -> sqlx::Result<super::Tx> {
    pool.begin_with(crate::invoice_repository::session_dao::FRESH).await
}

pub(super) async fn begin_check(db: &mut PgConnection) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    use sqlx::Connection;
    db.begin_with(crate::invoice_repository::session_dao::FRESH).await
}
