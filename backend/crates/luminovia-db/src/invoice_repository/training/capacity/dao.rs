//! Stream bounded records on the caller's permission-scoped connection.
//! Borrow text only for the current row. The scheduler retains just its events.
use super::super::super::period::{stamp, visit_limited};
use super::{PgConnection, ReadError, Timestamp};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::Row;

pub(super) struct Window<'a> {
    pub teacher: &'a str,
    pub start: Timestamp,
    pub end: Timestamp,
}

pub(super) struct Share<'a> {
    pub window: Window<'a>,
    pub id: &'a str,
    pub name: &'a str,
    pub kind: &'a str,
}

pub(super) struct CapacityDao<'a>(pub &'a mut PgConnection);

impl CapacityDao<'_> {
    pub async fn shares(
        &mut self,
        begin: Timestamp,
        end: Timestamp,
        mut visit: impl FnMut(Share<'_>),
    ) -> Result<(), ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("id"), "id")
                .expr_as(text("user_id"), "user_id")
                .column("display_name")
                .expr_as(text("starts_at"), "starts_at")
                .expr_as(text("ends_at"), "ends_at")
                .expr_as(text("kind"), "kind")
                .from(("private", "training_shares"))
                .and_where(
                    Expr::col("starts_at").lt(Expr::val(end.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz")),
                )
                .and_where(
                    Expr::col("ends_at").gt(Expr::val(begin.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz")),
                )
                .order_by(("training_shares", "starts_at"), sea_query::Order::Asc)
                .order_by(("training_shares", "id"), sea_query::Order::Asc)
                .limit(super::super::LIMIT as u64),
        );
        let query = sqlx::query_with(sql, args);
        visit_limited(self.0, query, |row| {
            let kind = row.try_get("kind")?;
            visit(Share {
                window: Window {
                    teacher: row.try_get("user_id")?,
                    start: stamp(row.try_get("starts_at")?)?,
                    end: stamp(row.try_get("ends_at")?)?,
                },
                id: row.try_get("id")?,
                name: row.try_get("display_name")?,
                kind,
            });
            Ok(())
        })
        .await
    }

    pub async fn bookings(
        &mut self,
        begin: Timestamp,
        end: Timestamp,
        teachers: &[String],
        mut visit: impl FnMut(Window<'_>),
    ) -> Result<(), ReadError> {
        let (sql, args) = statement(
            Query::select()
                .expr_as(text("lecturer_id"), "lecturer_id")
                .expr_as(text("starts_at"), "starts_at")
                .expr_as(text("ends_at"), "ends_at")
                .from(("private", "training_booked"))
                .and_where(
                    Expr::col("starts_at").lt(Expr::val(end.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz")),
                )
                .and_where(
                    Expr::col("ends_at").gt(Expr::val(begin.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz")),
                )
                .and_where(uuid_set("lecturer_id", teachers))
                .limit(super::super::LIMIT as u64),
        );
        let query = sqlx::query_with(sql, args);
        visit_limited(self.0, query, |row| {
            visit(Window {
                teacher: row.try_get("lecturer_id")?,
                start: stamp(row.try_get("starts_at")?)?,
                end: stamp(row.try_get("ends_at")?)?,
            });
            Ok(())
        })
        .await
    }
}
