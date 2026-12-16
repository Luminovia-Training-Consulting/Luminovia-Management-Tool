use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn approval(
    db: &mut PgConnection,
    key: &str,
    person: &str,
    token: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("job_id")
            .from(("private", "block_assign_approvals"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn reserved(
    db: &mut PgConnection,
    key: &str,
    person: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("job_id")
            .from(("private", "block_answers"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("response").eq(Expr::Constant("reserved".into()))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn remove_approval(
    db: &mut PgConnection,
    key: &str,
    person: &str,
    token: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "block_assign_approvals"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("request_id").eq(uuid(token)))
            .and_where(Expr::col("approved_by").eq(Func::cust("auth.uid"))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn respond(
    db: &mut PgConnection,
    job: &str,
    desired: &str,
    at: String,
) -> Result<bool, sqlx::Error> {
    use sea_query::OnConflict;
    let table = "block_respond_answers";
    // The incoming choice is required. A NULL prior choice also needs updating.
    let old = Expr::col((table, "response"));
    let changed = old
        .clone()
        .is_null()
        .or(old.not_equals(("excluded", "response")));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns(["job_id", "lecturer_id", "response"])
            .values_panic([uuid(job), Func::cust("auth.uid").into(), Expr::val(desired)])
            .on_conflict(
                OnConflict::columns(["job_id", "lecturer_id"])
                    .update_column("response")
                    .value(
                        "changed_at",
                        Expr::val(at).cast_as("text").cast_as("timestamptz"),
                    )
                    .action_and_where(changed)
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}
