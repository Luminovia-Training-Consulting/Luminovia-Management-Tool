use super::{MAX_PAYMENTS, Source};
use crate::invoice_repository::builder::{statement, uuid};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) fn evidence<'a>(
    db: &'a mut PgConnection,
    source: Source<'_>,
) -> BoxStream<'a, sqlx::Result<PgRow>> {
    let mut q = Query::select();
    q.column("sha256");
    match source {
        Source::Authoring => q.from(("private", "authoring_material")),
        Source::Review(key) => q
            .from(("private", "publication_material"))
            .and_where(Expr::col("id").eq(uuid(key))),
        Source::Scheduled => q
            .column("category")
            .from(("portal_publication", "offer"))
            .and_where(Expr::col("category").is_not_null())
            .and_where(Expr::col("sha256").is_not_null()),
    };
    let (sql, args) = statement(q.limit(MAX_PAYMENTS as u64 + 1));
    sqlx::query_with(sql, args).fetch(db)
}
