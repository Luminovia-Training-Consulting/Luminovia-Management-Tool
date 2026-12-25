use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Order, Query};
use sqlx::postgres::PgRow;
type Rows<'a> =
    std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<PgRow>> + Send + 'a>>;
pub(super) fn revisions(db: &mut PgConnection, staff: bool) -> Rows<'_> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(text("content"), "content")
            .expr_as(text("published_at"), "published_at")
            .from(("private", "materials_revisions"))
            .order_by("version", Order::Desc)
            .limit(if staff { super::LIMIT as u64 } else { 1 }),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn access(db: &mut PgConnection) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                crate::invoice_repository::builder::auth_uid().cast_as("text"),
                "actor",
            )
            .columns([
                "edition", "staff", "manager", "learner", "premium", "writable",
            ])
            .from(("private", "materials_course")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn resume(
    db: &mut PgConnection,
    key: &str,
    item: String,
) -> Result<Option<(i32, String, i64)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("revision").cast_as("int"))
            .expr(text("cmi"))
            .expr(Expr::col("total_elapsed_cs").cast_as("bigint"))
            .from(("private", "materials_resume"))
            .and_where(Expr::col("version_id").eq(uuid(key)))
            .and_where(Expr::col("item_id").eq(item)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn lock(
    db: &mut PgConnection,
    key: &str,
    item: &str,
) -> Result<Option<(i32, String, i64, i64)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("revision").cast_as("int"))
            .expr(text("session_id"))
            .expr(Expr::col("session_elapsed_cs").cast_as("bigint"))
            .expr(Expr::col("total_elapsed_cs").cast_as("bigint"))
            .from(("private", "materials_do_runtime"))
            .and_where(Expr::col("version_id").eq(uuid(key)))
            .and_where(Expr::col("item_id").eq(item.to_owned()))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) struct Snapshot<'a> {
    pub revision: i32,
    pub cmi: String,
    pub session: &'a str,
    pub time: i64,
    pub total: i64,
}
pub(super) async fn save(
    db: &mut PgConnection,
    key: &str,
    item: &str,
    s: Snapshot<'_>,
    create: bool,
) -> Result<()> {
    let cmi = Expr::val(s.cmi).cast_as("text").cast_as("jsonb");
    let (sql, args) = if create {
        statement(
            Query::insert()
                .into_table(("private", "materials_do_runtime"))
                .columns([
                    "version_id",
                    "user_id",
                    "item_id",
                    "revision",
                    "cmi",
                    "session_id",
                    "session_elapsed_cs",
                    "total_elapsed_cs",
                ])
                .values_panic([
                    uuid(key),
                    crate::invoice_repository::builder::auth_uid(),
                    Expr::val(item.to_owned()),
                    s.revision.into(),
                    cmi,
                    uuid(s.session),
                    s.time.into(),
                    s.total.into(),
                ]),
        )
    } else {
        statement(
            Query::update()
                .table(("private", "materials_do_runtime"))
                .value("revision", s.revision)
                .value("cmi", cmi)
                .value("session_id", uuid(s.session))
                .value("session_elapsed_cs", s.time)
                .value("total_elapsed_cs", s.total)
                .and_where(Expr::col("version_id").eq(uuid(key)))
                .and_where(Expr::col("item_id").eq(item.to_owned())),
        )
    };
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn complete(db: &mut PgConnection, key: &str, item: String) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "materials_do_completed"))
            .columns(["version_id", "user_id", "item_id"])
            .values_panic([
                uuid(key),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(item),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
