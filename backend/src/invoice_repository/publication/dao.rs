use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::{Error, PgConnection};
const KEYS: [&str; 3] = ["user_id", "kind", "resource_id"];
fn at(now: String) -> Expr {
    Expr::val(now).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn publish(
    db: &mut PgConnection,
    users: &[String],
    kind: &str,
    job: &str,
) -> Result<(), Error> {
    let rows = Query::select()
        .expr(
            Func::cust("unnest").arg(
                Expr::val(users.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
        )
        .expr(Expr::val(kind))
        .expr(uuid(job))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "published_notices"))
            .columns(KEYS)
            .select_from(rows)
            .expect("fixed notice fields")
            .on_conflict(OnConflict::columns(KEYS).do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn refresh(
    db: &mut PgConnection,
    users: &[String],
    kind: &str,
    job: &str,
    now: String,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "published_notices"))
            .value("read_at", Expr::Constant(Option::<String>::None.into()))
            .value("created_at", at(now))
            .and_where(uuid_set("user_id", users))
            .and_where(Expr::col("kind").eq(kind))
            .and_where(Expr::col("resource_id").eq(uuid(job)))
            .and_where(Expr::col("created_at").lt(Func::cust("transaction_timestamp"))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(in crate::invoice_repository) async fn readiness(
    db: &mut PgConnection,
    now: String,
) -> Result<(), Error> {
    let rows = Query::select()
        .column("user_id")
        .expr(Expr::Constant("readiness_task".into()))
        .column("id")
        .from(("private", "learning_readiness_recipient"))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "learning_readiness_notice"))
            .columns(KEYS)
            .select_from(rows)
            .expect("fixed notice fields")
            .on_conflict(
                OnConflict::columns(KEYS)
                    .value("read_at", Expr::Constant(Option::<String>::None.into()))
                    .value("created_at", at(now))
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
