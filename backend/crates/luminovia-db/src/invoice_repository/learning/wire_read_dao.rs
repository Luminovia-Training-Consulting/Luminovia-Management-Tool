use super::{MAX_PAYMENTS, PgConnection, ReadError};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) struct WireReadDao<'a>(pub &'a mut PgConnection);

impl WireReadDao<'_> {
    pub async fn clients(&mut self) -> Result<Vec<(String, String, bool)>, ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("id"), "id")
                .columns(["name", "company"])
                .from(("private", "learning_clients"))
                .order_by("name", Order::Asc)
                .order_by("id", Order::Asc)
                .limit(MAX_PAYMENTS as u64 + 1),
        );
        super::bounded(
            sqlx::query_as_with(sql, args)
                .fetch_all(&mut *self.0)
                .await?,
        )
    }

    pub async fn slots(
        &mut self,
        ids: &[String],
        mut visit: impl FnMut(sqlx::postgres::PgRow) -> Result<(), ReadError>,
    ) -> Result<(), ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("course_run_id"), "course_run_id")
                .expr_as(text("starts_at"), "starts_at")
                .expr_as(text("ends_at"), "ends_at")
                .from(("private", "learning_slots"))
                .and_where(uuid_set("course_run_id", ids))
                .limit(MAX_PAYMENTS as u64 + 1),
        );
        super::super::period::visit_limited(self.0, sqlx::query_with(sql, args), &mut visit).await
    }

    pub async fn roster(
        &mut self,
        ids: &[String],
    ) -> Result<Vec<(String, String, String)>, ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("course_run_id"), "course_run_id")
                .expr_as(text("user_id"), "user_id")
                .expr_as(text("status"), "status")
                .from(("private", "learning_roster"))
                .and_where(uuid_set("course_run_id", ids))
                .limit(MAX_PAYMENTS as u64 + 1),
        );
        super::bounded(
            sqlx::query_as_with(sql, args)
                .fetch_all(&mut *self.0)
                .await?,
        )
    }

    pub async fn certificates(&mut self, ids: &[String]) -> Result<Vec<String>, ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("run_id"), "run_id")
                .from(("private", "learning_certificates"))
                .and_where(uuid_set("run_id", ids))
                .limit(MAX_PAYMENTS as u64 + 1),
        );
        super::bounded(
            sqlx::query_scalar_with(sql, args)
                .fetch_all(&mut *self.0)
                .await?,
        )
    }

    pub async fn marks(
        &mut self,
        ids: &[String],
        now: String,
    ) -> Result<Vec<(String, Option<String>, String)>, ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("course_run_id"), "course_run_id")
                .expr_as(text("register_status"), "register_status")
                .expr_as(text("state"), "state")
                .from(("private", "learning_marks"))
                .and_where(uuid_set("course_run_id", ids))
                .and_where(
                    Expr::col("ends_at").lte(Expr::val(now).cast_as("text").cast_as("timestamptz")),
                )
                .limit(MAX_PAYMENTS as u64 + 1),
        );
        super::bounded(
            sqlx::query_as_with(sql, args)
                .fetch_all(&mut *self.0)
                .await?,
        )
    }
}
