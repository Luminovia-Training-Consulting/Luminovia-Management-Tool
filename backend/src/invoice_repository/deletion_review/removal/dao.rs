//! Permission checks for the exact nonempty relations in a reviewed scope.
//! Never cache privileges across the storage handoff or a transaction boundary.
use super::*;

pub(super) async fn access(
    db: &mut PgConnection,
    op: &Operation,
    catalog: &Catalog,
    scope: &Scope,
) -> Result<BTreeMap<String, String>> {
    let counts = &op.expected.as_ref().ok_or(CHANGED)?["counts"];
    let mut tables = BTreeSet::new();
    for (name, _) in &scope.0 {
        if counts[name].as_u64().ok_or(CHANGED)? > 0 {
            catalog.primary_key(name)?;
            tables.insert(name.as_str());
        }
    }
    if tables.is_empty() {
        return Ok(BTreeMap::new());
    }
    let names: Vec<_> = tables.into_iter().collect();
    let (sql, args) = crate::invoice_repository::builder::statement(&scope_query(&names));
    let rows = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    approved_views(&names, rows)
}
fn scope_query(names: &[&str]) -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgExpr};
    let fixed = |s: &'static str| Expr::Constant(s.into());
    let current = Expr::from(Func::cust("pg_catalog.current_user"));
    let relation = Expr::col(("t", "oid"));
    let view = Expr::col(("v", "oid"));
    let keys = Query::select()
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(names.iter().map(|n| n.to_string()).collect::<Vec<_>>())
                    .cast_as("text[]"),
            ),
            "name",
        )
        .take();
    let trigger = Query::select()
        .column("tgrelid")
        .from(("pg_catalog", "pg_trigger"))
        .and_where(Expr::col("tgrelid").eq(relation.clone()))
        .and_where(Expr::col("tgenabled").is_in(["O", "A"].map(fixed)))
        .and_where(
            Expr::col("tgfoid")
                .eq(fixed("private.guard_permanent_deletion()").cast_as("regprocedure")),
        )
        .take();
    let mut q = Query::select();
    q.column(("requested", "name"))
        .expr(relation.clone().cast_as("bigint"))
        .from_subquery(keys, "requested")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "t",
            relation
                .clone()
                .eq(Expr::col(("requested", "name")).cast_as("regclass")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "v",
            Expr::col(("v", "relname"))
                .eq(fixed("removal_").concatenate(relation.clone().cast_as("text")))
                .and(Expr::col(("v", "relnamespace")).eq(fixed("private").cast_as("regnamespace")))
                .and(Expr::col(("v", "relkind")).eq(fixed("v"))),
        );
    for privilege in ["DELETE", "SELECT"] {
        q.and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(current.clone())
                .arg(view.clone())
                .arg(privilege)
                .into(),
        );
    }
    q.and_where(Expr::exists(trigger))
        .and_where(
            relation
                .ne(fixed("public.documents").cast_as("regclass"))
                .or(Func::cust("pg_catalog.has_column_privilege")
                    .arg(current)
                    .arg(view)
                    .arg("current_version_id")
                    .arg("UPDATE")),
        )
        .take()
}

fn approved_views(names: &[&str], rows: Vec<(String, i64)>) -> Result<BTreeMap<String, String>> {
    if rows.len() != names.len() {
        return Err(DENIED);
    }
    let mut views = BTreeMap::new();
    for (name, oid) in rows {
        let oid = u32::try_from(oid).ok().filter(|v| *v != 0).ok_or(DENIED)?;
        if names.binary_search(&name.as_str()).is_err()
            || views
                .insert(name, format!("private.removal_{oid}"))
                .is_some()
        {
            return Err(DENIED);
        }
    }
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_batch_requires_each_requested_relation_exactly_once() {
        let names = ["public.documents", "public.jobs"];
        let row = |i: usize, oid| (names[i].to_owned(), oid);
        let views = approved_views(&names, vec![row(1, 21), row(0, 20)]).unwrap();
        assert_eq!(views[names[0]], "private.removal_20");
        for bad in [
            vec![row(0, 20)],
            vec![row(1, 20), row(1, 21)],
            vec![row(0, 20), ("public.other".into(), 21)],
            vec![row(0, -1), row(1, 21)],
        ] {
            assert_eq!(approved_views(&names, bad), Err(DENIED));
        }
    }
}

use crate::invoice_repository::builder::{statement, text, uuid as key, uuid_set};
use sea_query::{
    Expr, ExprTrait, Func, IntoIden, JoinType, LockType, Order, Query, SelectStatement, TableRef,
    extension::postgres::PgFunc,
};
use sqlx::postgres::{PgQueryResult, PgRow};

