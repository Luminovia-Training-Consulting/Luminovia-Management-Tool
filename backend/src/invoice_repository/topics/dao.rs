use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, UpdateStatement};
pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(String, bool, bool)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["staff", "manager"])
            .from(("private", "topics_actor")),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn lock_roles(db: &mut PgConnection) -> Result<()> {
    let (s, a) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "topics_write_roles"))
            .order_by("user_id", Order::Asc)
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn room(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, Option<String>, bool)>> {
    let (s, a) = statement(
        Query::select()
            .column("kind")
            .expr(text("owner_id"))
            .column("invitation_only")
            .from(("private", "topics_write_rooms"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn mode(db: &mut PgConnection, key: &str) -> Result<Option<bool>> {
    let (s, a) = statement(
        Query::select()
            .column("invitation_only")
            .from(("private", "topics_rooms"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("kind").eq("topic")),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
async fn changed(db: &mut PgConnection, q: &UpdateStatement) -> Result<bool> {
    let (s, a) = statement(q);
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn set_mode(db: &mut PgConnection, key: &str, enabled: bool) -> Result<bool> {
    changed(
        db,
        Query::update()
            .table(("private", "topics_write_mode"))
            .value("invitation_only", enabled)
            .and_where(Expr::col("id").eq(uuid(key))),
    )
    .await
}
pub(super) async fn eligible(db: &mut PgConnection, room: &str, user: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "messaging_members"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("active"))
            .and_where(Expr::col("general_staff").or(Expr::col("management"))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn transfer(db: &mut PgConnection, key: &str, user: &str) -> Result<bool> {
    changed(
        db,
        Query::update()
            .table(("private", "topics_write_transfer"))
            .value("owner_id", uuid(user))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("owner_id").eq(Func::cust("auth.uid"))),
    )
    .await
}
pub(super) async fn leave(db: &mut PgConnection, room: &str, at: String) -> Result<bool> {
    changed(
        db,
        Query::update()
            .table(("private", "topics_write_leave"))
            .value(
                "removed_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_null()),
    )
    .await
}
