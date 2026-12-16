use super::super::Result;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn access(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["staff", "moderator", "wiki"])
            .from(("private", "knowledge_actor")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn categories(db: &mut PgConnection, kind: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["slug", "label_de", "label_en", "archived"])
            .from(("private", "knowledge_categories"))
            .and_where(Expr::col("kind").eq(kind))
            .order_by("label_de", sea_query::Order::Asc)
            .order_by("id", sea_query::Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
use crate::invoice_repository::builder::{uuid, uuid_set};
use sea_query::Order;
pub(super) async fn topics(
    db: &mut PgConnection,
    archived: bool,
    kind: &str,
    cursor: Option<&(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .columns(["label_de", "label_en", "kind"])
        .expr(text("parent_id"))
        .column("aliases")
        .expr(text("archived_at"))
        .columns(["version", "description_de", "description_en"])
        .from(("private", "knowledge_topics"));
    if !archived {
        q.and_where(Expr::col("archived_at").is_null());
    }
    if !kind.is_empty() {
        q.and_where(Expr::col("kind").eq(kind.to_owned()));
    }
    if let Some((label, id)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("label_de"), Expr::col("id")])
                .gt(Expr::tuple([Expr::val(label.clone()), uuid(id)])),
        );
    }
    let (s, a) = statement(
        q.order_by("label_de", Order::Asc)
            .order_by(("knowledge_topics", "id"), Order::Asc)
            .limit(500),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn related(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<(String, String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("topic_id"))
            .expr(text("id"))
            .column("title")
            .from(("private", "knowledge_courses"))
            .and_where(uuid_set("topic_id", keys))
            .order_by("title", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn editor(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "knowledge_actor"))
            .and_where(Expr::col("editor")),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn tree(db: &mut PgConnection, labels: bool) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("parent_id"))
        .expr_as(Expr::col("archived_at").is_null(), "active")
        .from(("private", "knowledge_write_topics"));
    if labels {
        q.columns(["label_de", "kind"]);
    }
    let (s, a) = statement(q.order_by("id", Order::Asc).limit(50001).lock_exclusive());
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn archived(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<Option<bool>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("archived_at").is_not_null())
            .from(("private", "knowledge_write_topics"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn module(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .columns(["module_key", "teacher"])
            .from(("private", "knowledge_module")),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn qualification(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .column("state")
            .from(("private", "knowledge_write_qualifications"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn activity(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("ends_at"))
            .from(("private", "knowledge_activity"))
            .limit(50001),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn revise(db: &mut PgConnection, state: &str) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "knowledge_write_qualifications"))
            .value("state", state.to_owned())
            .returning(Query::returning().columns(["state"])),
    );
    sqlx::query_with(s, a).fetch_one(db).await?;
    Ok(())
}
pub(super) async fn qualify(
    db: &mut PgConnection,
    org: &str,
    module: &str,
    teacher: &str,
    state: &str,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "knowledge_write_qualifications"))
            .columns(["organisation_id", "module_key", "lecturer_id", "state"])
            .values_panic([
                uuid(org),
                Expr::val(module),
                uuid(teacher),
                Expr::val(state),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}

/// Direct and native writers share one relation lock. SeaQuery does not
/// model PostgreSQL's SHARE ROW EXCLUSIVE mode.
pub(super) async fn lock_taxonomy(db: &mut PgConnection) -> Result<()> {
    sqlx::query("lock table private.taxonomy_change_lock in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}