const OVERFLOW: u64 = LIMIT as u64 + 1;
fn actor() -> Expr {
    Func::cust("auth.uid").into()
}
fn literal(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn pending() -> Expr {
    Expr::col("status").is_in(["pending", "failed"].map(literal))
}
fn paths(column: &'static str, keys: &[&str]) -> Expr {
    let values = keys.iter().copied().map(String::from).collect::<Vec<_>>();
    Expr::col(column).eq(PgFunc::any(Expr::val(values).cast_as("text[]")))
}
fn portal(column: &'static str) -> Expr {
    Expr::col(column).is_in(storage::BUCKETS.map(literal))
}
async fn present(db: &mut PgConnection, q: &mut SelectStatement) -> Result<bool> {
    let (sql, args) = statement(q.expr(Expr::Constant(1.into())).limit(1));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn operation_lookup(id: &str, permit: Option<&str>) -> SelectStatement {
    let mut q = Query::select();
    for field in [
        "id",
        "status",
        "target_id",
        "plan_id",
        "objects",
        "authorization_context",
        "organisation_id",
        "scope",
    ] {
        q.expr_as(Expr::col(("o", field)).cast_as("text"), field);
    }
    q.column(("o", "kind"))
        .column(("o", "applied"))
        .column(("o", "authority"))
        .expr_as(Expr::col(("p", "snapshot")).cast_as("text"), "snapshot")
        .from_as(("private", "removal_operations"), "o")
        .join_as(
            JoinType::LeftJoin,
            ("private", "deletion_plans"),
            "p",
            Expr::col(("p", "id"))
                .equals(("o", "plan_id"))
                .and(Expr::col(("p", "actor_id")).equals(("o", "actor_id")))
                .and(Expr::col(("p", "kind")).equals(("o", "kind")))
                .and(Expr::col(("p", "target_id")).equals(("o", "target_id"))),
        )
        .and_where(Expr::col(("o", "id")).eq(key(id)))
        .and_where(Expr::col(("o", "actor_id")).eq(actor()));
    if let Some(permit) = permit {
        let d = Query::select()
            .column("id")
            .from_as(("private", "deletion_permits"), "d")
            .and_where(Expr::col(("d", "operation_id")).equals(("o", "id")))
            .and_where(Expr::col(("d", "actor_id")).eq(actor()))
            .and_where(Expr::col(("d", "id")).eq(key(permit)))
            .and_where(Expr::col(("d", "expires_at")).gt(Func::cust("clock_timestamp")))
            .take();
        q.and_where(Expr::exists(d));
    }
    q.lock_with_tables(LockType::Update, ["o"]).take()
}

pub(super) async fn operation(
    db: &mut PgConnection,
    id: &str,
    permit: Option<&String>,
) -> Result<PgRow> {
    let (sql, args) = statement(&operation_lookup(id, permit.map(String::as_str)));
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn fences(db: &mut PgConnection, keys: &[&str]) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["bucket", "path"])
            .from(("private", "deletion_storage_fences"))
            .and_where(paths("path", keys))
            .and_where(portal("bucket"))
            .limit(OVERFLOW),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn version_count(
    db: &mut PgConnection,
    keys: &[&str],
    expected: usize,
) -> Result<usize> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("public", "document_versions"))
            .and_where(paths("object_path", keys))
            .limit(expected as u64 + 1),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}
pub(super) async fn storage_present(db: &mut PgConnection, keys: &[&str]) -> Result<bool> {
    present(
        db,
        Query::select()
            .from(("storage", "objects"))
            .and_where(portal("bucket_id"))
            .and_where(paths("name", keys)),
    )
    .await
}
pub(super) async fn non_owner(db: &mut PgConnection, id: &str) -> Result<bool> {
    let owner = Expr::col("owner_id");
    present(
        db,
        Query::select()
            .from(("public", "documents"))
            .and_where(Expr::col("id").eq(key(id)))
            .and_where(
                owner
                    .clone()
                    .ne(actor())
                    .or(owner.clone().is_null().and(actor().is_not_null()))
                    .or(owner.is_not_null().and(actor().is_null())),
            ),
    )
    .await
}
pub(super) async fn mark_applied(db: &mut PgConnection, id: &str) -> Result<PgQueryResult> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_operations"))
            .value("applied", true)
            .and_where(Expr::col("id").eq(key(id)))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("applied").not())
            .and_where(pending()),
    );
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
pub(super) async fn completion(
    db: &mut PgConnection,
    op: &Operation,
    plan: &str,
) -> Result<PgQueryResult> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_completion"))
            .value("status", literal("completed"))
            .value(
                "completed_at",
                Expr::val(jiff::Timestamp::now().to_string())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value("objects", literal("[]").cast_as("jsonb"))
            .value("scope", literal("[]").cast_as("jsonb"))
            .and_where(Expr::col("id").eq(key(&op.result.operation_id)))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("plan_id").eq(key(plan)))
            .and_where(Expr::col("kind").eq(op.result.kind.clone()))
            .and_where(Expr::col("target_id").eq(key(&op.result.id)))
            .and_where(Expr::col("applied"))
            .and_where(pending()),
    );
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
pub(super) async fn plans_remain(db: &mut PgConnection, op: &Operation) -> Result<bool> {
    present(
        db,
        Query::select()
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("kind").eq(op.result.kind.clone()))
            .and_where(Expr::col("target_id").eq(key(&op.result.id))),
    )
    .await
}
pub(super) async fn notices(
    db: &mut PgConnection,
    jobs: &[String],
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("kind"))
            .from(("public", "notifications"))
            .and_where(uuid_set("resource_id", jobs))
            .limit(OVERFLOW),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn notices_remain(db: &mut PgConnection, ids: &[String]) -> Result<bool> {
    present(
        db,
        Query::select()
            .from(("public", "notifications"))
            .and_where(uuid_set("id", ids)),
    )
    .await
}

