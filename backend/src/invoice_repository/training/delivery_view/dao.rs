//! Database queries used by the delivery read view.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, extension::postgres::PgFunc};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) type OfferRow = (String, Option<String>);
pub(super) type SlotRow = (String, String, String, bool, Option<String>);

pub(super) async fn offer_sessions(
    db: &mut PgConnection,
    ids: &[String],
    limit: i64,
) -> Result<Vec<OfferRow>, sqlx::Error> {
    let keys = Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]");
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("o", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("a", "sessions")).cast_as("text"), "sessions")
            .from_as(("private", "delivery_offers"), "o")
            .join_as(
                JoinType::LeftJoin,
                ("private", "delivery_agreements"),
                "a",
                Expr::col(("a", "id")).equals(("o", "id")),
            )
            .and_where(Expr::col(("o", "id")).eq(PgFunc::any(keys)))
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn fallback_places(
    db: &mut PgConnection,
    ids: &[String],
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let agreement = Query::select()
        .column(("a", "id"))
        .from_as(("private", "delivery_agreements"), "a")
        .and_where(Expr::col(("a", "id")).equals(("delivery_places", "id")))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .columns([
                "mode",
                "city",
                "country",
                "overrides_enabled",
                "slot_mode",
                "has_venue",
                "slot_city",
                "slot_country",
            ])
            .expr_as(text("id"), "id")
            .from(("private", "delivery_places"))
            .and_where(uuid_set("id", ids))
            .and_where(Expr::not_exists(agreement))
            .limit(limit as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn run(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("organisation_id"), "organisation_id")
            .column("delivery_type")
            .column("manager")
            .column("learner")
            .column("revision")
            .expr_as(text("defaults"), "defaults")
            .column("overrides_enabled")
            .column("company_platform")
            .column("offered")
            .column("enrolled")
            .column("published")
            .from(("private", "delivery_runs"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn slots(
    db: &mut PgConnection,
    id: &str,
    limit: i64,
) -> Result<Vec<SlotRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .column("instructor")
            .expr_as(text("config"), "config")
            .from(("private", "delivery_slots"))
            .and_where(Expr::col("run_id").eq(uuid(id)))
            .order_by(("delivery_slots", "starts_at"), Order::Asc)
            .order_by(("delivery_slots", "id"), Order::Asc)
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn is_company_manager(
    db: &mut PgConnection,
    organisation_id: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let Some(org_id) = organisation_id else {
        return Ok(false);
    };
    let (sql, args) = statement(
        Query::select().expr(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).eq(uuid(org_id)))
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "reader_roles"))
                        .and_where(Expr::col("role").eq("client"))
                        .take(),
                ))
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "installation_identity"))
                        .and_where(Expr::col("edition").eq("internal"))
                        .take(),
                ))
                .take(),
        )),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
