//! Access-file scoped database views and locks.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) enum Document {
    Material,
    Exam,
    Scan,
    Request,
}

pub(super) async fn document(
    db: &mut PgConnection,
    view: Document,
) -> Result<Option<PgRow>, sqlx::Error> {
    let table = match view {
        Document::Material => "access_file_material",
        Document::Exam => "access_file_exam",
        Document::Scan => "access_file_scan",
        Document::Request => "access_file_request",
    };
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("document_id"), "document_id")
            .columns(["original_name", "object_path", "mime_type", "sha256"])
            .from(("private", table)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn internal(db: &mut PgConnection) -> Result<Option<bool>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("internal")
            .from(("private", "access_file_keys")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn qualification(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    for column in ["id", "user_id", "version_id", "document_id"] {
        q.expr_as(Expr::col(("e", column)).cast_as("text"), column);
    }
    let (sql, args) = statement(
        q.columns([("e", "original_name"), ("e", "sha256")])
            .expr_as(Expr::col(("e", "created_at")).cast_as("text"), "created_at")
            .from_as(("private", "skill_proofs"), "e")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "skill_choices"),
                "c",
                Expr::col(("e", "user_id"))
                    .equals(("c", "user_id"))
                    .and(Expr::col(("e", "topic_id")).equals(("c", "topic_id"))),
            )
            .and_where(Expr::col(("e", "id")).eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn portfolio(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .columns(["original_name", "mime_type"])
            .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
            .column("sha256")
            .from(("private", "access_file_portfolio")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn chat(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .columns(["original_name", "mime_type"])
            .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
            .column("sha256")
            .column("object_path")
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("organisation_id"), "organisation_id")
            .from(("private", "access_file_chat")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn retained(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .columns(["original_name", "mime_type"])
            .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
            .column("sha256")
            .expr_as(text("run_id"), "run_id")
            .from(("private", "access_file_retained")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock_retained(
    db: &mut PgConnection,
) -> Result<(), crate::invoice_repository::ReadError> {
    for (view, column) in [
        ("access_file_lock_actor", "id"),
        ("access_file_lock_role", "user_id"),
        ("access_file_lock_company", "id"),
        ("access_file_lock_run", "id"),
    ] {
        let (sql, args) = statement(
            Query::select()
                .column(column)
                .from(("private", view))
                .lock_shared(),
        );
        sqlx::query_with(sql, args)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(crate::invoice_repository::ReadError::Denied)?;
    }
    Ok(())
}
pub(super) async fn brand(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "name",
                "short_name",
                "theme_color",
                "release_name",
                "release_short_name",
                "release_color",
            ])
            .from(("private", "access_file_brand")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn completion(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("snapshot"), "snapshot")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("academy_pdf_brand"), "academy_pdf_brand")
            .from(("private", "access_file_completion")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn report(
    db: &mut PgConnection,
) -> Result<Option<(String, String, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .expr_as(text("session_id"), "session_id")
            .from(("private", "access_file_report")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn minutes(
    db: &mut PgConnection,
) -> Result<Vec<(String, Option<i32>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .expr_as(Expr::col("minutes").cast_as("int"), "minutes")
            .from(("private", "access_file_minutes"))
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
