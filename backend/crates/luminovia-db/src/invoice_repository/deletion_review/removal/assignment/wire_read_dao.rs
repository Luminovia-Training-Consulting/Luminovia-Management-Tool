use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) async fn lecturer(
    db: &mut PgConnection,
    id: &str,
    job: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("public", "job_claims"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("job_id").eq(uuid(job))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn remaining(
    db: &mut PgConnection,
    job: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("public", "job_claims"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn change_owner(
    db: &mut PgConnection,
    next: Option<&str>,
    room: &str,
    lecturer: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_assignment_owners"))
            .value(
                "owner_id",
                Expr::val(next.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            )
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("owner_id").eq(uuid(lecturer))),
    );
    sqlx::query_with(sql, args).execute(db).await
}
