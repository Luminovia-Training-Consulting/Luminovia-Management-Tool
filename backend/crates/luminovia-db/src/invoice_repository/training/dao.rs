//! Permission-scoped inputs for the training control center. Reuse the
//! caller's snapshot for the actor, invoices and subsequent ledger reads.
use super::super::period::visit_limited;
use super::{Context, PgConnection, ReadError};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::Row;

pub(super) struct Actor {
    pub zone: String,
    pub gross: bool,
    pub courses: bool,
    pub capacity: bool,
}

pub(super) struct Invoice<'a> {
    pub id: &'a str,
    pub number: &'a str,
    pub amount: &'a str,
    pub currency: &'a str,
    pub due: Option<&'a str>,
    pub organisation: &'a str,
    pub name: &'a str,
}

pub(super) struct TrainingDao<'a>(pub &'a mut PgConnection);

impl TrainingDao<'_> {
    pub async fn actor(&mut self) -> Result<Actor, ReadError> {
        let (sql, args) = statement(
            Query::select()
                .columns(["time_zone", "gross", "courses", "capacity"])
                .from(("private", "training_actor")),
        );
        let (zone, gross, courses, capacity) = sqlx::query_as_with(sql, args)
            .fetch_optional(&mut *self.0)
            .await?
            .ok_or(ReadError::Denied)?;
        Ok(Actor {
            zone,
            gross,
            courses,
            capacity,
        })
    }

    pub async fn invoices(
        &mut self,
        ctx: &Context,
        mut visit: impl FnMut(Invoice<'_>) -> Result<(), ReadError>,
    ) -> Result<(), ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("id"), "id")
                .column("number")
                .expr_as(text("total_amount"), "total_amount")
                .column("currency")
                .expr_as(text("due_on"), "due_on")
                .expr_as(text("organisation_id"), "organisation_id")
                .column("name")
                .from(("private", "training_receivables"))
                .and_where(
                    Expr::col("issued_on").gte(
                        Expr::val(ctx.range.from.to_string())
                            .cast_as("text")
                            .cast_as("date"),
                    ),
                )
                .and_where(
                    Expr::col("issued_on").lt(Expr::val(ctx.range.until.to_string())
                        .cast_as("text")
                        .cast_as("date")),
                )
                .order_by(("training_receivables", "due_on"), Order::Asc)
                .order_by(("training_receivables", "id"), Order::Asc)
                .limit(super::LIMIT as u64),
        );
        visit_limited(self.0, sqlx::query_with(sql, args), |r| {
            visit(Invoice {
                id: r.try_get("id")?,
                number: r.try_get("number")?,
                amount: r.try_get("total_amount")?,
                currency: r.try_get("currency")?,
                due: r.try_get("due_on")?,
                organisation: r.try_get("organisation_id")?,
                name: r.try_get("name")?,
            })
        })
        .await
    }
}
