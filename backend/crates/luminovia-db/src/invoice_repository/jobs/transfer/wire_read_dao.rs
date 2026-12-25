//! Bound handoff reads on the caller's connection.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn lock_people(
    db: &mut PgConnection,
    teacher: &str,
    target: &str,
    proposer: &str,
) -> Result<(), sqlx::Error> {
    let ids = vec![teacher.to_owned(), target.to_owned(), proposer.to_owned()];
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from_as(("private", "handoff_write_people"), "p")
            .and_where(
                Expr::col("id")
                    .eq(crate::invoice_repository::builder::auth_uid())
                    .or(
                        Expr::col("id").eq(sea_query::extension::postgres::PgFunc::any(
                            Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
                        )),
                    ),
            )
            .order_by(("p", "id"), Order::Asc)
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}

pub(super) async fn prior(db: &mut PgConnection, req: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(
                Expr::col("original_claim_id").cast_as("text"),
                "original_claim_id",
            )
            .expr_as(
                Expr::col("target_user_id").cast_as("text"),
                "target_user_id",
            )
            .column("reason")
            .from(("private", "handoff_write_offers"))
            .and_where(Expr::col("proposed_by").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("request_id").eq(uuid(req))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn target(
    db: &mut PgConnection,
) -> Result<Option<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("lecturer_id").cast_as("text"))
            .expr(Expr::col("job_id").cast_as("text"))
            .expr(crate::invoice_repository::builder::auth_uid().cast_as("text"))
            .from(("private", "release_target")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn dates(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .expr_as(Expr::col("released_at").is_not_null(), "released")
            .column("mode")
            .column("overrides_enabled")
            .column("override_mode")
            .from_as(("private", "handoff_dates"), "d")
            .limit(501),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn source(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(Expr::col("job_id").cast_as("text"), "job_id")
            .expr_as(Expr::col("lecturer_id").cast_as("text"), "lecturer_id")
            .column("status")
            .column("currency")
            .column("rate_unit")
            .expr_as(Expr::col("amount").cast_as("text"), "amount")
            .expr_as(Expr::col("total_amount").cast_as("text"), "total_amount")
            .column("terms")
            .column("terms_version")
            .column("title")
            .column("customer_name")
            .column("location")
            .column("delivery_type")
            .column("time_zone")
            .column("job_status")
            .column("lifecycle_version")
            .column("requires_contract")
            .column("company_internal")
            .expr_as(Expr::col("capacity").cast_as("int"), "capacity")
            .expr_as(
                Expr::col("organisation_id").cast_as("text"),
                "organisation_id",
            )
            .column("own_lecturers_only")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .column("pricing_mode")
            .expr_as(Expr::col("customer").cast_as("text"), "customer")
            .expr_as(Expr::col("gross_amount").cast_as("text"), "gross_amount")
            .expr_as(
                Expr::col("gross_total_amount").cast_as("text"),
                "gross_total_amount",
            )
            .column("gross_currency")
            .expr_as(
                Expr::col("platform_percent").cast_as("text"),
                "platform_percent",
            )
            .expr_as(
                Expr::col("platform_total_amount").cast_as("text"),
                "platform_total_amount",
            )
            .expr_as(
                Expr::col("regular_percent").cast_as("text"),
                "regular_percent",
            )
            .expr_as(
                Expr::col("senior_percent").cast_as("text"),
                "senior_percent",
            )
            .column("policy_version")
            .expr_as(
                Expr::col("platform_percent_override").cast_as("text"),
                "platform_percent_override",
            )
            .expr_as(
                Expr::col("platform_share_fixed_total").cast_as("text"),
                "platform_share_fixed_total",
            )
            .expr_as(
                Expr::col("platform_share_per_teaching_day").cast_as("text"),
                "platform_share_per_teaching_day",
            )
            .expr_as(
                Expr::col("training_components").cast_as("text"),
                "training_components",
            )
            .expr_as(
                Expr::col("training_creation_preset").cast_as("text"),
                "training_creation_preset",
            )
            .expr_as(Expr::col("ledger").cast_as("text"), "ledger")
            .expr_as(
                Expr::col("booked_customer").cast_as("text"),
                "booked_customer",
            )
            .column("booked_currency")
            .expr_as(Expr::col("booked_rate").cast_as("text"), "booked_rate")
            .expr_as(Expr::col("booked_total").cast_as("text"), "booked_total")
            .expr_as(
                Expr::col("booked_percent").cast_as("text"),
                "booked_percent",
            )
            .expr_as(
                Expr::col("booked_platform").cast_as("text"),
                "booked_platform",
            )
            .expr_as(Expr::col("booked_net").cast_as("text"), "booked_net")
            .expr_as(Expr::col("booked_fee").cast_as("text"), "booked_fee")
            .column("invoiced")
            .expr_as(
                Expr::col("lecturer_id").eq(crate::invoice_repository::builder::auth_uid()),
                "own",
            )
            .from(("private", "handoff_source")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