pub(super) async fn identity(db: &mut PgConnection, target: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("identity_created_at"))
            .from(("private", "removal_account_identity"))
            .and_where(
                Expr::from(
                    Func::cust("current_setting")
                        .arg(literal("luminovia.removal_account"))
                        .arg(true),
                )
                .eq(target.to_owned()),
            ),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn account_enabled(db: &mut PgConnection) -> Result<bool> {
    present(
        db,
        Query::select()
            .from(("private", "removal_account_mode"))
            .and_where(Expr::col("enabled")),
    )
    .await
}
pub(super) async fn original_profile(db: &mut PgConnection, id: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::from(Func::cust("to_jsonb").arg(Expr::col("p"))).cast_as("text"))
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col("id").eq(key(id)))
            .and_where(Expr::col("id").ne(actor()))
            .and_where(Expr::col("active").not()),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(CHANGED)
}
pub(super) async fn constraints(db: &mut PgConnection) -> Result<Vec<(i64, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("oid").cast_as("bigint"))
            .expr(Expr::col("conrelid").cast_as("regclass").cast_as("text"))
            .from(("pg_catalog", "pg_constraint"))
            .and_where(Expr::col("contype").eq(literal("f")))
            .and_where(Expr::col("confrelid").eq(literal("auth.users").cast_as("regclass")))
            .and_where(
                Expr::col("connamespace")
                    .is_in(["public", "private"].map(|v| literal(v).cast_as("regnamespace"))),
            )
            .limit(OVERFLOW),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn unpack(ids: Vec<String>) -> Expr {
    Func::cust("unnest")
        .arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]"))
        .into()
}
pub(super) async fn capture(
    db: &mut PgConnection,
    operation: &str,
    jobs: &[String],
) -> Result<PgQueryResult> {
    let source = Query::select()
        .expr(key(operation))
        .expr(unpack(jobs.to_vec()))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "removal_dependent_capture"))
            .columns(["operation_id", "job_id"])
            .select_from(source)
            .expect("two capture columns"),
    );
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
pub(super) async fn successors(
    db: &mut PgConnection,
    rooms: &[String],
    owners: Vec<Option<String>>,
    id: &str,
) -> Result<PgQueryResult> {
    if rooms.len() != owners.len() {
        return Err(CHANGED);
    }
    // Keep an absent successor as a SQL NULL, never a placeholder UUID.
    let values = owners
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect::<Vec<_>>();
    let successor = Expr::from(
        Func::cust("nullif")
            .arg(Func::cust("unnest").arg(Expr::val(values).cast_as("text[]")))
            .arg(""),
    )
    .cast_as("uuid");
    let source = Query::select()
        .expr_as(unpack(rooms.to_vec()), "room")
        .expr_as(successor, "successor")
        .take();
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_dependent_owners"))
            .value("owner_id", Expr::col(("v", "successor")))
            .from(TableRef::SubQuery(Box::new(source), "v".into_iden()))
            .and_where(Expr::col("id").equals(("v", "room")))
            .and_where(Expr::col("owner_id").eq(key(id))),
    );
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
pub(super) async fn rooms_remain(db: &mut PgConnection, id: &str) -> Result<bool> {
    present(
        db,
        Query::select()
            .from(("public", "chat_rooms"))
            .and_where(Expr::col("owner_id").eq(key(id))),
    )
    .await
}
pub(super) async fn jobs(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["status", "capacity"])
            .from(("public", "jobs"))
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc)
            .limit(OVERFLOW),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn confirmed(db: &mut PgConnection, ids: &[String]) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .from(("public", "job_claims"))
            .and_where(uuid_set("job_id", ids))
            .and_where(Expr::col("status").eq(literal("confirmed")))
            .limit(OVERFLOW),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod operation_tests {
    use super::*;
    #[test]
    fn permit_gate_is_bound_and_only_the_operation_is_locked() {
        for permit in [None, Some("secret-permit")] {
            let (query, _) = statement(&operation_lookup("operation-key", permit));
            assert!(!query.0.contains("operation-key"));
            assert!(!query.0.contains("secret-permit"));
            assert_eq!(query.0.contains("deletion_permits"), permit.is_some());
            assert_eq!(query.0.contains("clock_timestamp"), permit.is_some());
            assert!(query.0.contains("actor_id"));
            assert!(query.0.ends_with("FOR UPDATE OF \"o\""));
        }
    }
}

