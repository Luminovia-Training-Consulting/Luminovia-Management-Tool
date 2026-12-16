use super::{PgConnection, Result, Terms};
use futures_core::stream::BoxStream;
use luminovia_backend::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};
use sqlx::postgres::PgRow;
type Rows<'a, T> = BoxStream<'a, std::result::Result<T, sqlx::Error>>;

pub(super) async fn licence(db: &mut PgConnection, t: &Terms) -> Result<PgRow> {
    let mut q = Query::select();
    for field in ["starts_at", "expires_at", "grace_until", "terms"] {
        q.expr_as(Expr::col(("l", field)).cast_as("text"), field);
    }
    let (sql, args) = statement(
        q.expr_as(Expr::col(("a", "release_commit")), "access_release")
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "installation_id")).eq(uuid(&t.installation_id)))
            .and_where(Expr::col(("i", "edition")).eq(t.edition.clone())),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn ledger_present(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(
            Expr::from(
                Func::cust("pg_catalog.to_regclass").arg("supabase_migrations.schema_migrations"),
            )
            .is_not_null(),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) fn versions(db: &mut PgConnection) -> Rows<'_, PgRow> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("supabase_migrations", "schema_migrations"))
            .order_by("version", Order::Asc),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) fn sizes(db: &mut PgConnection) -> Rows<'_, i64> {
    let (sql, args) = statement(
        Query::select()
            .column("size_bytes")
            .from(("public", "document_versions")),
    );
    sqlx::query_scalar_with(sql, args).fetch(db)
}
