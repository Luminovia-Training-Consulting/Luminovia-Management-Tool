use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn lookup(
    db: &mut PgConnection,
    request_id: &str,
    class_id: &str,
    comment: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .from(("private", "class_write_notes"))
            .and_where(Expr::col("request_id").eq(uuid(request_id)))
            .and_where(Expr::col("class_id").eq(uuid(class_id)))
            .and_where(Expr::col("comment").eq(comment.to_owned())),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn create(
    db: &mut PgConnection,
    class: &str,
    organisation: &str,
    request: &str,
    comment: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "class_write_notes"))
            .columns([
                "class_id",
                "organisation_id",
                "author_id",
                "request_id",
                "comment",
            ])
            .values_panic([
                uuid(class),
                uuid(organisation),
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(comment.to_owned()),
            ])
            .on_conflict(sea_query::OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(crate::invoice_repository::builder::text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
