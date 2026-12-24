use super::{PgConnection, ReadError};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
pub(super) async fn create(
    db: &mut PgConnection,
    job: &str,
    owner: Option<String>,
) -> Result<String, ReadError> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "course_room_insert"))
            .columns(["job_id", "owner_id"])
            .values_panic([uuid(job), Expr::val(owner).cast_as("text").cast_as("uuid")])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
