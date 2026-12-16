use crate::invoice_repository::builder;
use sea_query::{Condition, Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

pub(super) async fn teachers(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr(builder::text("id"))
            .column("display_name")
            .from(("private", "exchange_teachers"))
            .and_where(Expr::col("display_name").is_not_null())
            .limit(limit as u64),
    );
    sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_all(db)
        .await
}

pub(super) async fn assigned(
    db: &mut PgConnection,
    jobs: Vec<&str>,
    runs: Vec<&str>,
    account: Option<&str>,
    name: &str,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .column("id")
            .from(("private", "plan_cat_assigned"))
            .cond_where(
                Condition::all()
                    .add(
                        Condition::any()
                            .add(builder::uuid_set("id", &jobs))
                            .add(builder::uuid_set("course_run_id", &runs)),
                    )
                    .add(
                        Condition::any()
                            .add(
                                Expr::col("lecturer_id").eq(Expr::val(account.map(str::to_owned))
                                    .cast_as("text")
                                    .cast_as("uuid")),
                            )
                            .add(
                                Condition::all()
                                    .add(
                                        Expr::val(account.map(str::to_owned))
                                            .cast_as("text")
                                            .is_null(),
                                    )
                                    .add(
                                        Expr::from(
                                            Func::cust("pg_catalog.btrim")
                                                .arg(Expr::col("display_name")),
                                        )
                                        .eq(name),
                                    ),
                            ),
                    ),
            )
            .limit(1),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) fn request_sessions(
    ids: Vec<String>,
) -> (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues) {
    builder::statement(
        Query::select()
            .expr(builder::text("id"))
            .expr(builder::text("sessions"))
            .from(("private", "exchange_requests"))
            .and_where(builder::uuid_set("id", &ids))
            .order_by("id", sea_query::Order::Asc),
    )
}
