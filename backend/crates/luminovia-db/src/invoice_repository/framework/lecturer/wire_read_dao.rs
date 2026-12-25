use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn candidate(
    db: &mut PgConnection,
    owner: &str,
    version: &str,
) -> Result<Option<(String, String, String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("owner_id"))
            .expr(text("document_id"))
            .expr(text("version_id"))
            .columns(["original_name", "sha256"])
            .from(("private", "contract_candidates"))
            .and_where(Expr::col("owner_id").eq(uuid(owner)))
            .and_where(Expr::col("version_id").eq(uuid(version))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn parent(db: &mut PgConnection, id: &str, user: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "contract_versions"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("document_version_id").is_not_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn version(db: &mut PgConnection, user: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("version").cast_as("int"))
            .from(("private", "contract_versions"))
            .and_where(Expr::col("user_id").eq(uuid(user))),
    );
    super::super::super::ordered_rows::number(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn sha(
    db: &mut PgConnection,
    document: &str,
    user: &str,
) -> Result<Option<String>> {
    let exists = Query::select()
        .expr(Expr::col("id"))
        .from(("private", "contract_accounts"))
        .and_where(
            Expr::col(("contract_accounts", "id")).equals(("contract_candidates", "owner_id")),
        )
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("sha256")
            .from(("private", "contract_candidates"))
            .and_where(Expr::col("version_id").eq(uuid(document)))
            .and_where(Expr::col("owner_id").eq(uuid(user)))
            .and_where(Expr::exists(exists)),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn prior(
    db: &mut PgConnection,
    client: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("user_id"), "user_id")
            .expr_as(text("document_version_id"), "document_version_id")
            .column("title")
            .expr_as(text("effective_from"), "effective_from")
            .expr_as(text("expires_at"), "expires_at")
            .column("kind")
            .expr_as(text("parent_contract_id"), "parent_contract_id")
            .from(("private", "contract_versions"))
            .and_where(
                Expr::col("registered_by").eq(crate::invoice_repository::builder::auth_uid()),
            )
            .and_where(Expr::col("client_id").eq(uuid(client))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
