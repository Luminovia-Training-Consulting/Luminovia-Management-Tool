use super::*;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};

fn now() -> Expr {
    Func::cust("pg_catalog.clock_timestamp").into()
}
fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}

pub(super) async fn request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(&operation(request));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

fn operation(request: &str) -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("status"), "status")
        .column("kind")
        .expr_as(text("target_id"), "target_id")
        .expr_as(text("plan_id"), "plan_id")
        .column("authority")
        .expr_as(text("authorization_context"), "authorization_context")
        .column("applied")
        .expr_as(text("organisation_id"), "organisation_id")
        .expr_as(text("scope"), "scope")
        .from(("private", "deletion_operations"))
        .and_where(Expr::col("actor_id").eq(actor()))
        .and_where(Expr::col("request_id").eq(uuid(request)))
        .take()
}
pub(super) async fn replay(
    db: &mut PgConnection,
    request: &str,
    op: &str,
    kind: &str,
    target: &str,
) -> Result<sqlx::postgres::PgRow> {
    let (sql, args) = statement(
        operation(request)
            .and_where(Expr::col("id").eq(uuid(op)))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("target_id").eq(uuid(target))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
fn existing_operation() -> sea_query::SelectStatement {
    let mut existing_operation = Query::select();
    existing_operation
        .expr(Expr::Constant(1.into()))
        .from(("private", "deletion_operations"))
        .and_where(Expr::col(("deletion_operations", "plan_id")).equals(("deletion_plans", "id")));
    existing_operation
}
pub(super) async fn plan(
    db: &mut PgConnection,
    plan: &str,
) -> Result<Option<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr_as(text("target_id"), "target_id")
            .expr_as(text("snapshot"), "snapshot")
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("id").eq(uuid(plan)))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("expires_at").gt(now()))
            .and_where(Expr::exists(existing_operation()).not())
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) fn internal() -> sea_query::SelectStatement {
    Query::select()
        .column("singleton")
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(text("edition").eq("internal"))
        .take()
}

pub(super) async fn installed(db: &mut PgConnection, installation: &str) -> Result<bool> {
    let (sql, args) =
        statement(internal().and_where(Expr::col("installation_id").eq(uuid(installation))));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn active_manager(db: &mut PgConnection, id: &str) -> Result<()> {
    let roles = Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").eq(actor()))
        .and_where(text("role").is_in(["owner", "admin", "management"]))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("public", "profiles"))
            .and_where(Expr::col("active"))
            .and_where(Expr::col("id").eq(actor()))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::exists(internal()))
            .and_where(Expr::exists(roles)),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn prior(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(Vec<u8>, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("request_digest")
            .expr(text("operation_receipts"))
            .from(("private", "deletion_plan_receipts"))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn snapshot(
    db: &mut PgConnection,
    plan: &str,
    kind: &str,
    target: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("snapshot"))
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("id").eq(uuid(plan)))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("target_id").eq(uuid(target))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn pending_account(db: &mut PgConnection, plan: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("id").eq(uuid(plan)))
            .and_where(Expr::col("kind").eq("account"))
            .and_where(Expr::exists(existing_operation()).not()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn create(
    db: &mut PgConnection,
    kind: &str,
    target: &str,
    snapshot: String,
) -> Result<(String, String)> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "deletion_plans"))
            .columns(["actor_id", "kind", "target_id", "snapshot"])
            .values_panic([
                actor(),
                Expr::val(kind.to_owned()),
                uuid(target),
                Expr::val(snapshot).cast_as("text").cast_as("jsonb"),
            ])
            .returning(Query::returning().exprs([text("id"), text("expires_at")])),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_one(db).await?)
}
