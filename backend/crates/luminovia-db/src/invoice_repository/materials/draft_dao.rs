use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn insert(
    db: &mut PgConnection,
    run: &str,
    published: i32,
    content: &str,
) -> Result<(), sqlx::Error> {
    let (sql, values) = crate::invoice_repository::builder::statement(
        Query::insert()
            .into_table(("private", "materials_edit_draft"))
            .columns([
                "course_run_id",
                "base_version",
                "version",
                "content",
                "updated_by",
            ])
            .values([
                crate::invoice_repository::builder::uuid(run),
                Expr::val(published),
                Expr::val(1_i32),
                Expr::val(content.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
                crate::invoice_repository::builder::auth_uid(),
            ])
            .map_err(|_| sqlx::Error::Protocol("invalid draft column count".into()))?,
    );
    sqlx::query_with(sql, values).execute(db).await?;
    Ok(())
}
pub(super) async fn update(
    db: &mut PgConnection,
    published: i32,
    next: i32,
    content: &str,
    prior: i32,
    at: &str,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = crate::invoice_repository::builder::statement(
        Query::update()
            .table(("private", "materials_edit_draft"))
            .value("base_version", published)
            .value("version", next)
            .value(
                "content",
                Expr::val(content.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            )
            .value("updated_by", crate::invoice_repository::builder::auth_uid())
            .value(
                "updated_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("version").eq(prior))
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn delete(db: &mut PgConnection, prior: i32) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = crate::invoice_repository::builder::statement(
        Query::delete()
            .from_table(("private", "materials_edit_draft"))
            .and_where(Expr::col("version").eq(prior))
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
