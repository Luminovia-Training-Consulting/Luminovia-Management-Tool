use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn price_authority(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                ("a", "gross"),
                ("a", "priced"),
                ("a", "pricing"),
                ("a", "company_internal"),
                ("plan_cat_actor", "courses"),
            ])
            .from_as(("private", "plan_price_authority"), "a")
            .cross_join(("private", "plan_cat_actor"))
            .and_where(Expr::col(("a", "id")).eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn preferences(
    db: &mut PgConnection,
    ui: bool,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "plan_preferences_profile"))
            .lock(if ui {
                LockType::Update
            } else {
                LockType::Share
            }),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn operations(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "plan_ops_actor"))
            .and_where(Expr::col("jobs").eq(true)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn settings_actor(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("a", "id")).cast_as("text"))
            .from_as(("private", "reader_identity"), "a")
            .cross_join(("private", "reader_installation"))
            .and_where(Expr::col(("a", "operational")).eq(true))
            .and_where(Expr::col(("reader_installation", "edition")).eq("internal")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn retention(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "messaging_retention"))
            .and_where(Expr::col("administrator").eq(true)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn topic(
    db: &mut PgConnection,
    key: Option<&str>,
) -> Result<Option<PgRow>, sqlx::Error> {
    let Some(key) = key else { return Ok(None) };
    let permission = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("taxonomy.manage"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .columns([
                "label_de",
                "label_en",
                "aliases",
                "description_de",
                "description_en",
                "version",
            ])
            .expr_as(text("kind"), "kind")
            .expr_as(text("parent_id"), "parent_id")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .from(("private", "knowledge_topics"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::exists(permission)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
