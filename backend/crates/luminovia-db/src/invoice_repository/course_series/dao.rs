//! Series reads and locks. All locks use stable ID order across a revision.
use super::LIMIT;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};
type Rows<'a> = BoxStream<'a, Result<PgRow, Error>>;

fn fields(source: &'static str, columns: &[&'static str]) -> SelectStatement {
    let mut q = Query::select();
    q.from(("private", source));
    for &name in columns {
        q.expr_as(text(name), name);
    }
    q
}

pub(super) async fn receipt(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        fields(
            "calendar_receipt",
            &["actor_id", "request_id", "organisation_id", "patterns"],
        )
        .column("time_zone")
        .expr_as(Expr::col("run_ids").cast_as("text[]"), "run_ids")
        .expr_as(
            crate::invoice_repository::builder::auth_uid().cast_as("text"),
            "caller",
        ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock_revision(
    db: &mut PgConnection,
    owner: &str,
    request: &str,
    ids: &[String],
) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("request_id")
            .from(("private", "calendar_change"))
            .and_where(Expr::col("actor_id").eq(uuid(owner)))
            .and_where(Expr::col("request_id").eq(uuid(request)))
            .lock_exclusive(),
    );
    if sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(false);
    }
    let templates = Query::select()
        .column("template_id")
        .from(("private", "calendar_lock_runs"))
        .and_where(uuid_set("id", ids))
        .take();
    for (view, selection, shared) in [
        ("calendar_lock_runs", uuid_set("id", ids), false),
        (
            "calendar_templates",
            Expr::col("id").in_subquery(templates),
            true,
        ),
        ("calendar_lock_slots", uuid_set("course_run_id", ids), false),
    ] {
        let mut q = Query::select();
        q.column("id")
            .from(("private", view))
            .and_where(selection)
            .order_by("id", Order::Asc);
        if shared {
            q.lock_shared();
        } else {
            q.lock_exclusive();
        }
        let (sql, args) = statement(&q);
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    Ok(true)
}
pub(super) async fn details(
    db: &mut PgConnection,
    ids: &[String],
    org: &str,
    zone: &str,
) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(
        fields("calendar_details", &["id", "class_id", "defaults"])
            .columns([
                "published",
                "archived",
                "allocated",
                "enrolled",
                "owned",
                "delivery_type",
                "venue",
            ])
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(Expr::col("time_zone").eq(zone.to_owned()))
            .limit(LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) fn history<'a>(db: &'a mut PgConnection, ids: &[String]) -> Rows<'a> {
    let keys = ["course_run_id", "starts_at", "ends_at", "id"];
    let mut q = fields("calendar_history", &keys);
    q.column("linked").and_where(uuid_set("course_run_id", ids));
    for key in keys {
        q.order_by(("calendar_history", key), Order::Asc);
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) fn recorded<'a>(
    db: &'a mut PgConnection,
    replaced: &[String],
    first: String,
    last: String,
) -> Rows<'a> {
    let time = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (sql, args) = statement(
        fields(
            "calendar_recorded",
            &["class_id", "defaults", "config", "starts_at", "ends_at"],
        )
        .columns(["delivery_type", "venue"])
        .and_where(uuid_set("id", replaced).not())
        .and_where(Expr::col("starts_at").lt(time(last)))
        .and_where(Expr::col("ends_at").gt(time(first)))
        .limit(LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn offer(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        fields(
            "copy_offers",
            &[
                "gross_amount",
                "gross_total_amount",
                "platform_percent",
                "components",
                "platform_share_per_teaching_day",
            ],
        )
        .columns([
            "title",
            "currency",
            "rate_unit",
            "capacity",
            "requires_contract",
            "teaching_languages",
            "document_evidence_required",
        ])
        .expr_as(
            Expr::col("qualification_topics").cast_as("text[]"),
            "qualification_topics",
        )
        .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn materials(db: &mut PgConnection, source: &str) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "resource")
            .expr_as(text("deleted_at"), "deleted")
            .columns([
                "manager",
                "teacher",
                "mine",
                "owned",
                "unfenced",
                "valid_hash",
                "scanned",
                "edition",
                "category",
                "status",
            ])
            .from(("private", "learning_file_visible"))
            .and_where(Expr::col("run_id").eq(uuid(source)))
            .and_where(Expr::col("category").eq(Expr::Constant("material".into())))
            .order_by("id", Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
