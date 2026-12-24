use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn insert(
    db: &mut PgConnection,
    run: &str,
    teacher: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "import_staffing"))
            .columns(["transaction_id", "course_run_id", "lecturer_id"])
            .values_panic([
                Expr::from(sea_query::Func::cust("pg_current_xact_id")),
                uuid(run),
                uuid(teacher),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn delete(
    db: &mut PgConnection,
    run: &str,
    teacher: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "import_staffing"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(Expr::col("lecturer_id").eq(uuid(teacher))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
