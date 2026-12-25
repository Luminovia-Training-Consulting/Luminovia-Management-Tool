//! Moderation and report access stays on actor-specific views.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};
pub(super) async fn moderator(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "forum_actor"))
            .and_where(Expr::col("moderator")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn staff(db: &mut PgConnection) -> Result<Option<bool>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("moderator")
            .from(("private", "forum_actor"))
            .and_where(Expr::col("staff")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col("owner_id").eq(crate::invoice_repository::builder::auth_uid()),
                "own",
            )
            .columns(["locked", "archived"])
            .expr_as(text("category_id"), "category_id")
            .column("metadata_version")
            .expr_as(text("accepted_post_id"), "accepted_post_id")
            .from(("private", "forum_lock_thread"))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn thread(db: &mut PgConnection, post: &str) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("thread_id"))
            .from(("private", "forum_entries"))
            .and_where(Expr::col("id").eq(uuid(post)))
            .and_where(Expr::col("deleted_at").is_null()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn report(
    db: &mut PgConnection,
    post: &str,
    reason: &str,
) -> Result<String, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "forum_new_report"))
            .columns(["post_id", "reporter_id", "reason"])
            .values_panic([
                uuid(post),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(reason.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
