use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

type Choice = (String, String, Option<String>, Option<String>);
pub(super) async fn choices(db: &mut PgConnection) -> Result<Vec<Choice>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("kind")
            .expr(text("email_choice"))
            .expr(text("push_choice"))
            .from(("private", "enqueue_choices")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
