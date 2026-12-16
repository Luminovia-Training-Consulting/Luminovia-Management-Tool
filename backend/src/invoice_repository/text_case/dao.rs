use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgExpr};
use sqlx::{Error, PgConnection};

// PG 17 renamed daticulocale to datlocale. Read either catalog shape.
pub(super) async fn locale(
    db: &mut PgConnection,
) -> Result<(String, String, Option<String>, Option<String>), Error> {
    let database = Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col("d")));
    let (sql, args) = statement(
        Query::select()
            .expr(text("datlocprovider"))
            .column("datctype")
            .expr(database.clone().cast_json_field("datlocale"))
            .expr(database.cast_json_field("daticulocale"))
            .from_as(("pg_catalog", "pg_database"), "d")
            .and_where(Expr::col("datname").eq(Func::cust("pg_catalog.current_database"))),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
