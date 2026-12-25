use super::policy::Payment;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};
fn decimal(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("numeric")
}
fn field(alias: &'static str, key: &'static str) -> Expr {
    Expr::col((alias, key)).cast_as("text")
}

pub(super) async fn access(db: &mut PgConnection) -> sqlx::Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "edition",
                "gross",
                "configured",
                "member",
                "roles",
                "organisations",
                "price_own",
            ])
            .exprs(["regular_percent", "senior_percent"].map(text))
            .column(("p", "version"))
            .from_as(("private", "pricing_capabilities"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "pricing_policy"),
                "p",
                Expr::Constant(true.into()),
            ),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

pub(super) async fn teacher(db: &mut PgConnection, id: &str) -> sqlx::Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([("t", "mode"), ("t", "version"), ("t", "currency")])
            .exprs([field("t", "daily_rate"), field("t", "percent")])
            .column(("t", "senior"))
            .exprs([field("p", "senior_percent"), field("p", "regular_percent")])
            .from_as(("private", "pricing_teachers"), "t")
            .join_as(
                JoinType::LeftJoin,
                ("private", "pricing_policy"),
                "p",
                Expr::Constant(true.into()),
            )
            .and_where(Expr::col(("t", "id")).eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn offer(db: &mut PgConnection, id: &str) -> sqlx::Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["gross", "pricing_mode", "policy_version"])
            .exprs(
                [
                    "regular_percent",
                    "senior_percent",
                    "platform_percent_override",
                    "platform_share_fixed_total",
                ]
                .map(text),
            )
            .expr_as(text("platform_share_per_teaching_day"), "daily")
            .expr_as(text("gross_amount"), "offer_rate")
            .expr_as(text("gross_total_amount"), "offer_total")
            .columns(["company_internal", "time_zone", "rate_unit"])
            .expr_as(field("v", "id"), "visible_id")
            .expr_as(Expr::col(("a", "allowed")), "admin_allowed")
            .from_as(("private", "pricing_admin"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "pricing_visible_policy"),
                "v",
                Expr::col(("v", "id")).eq(uuid(id)),
            ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn store(
    db: &mut PgConnection,
    p: &Payment,
    version: i32,
    next: i32,
    custom: bool,
) -> sqlx::Result<u64> {
    let table = ("private", "price_teacher");
    let columns = [
        "mode",
        "percent",
        "daily_rate",
        "currency",
        "version",
        "updated_by",
    ];
    let values = [
        Expr::val(p.p_mode.as_str()),
        decimal(p.p_percent.to_string()),
        decimal(p.p_daily_rate.to_string()),
        Expr::val(p.p_currency.as_str()),
        Expr::val(next),
        crate::invoice_repository::builder::auth_uid(),
    ];
    let (sql, args) = if custom {
        let mut q = Query::update();
        q.table(table);
        for (col, value) in columns.into_iter().zip(values) {
            q.value(col, value);
        }
        statement(
            q.value(
                "updated_at",
                Expr::val(jiff::Timestamp::now().to_string())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(uuid(&p.p_user_id)))
            .and_where(Expr::col("version").eq(version)),
        )
    } else {
        statement(
            Query::insert()
                .into_table(table)
                .columns(std::iter::once("user_id").chain(columns))
                .values_panic(std::iter::once(uuid(&p.p_user_id)).chain(values)),
        )
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
