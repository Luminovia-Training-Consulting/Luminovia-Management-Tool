use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn confirmed_actor(
    db: &mut PgConnection,
    actor: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "identity_users"))
            .and_where(Expr::col("id").eq(uuid(actor)))
            .and_where(Expr::col("email_confirmed_at").is_not_null())
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn reserved_invitation(
    db: &mut PgConnection,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("email")
            .from(("private", "identity_academy"))
            .and_where(Expr::col("mode").eq(Expr::Constant("invite".into())))
            .and_where(Expr::col("status").eq(Expr::Constant("reserved".into())))
            .and_where(Expr::col("user_id").is_null())
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn email_exists(db: &mut PgConnection, email: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "identity_users"))
            .and_where(
                Expr::from(Func::lower(Expr::col("email")))
                    .eq(email.to_owned()),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn cleanup(db: &mut PgConnection, id: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "identity_academy"))
            .value("status", Expr::Constant("cleanup".into()))
            .value("user_id", uuid(id)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
