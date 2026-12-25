//! Locked contact lookup used during handover revalidation.
use super::*;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockBehavior, LockType, Order, Query};

pub(super) async fn contacts(
    db: &mut PgConnection,
    source: &str,
    replacement: Option<&str>,
) -> std::result::Result<Vec<(String, String, bool)>, sqlx::Error> {
    let mut q = Query::select().to_owned();
    q.expr(Expr::col("id").cast_as("text"))
        .expr(Expr::col("organisation_id").cast_as("text"))
        .expr(Expr::col("archived_at").is_null())
        .from(("public", "organisation_contacts"))
        .and_where(
            Expr::col("id").is_in([
                uuid(source),
                Expr::val(replacement.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            ]),
        )
        .order_by("id", Order::Asc)
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

use sea_query::{Func, IntoIden, JoinType, TableRef};
pub(super) async fn authorized(db: &mut PgConnection) -> Result<bool> {
    let internal = Query::select()
        .column("edition")
        .from(("private", "installation_identity"))
        .and_where(Expr::col("edition").eq(Expr::Constant("internal".into())))
        .take();
    let fixed = |s: &'static str| Expr::Constant(s.into());
    let (sql, args) = statement(
        Query::select()
            .column(("a", "id"))
            .from_as(("public", "profiles"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("a", "id")).eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col(("a", "active")))
            .and_where(Expr::exists(internal))
            .and_where(
                Expr::col(("r", "permission"))
                    .eq(fixed("organisations.manage"))
                    .or(Expr::col(("u", "role"))
                        .is_in(["owner", "admin"].map(fixed))
                        .and(Expr::col(("r", "permission")).eq(fixed("users.manage")))),
            )
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

type Assignment = (String, i32, Option<String>);
pub(super) async fn assignments(
    db: &mut PgConnection,
    source: &str,
) -> sqlx::Result<Vec<Assignment>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "run_id")).cast_as("text"))
            .column(("s", "version"))
            .expr(Expr::col(("r", "organisation_id")).cast_as("text"))
            .from_as(("private", "course_workspace_settings"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "run_id")),
            )
            .and_where(Expr::col(("s", "contact_id")).eq(uuid(source)))
            .order_by(("r", "id"), Order::Asc)
            .limit(LIMIT as u64 + 1)
            .lock_with_tables_behavior(LockType::Share, ["r"], LockBehavior::Nowait),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn valid_context(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .expr(Func::cust("pg_catalog.current_setting").arg("transaction_isolation"))
            .expr(
                Func::cust("pg_catalog.current_setting")
                    .arg("request.path")
                    .arg(true),
            ),
    );
    let (level, path): (String, Option<String>) =
        sqlx::query_as_with(sql, args).fetch_one(db).await?;
    Ok(level == "read committed" && path.as_deref() == Some("/rpc/reassign_organisation_contact"))
}

pub(super) async fn reassign(
    db: &mut PgConnection,
    source: &str,
    replacement: Option<&str>,
    versions: BTreeSet<i32>,
) -> Result<u64> {
    let mut current = Vec::with_capacity(versions.len());
    let mut next = Vec::with_capacity(versions.len());
    for v in versions {
        current.push(v);
        next.push(v.checked_add(1).ok_or(CHANGED)?);
    }
    let unpack =
        |v: Vec<i32>| Func::cust("pg_catalog.unnest").arg(Expr::val(v).cast_as("integer[]"));
    let input = Query::select()
        .expr_as(unpack(current), "previous")
        .expr_as(unpack(next), "successor")
        .take();
    let (sql, args) = statement(
        Query::update()
            .table(("private", "handover_workspace"))
            .value(
                "contact_id",
                Expr::val(replacement.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            )
            .value("version", Expr::col(("v", "successor")))
            .from(TableRef::SubQuery(Box::new(input), "v".into_iden()))
            .and_where(Expr::col("contact_id").eq(uuid(source)))
            .and_where(Expr::col("version").equals(("v", "previous"))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

type ConflictRows<'a> = std::pin::Pin<
    Box<dyn futures_core::Stream<Item = sqlx::Result<(String, String, String)>> + Send + 'a>,
>;
pub(super) fn conflicts<'a>(
    db: &'a mut PgConnection,
    source: &str,
    replacement: Option<&str>,
) -> ConflictRows<'a> {
    let names = Func::cust("pg_catalog.jsonb_path_query_array")
        .arg(Expr::col("scope"))
        .arg(
            Expr::val("strict $[*].table")
                .cast_as("text")
                .cast_as("jsonpath"),
        );
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr(Expr::col("target_id").cast_as("text"))
            .expr(Expr::from(names).cast_as("text"))
            .from(("private", "deletion_operations"))
            .and_where(
                Expr::col("status").ne("completed").or(Expr::col("kind")
                    .eq("organisation_contact")
                    .and(
                        Expr::col("target_id").is_in([
                            uuid(source),
                            Expr::val(replacement.map(str::to_owned))
                                .cast_as("text")
                                .cast_as("uuid"),
                        ]),
                    )),
            ),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
