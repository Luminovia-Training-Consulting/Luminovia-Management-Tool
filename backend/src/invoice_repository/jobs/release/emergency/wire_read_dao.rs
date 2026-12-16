use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Condition, Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .expr_as(Expr::col(("s", "released_at")).is_null(), "active")
            .from_as(("private", "sick_slots"), "s")
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(50001)
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn origin(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.column(("c", "status"));
    for column in ["course_run_id"] {
        q.expr_as(Expr::col(("o", column)).cast_as("text"), column);
    }
    for column in ["time_zone", "rate_unit"] {
        q.column(("o", column));
    }
    for column in [
        "amount",
        "total_amount",
        "gross_amount",
        "gross_total_amount",
    ] {
        q.expr_as(Expr::col(("o", column)).cast_as("text"), column);
    }
    q.column(("o", "pricing_mode"));
    for column in [
        "lecturer_net_amount",
        "lecturer_net_total_amount",
        "regular_percent",
        "platform_percent",
        "ledger",
    ] {
        q.expr_as(Expr::col(("o", column)).cast_as("text"), column);
    }
    for column in ["personal", "billed", "reserved"] {
        q.column(("o", column));
    }
    q.from_as(("private", "emergency_origin"), "o").join_as(
        JoinType::InnerJoin,
        ("private", "release_write_claims"),
        "c",
        Condition::all().add(Expr::col(("c", "id")).equals(("o", "id"))),
    );
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn release_slots(
    db: &mut PgConnection,
    now: String,
    ids: &[String],
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "sick_slots"))
            .value(
                "released_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("released_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn record_day(
    db: &mut PgConnection,
    job: &str,
    claim: &str,
    date: String,
    count: i32,
    gross: String,
) -> Result<(), sqlx::Error> {
    let mut q = Query::insert();
    q.into_table(("private", "sick_days"))
        .columns([
            "job_id",
            "source_claim_id",
            "teaching_date",
            "released_count",
            "released_gross",
        ])
        .values([
            uuid(job),
            uuid(claim),
            Expr::val(date).cast_as("text").cast_as("date"),
            Expr::val(count),
            Expr::val(gross).cast_as("text").cast_as("numeric"),
        ])
        .expect("matching column and value counts");
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
