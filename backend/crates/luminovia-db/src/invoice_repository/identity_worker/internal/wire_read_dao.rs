//! Scoped identity reads and simple writes on the caller's transaction.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::postgres::PgRow;

fn reserved(
    table: &'static str,
    columns: &[&'static str],
    lock: LockType,
) -> sea_query::SelectStatement {
    let mut q = Query::select();
    for &column in columns {
        if matches!(
            column,
            "actor_id" | "organisation_id" | "participant_organisation_id" | "participant_class_id"
        ) {
            q.expr_as(text(column), column);
        } else {
            q.column(column);
        }
    }
    q.from(("private", table))
        .and_where(Expr::col("status").eq(Expr::Constant("reserved".into())))
        .lock(lock);
    q
}

pub(super) async fn creation(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&reserved(
        "identity_creation",
        &[
            "actor_id",
            "email",
            "display_name",
            "requested_role",
            "organisation_id",
            "participant_organisation_id",
            "participant_class_id",
        ],
        LockType::Update,
    ));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn invitation(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&reserved(
        "identity_invitation",
        &[
            "actor_id",
            "email",
            "requested_role",
            "display_name",
            "organisation_id",
        ],
        LockType::Update,
    ));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn dispatch(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("organisation_id"), "organisation_id")
            .expr_as(text("invitation_id"), "invitation_id")
            .from(("private", "identity_dispatch"))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
            .and_where(Expr::col("invitation_id").is_not_null())
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn participant_invitation(
    db: &mut PgConnection,
    org: &str,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["email", "display_name"])
            .expr_as(text("idempotency_key"), "idempotency_key")
            .from(("private", "identity_invitation"))
            .and_where(Expr::col("status").eq(Expr::Constant("reserved".into())))
            .and_where(Expr::col("requested_role").eq(Expr::Constant("participant".into())))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn created(db: &mut PgConnection, user: &str) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "identity_creation"))
            .value("status", Expr::Constant("created".into()))
            .value("auth_user_id", uuid(user))
            .and_where(Expr::col("status").eq(Expr::Constant("reserved".into()))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