fn internal_installation(id: &str) -> SelectStatement {
    let role = Query::select()
        .column("rolname")
        .from(("pg_catalog", "pg_roles"))
        .and_where(Expr::col("rolname").eq(literal("luminovia_removal_auth")))
        .take();
    Query::select()
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq(literal("internal")))
        .and_where(Expr::col("installation_id").eq(key(id)))
        .and_where(Expr::exists(role).not())
        .take()
}
#[cfg(unix)]
pub(super) async fn installation_allowed(db: &mut PgConnection, id: &str) -> Result<bool> {
    let privilege =
        |function: sea_query::FunctionCall, table: &'static str, rights: &'static str| {
            Expr::from(
                function
                    .arg(Func::cust("pg_catalog.session_user"))
                    .arg(literal(table))
                    .arg(literal(rights)),
            )
        };
    present(
        db,
        internal_installation(id)
            .and_where(privilege(
                Func::cust("pg_catalog.has_table_privilege"),
                "private.removal_account_identity",
                "SELECT",
            ))
            .and_where(
                privilege(
                    Func::cust("pg_catalog.has_any_column_privilege"),
                    "auth.users",
                    "SELECT,INSERT,UPDATE",
                )
                .not(),
            )
            .and_where(
                privilege(
                    Func::cust("pg_catalog.has_table_privilege"),
                    "auth.users",
                    "DELETE,TRUNCATE",
                )
                .not(),
            ),
    )
    .await
}
pub(super) async fn handoff(
    db: &mut PgConnection,
    permit: &str,
    operation: &str,
    user: &str,
    expected: &str,
    installation: &str,
) -> Result<(String, String)> {
    use sea_query::extension::postgres::PgExpr;
    let snapshot = Expr::col(("d", "snapshot"));
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::from(Func::cust("clock_timestamp")).cast_as("text"))
            .expr(Expr::col(("p", "expires_at")).cast_as("text"))
            .from_as(("private", "deletion_permits"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "removal_operations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("p", "operation_id"))
                    .and(Expr::col(("o", "actor_id")).equals(("p", "actor_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_plans"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("o", "plan_id"))
                    .and(Expr::col(("d", "actor_id")).equals(("o", "actor_id")))
                    .and(Expr::col(("d", "kind")).equals(("o", "kind")))
                    .and(Expr::col(("d", "target_id")).equals(("o", "target_id")))
                    .and(
                        snapshot
                            .clone()
                            .get_json_field(literal("scope"))
                            .eq(Expr::col(("o", "scope"))),
                    ),
            )
            .and_where(Expr::col(("p", "id")).eq(key(permit)))
            .and_where(Expr::col(("p", "actor_id")).eq(actor()))
            .and_where(Expr::col(("p", "operation_id")).eq(key(operation)))
            .and_where(Expr::col(("o", "kind")).eq(literal("account")))
            .and_where(Expr::col(("o", "applied")))
            .and_where(Expr::col(("o", "status")).is_in(["pending", "failed"].map(literal)))
            .and_where(Expr::col(("o", "target_id")).eq(key(user)))
            .and_where(Expr::col(("o", "target_id")).ne(actor()))
            .and_where(Expr::col(("o", "authority")).eq(literal("admin")))
            .and_where(
                snapshot
                    .clone()
                    .get_json_field(literal("hashes"))
                    .cast_json_field(literal("auth.users"))
                    .eq(expected.to_owned()),
            )
            .and_where(
                snapshot
                    .get_json_field(literal("blockers"))
                    .eq(literal("[]").cast_as("jsonb")),
            )
            .and_where(Expr::exists(
                internal_installation(installation)
                    .column("singleton")
                    .take(),
            )),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

pub(super) async fn issue(db: &mut PgConnection, operation: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "removal_permits"))
            .columns(["operation_id", "actor_id"])
            .values_panic([key(operation), actor()])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
