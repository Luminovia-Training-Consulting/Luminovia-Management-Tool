use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;
pub(super) async fn icon(
    db: &mut PgConnection,
    variant: &str,
    version: Option<i32>,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    let field = match variant {
        "icon_192" => "icon_192",
        "icon_512" => "icon_512",
        "maskable_512" => "maskable_512",
        _ => return Ok(None),
    };
    let mut q = Query::select();
    q.column(field).from(("private", "pwa_icons"));
    if let Some(v) = version {
        q.and_where(Expr::col("version").eq(v));
    }
    let (sql, args) = statement(&q);
    Ok(sqlx::query_scalar_with::<_, Option<Vec<u8>>, _>(sql, args)
        .fetch_optional(db)
        .await?
        .flatten())
}
