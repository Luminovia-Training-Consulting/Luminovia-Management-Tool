use super::{LIMIT, PgConnection, Result, bounded};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, IntoIden, JoinType, LockType, Order, Query, TableRef};
use sqlx::postgres::PgRow;
fn decimal(value: &str) -> Expr {
    Expr::val(value).cast_as("text").cast_as("numeric")
}

pub(super) async fn version(db: &mut PgConnection) -> sqlx::Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "price_defaults"))
            .and_where(Expr::col("singleton"))
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) struct Policy {
    pub regular: String,
    pub senior: String,
    pub version: i32,
    pub platform: String,
}
impl Policy {
    pub(super) async fn write(&self, db: &mut PgConnection, existing: bool) -> sqlx::Result<u64> {
        let table = ("private", "price_defaults");
        let columns = [
            "regular_percent",
            "senior_percent",
            "version",
            "updated_at",
            "updated_by",
        ];
        let values = [
            decimal(&self.regular),
            decimal(&self.senior),
            Expr::val(self.version),
            Expr::val(jiff::Timestamp::now().to_string())
                .cast_as("text")
                .cast_as("timestamptz"),
            crate::invoice_repository::builder::auth_uid(),
        ];
        let (sql, args) = if existing {
            let mut q = Query::update();
            q.table(table);
            for (c, v) in columns.into_iter().zip(values) {
                q.value(c, v);
            }
            statement(q.and_where(Expr::col("singleton")))
        } else {
            statement(
                Query::insert()
                    .into_table(table)
                    .columns(columns.into_iter().chain(["singleton"]))
                    .values_panic(values.into_iter().chain([Expr::val(true)])),
            )
        };
        Ok(sqlx::query_with(sql, args)
            .execute(db)
            .await?
            .rows_affected())
    }
    pub(super) async fn offers(
        &self,
        db: &mut PgConnection,
        ids: &[String],
        rates: Vec<String>,
        totals: Vec<String>,
        margins: Vec<String>,
    ) -> Result<u64> {
        let unpack = |values: Vec<String>| {
            Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(values).cast_as("text[]")))
        };
        let rows = Query::select()
            .expr_as(unpack(ids.to_vec()).cast_as("uuid"), "target")
            .expr_as(unpack(rates).cast_as("numeric"), "rate")
            .expr_as(unpack(totals).cast_as("numeric"), "total")
            .expr_as(unpack(margins).cast_as("numeric"), "margin")
            .take();
        let (sql, args) = statement(
            Query::update()
                .table(("private", "price_unclaimed_offers"))
                .value("regular_percent", decimal(&self.regular))
                .value("senior_percent", decimal(&self.senior))
                .value("policy_version", self.version)
                .value("platform_percent", decimal(&self.platform))
                .value("lecturer_net_amount", Expr::col(("x", "rate")))
                .value("lecturer_net_total_amount", Expr::col(("x", "total")))
                .value("platform_total_amount", Expr::col(("x", "margin")))
                .from(TableRef::SubQuery(Box::new(rows), "x".into_iden()))
                .and_where(Expr::col("job_id").equals(("x", "target")))
                .and_where(Expr::col("policy_version").is_null()),
        );
        Ok(sqlx::query_with(sql, args)
            .execute(db)
            .await?
            .rows_affected())
    }
}

pub(super) async fn unclaimed(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .exprs(
                ["job_id", "gross_amount", "gross_total_amount"]
                    .map(|field| Expr::col(("o", field)).cast_as("text")),
            )
            .column(("j", "terms_version"))
            .from_as(("private", "price_unclaimed_jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "price_unclaimed_offers"),
                "o",
                Expr::col(("j", "id")).equals(("o", "job_id")),
            )
            .and_where(Expr::col(("o", "policy_version")).is_null())
            .order_by(("j", "id"), Order::Asc)
            .limit(LIMIT as u64)
            .lock_with_tables(LockType::Update, ["j", "o"]),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
