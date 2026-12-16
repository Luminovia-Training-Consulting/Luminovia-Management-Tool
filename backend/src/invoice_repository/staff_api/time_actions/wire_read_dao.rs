use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Order, Query};
use sqlx::PgConnection;

pub(super) async fn scope(
    db: &mut PgConnection,
) -> Result<Option<(String, bool, bool)>, sqlx::Error> {
    let roles = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in([
            Expr::Constant("lecturer".into()),
            Expr::Constant("senior_lecturer".into()),
        ]))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("review")
            .expr(Expr::exists(roles))
            .from(("private", "staff_time_actor")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) fn history(
    db: &mut PgConnection,
) -> futures_core::stream::BoxStream<'_, Result<sqlx::postgres::PgRow, sqlx::Error>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("timesheet_id"))
            .expr(text("actor_id"))
            .column("action")
            .expr(text("before_state"))
            .expr(text("after_state"))
            .expr(text("created_at"))
            .from(("private", "staff_time_history"))
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn event(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    before: Option<String>,
    after: String,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "staff_clock_events"))
            .columns([
                "timesheet_id",
                "actor_id",
                "action",
                "before_state",
                "after_state",
            ])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::val(action.to_owned()),
                Expr::val(before).cast_as("text").cast_as("jsonb"),
                Expr::val(after).cast_as("text").cast_as("jsonb"),
            ]),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn notice(
    db: &mut PgConnection,
    owner: &str,
    key: &str,
    now: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "staff_clock_notice"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([
                uuid(owner),
                Expr::Constant("timesheet_reviewed".into()),
                uuid(key),
            ])
            .on_conflict(
                OnConflict::columns(["user_id", "kind", "resource_id"])
                    .value("read_at", Expr::Constant(Option::<String>::None.into()))
                    .value(
                        "created_at",
                        Expr::val(now.to_owned())
                            .cast_as("text")
                            .cast_as("timestamptz"),
                    )
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
