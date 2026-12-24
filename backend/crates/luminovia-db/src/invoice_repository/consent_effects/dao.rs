use super::{PgConnection, Result, Source};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

type Choice = (String, String, Option<String>, Option<String>);
pub(super) async fn choices(db: &mut PgConnection, source: Source) -> Result<Vec<Choice>> {
    // Keep this a closed set. Each view also validates the origin and targets
    // inside the database before exposing the preference for that event.
    let view = match source {
        Source::Native => "enqueue_choices_native",
        Source::Reminders => "enqueue_choices_reminders",
        Source::Orders => "enqueue_choices_orders",
        Source::Publication => "enqueue_choices_publication",
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("kind")
            .expr(text("email_choice"))
            .expr(text("push_choice"))
            .from(("private", view)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
