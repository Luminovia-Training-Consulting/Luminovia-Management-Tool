use super::{PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{Func, Query};

pub(super) async fn pending(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("current_setting")
                .arg("luminovia.order_pending")
                .arg(true),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
