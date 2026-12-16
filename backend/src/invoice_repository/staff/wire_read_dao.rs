//! Staff finance reads within the caller's MFA and edition-checked transaction.
use super::{ReadError, report::Schedule, stamp};
use crate::invoice_repository::builder::statement;
use jiff::Timestamp;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

/// Read the zone and gross permission from the same scoped snapshot.
pub(super) async fn reader(db: &mut PgConnection) -> Result<Option<(String, bool)>, sqlx::Error> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.gross.read".into())))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .expr(Expr::exists(grant))
            .from(("private", "staff_finance_reader")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

/// Stream later sessions to extend lifecycle dates without retaining extra rows.
pub(super) async fn extend_sessions(
    db: &mut PgConnection,
    lecturer: &str,
    ids: &[String],
    end: Timestamp,
    schedule: &mut Schedule,
) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("claim_id").cast_as("text"), "claim_id")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .from(("private", "staff_finance_sessions"))
            .and_where(
                Expr::col("lecturer_id").eq(Expr::val(lecturer.to_owned())
                    .cast_as("text")
                    .cast_as("uuid")),
            )
            .and_where(
                Expr::col("claim_id").eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                )),
            )
            .and_where(
                Expr::col("starts_at").gte(
                    Expr::val(end.to_string())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                ),
            ),
    );
    let mut rows = sqlx::query_as_with::<_, (String, String), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, stop) = row?;
        schedule.extend_end(&id, stamp(&stop)?)?;
    }
    Ok(())
}
