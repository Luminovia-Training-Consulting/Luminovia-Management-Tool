use crate::invoice_repository::{MAX_PAYMENTS, builder::statement};
use sea_query::Query;
use sqlx::{Postgres, query::Query as Bound};
pub(super) fn versions() -> Bound<'static, Postgres, sea_query_sqlx::SqlxValues> {
    let (sql, args) = statement(
        Query::select()
            .columns(["content", "completion_policy"])
            .from(("private", "learning_pin_versions"))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    sqlx::query_with(sql, args)
}
