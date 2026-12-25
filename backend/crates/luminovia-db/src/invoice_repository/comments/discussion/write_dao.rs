//! Comment inserts and revision history use the actor of the authenticated transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

fn target(id: Option<&str>) -> Expr {
    Expr::val(id.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}

pub(super) async fn add(
    db: &mut PgConnection,
    job: Option<&str>,
    template: Option<&str>,
    request: &str,
    body: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "comment_add_row"))
            .columns(["job_id", "template_id", "author_id", "request_id", "body"])
            .values_panic([
                target(job),
                target(template),
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(body.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn edit_revision(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    previous: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "comment_edit_revision"))
            .columns([
                "comment_id",
                "version",
                "actor_id",
                "previous_body",
                "action",
            ])
            .values_panic([
                uuid(id),
                Expr::val(version),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(previous.to_owned()),
                Expr::Constant("edit".into()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
