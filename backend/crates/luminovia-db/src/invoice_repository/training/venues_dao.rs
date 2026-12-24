use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, NullOrdering, Order, Query, extension::postgres::PgExpr};
use sqlx::PgConnection;

use super::venues::Result;

pub(super) async fn company_exists(db: &mut PgConnection, id: &str) -> Result<()> {
    let client = Query::select()
        .column("id")
        .from(("private", "work_clients"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(client)));
    let exists: bool = sqlx::query_scalar_with(sql, args).fetch_one(db).await?;
    if !exists {
        return Err(crate::invoice_repository::ReadError::Denied);
    }
    Ok(())
}

pub(super) type LocationRow = (String, i32, String, bool, Option<String>);
pub(super) type SaveTarget = (String, i32, Option<String>);

pub(super) enum Listing {
    Directory,
    Training(i64),
}
pub(super) async fn locations(
    db: &mut PgConnection,
    organisation_id: &str,
    listing: Listing,
) -> Result<Vec<LocationRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("revision")
        .expr(text("details"))
        .column("is_default")
        .expr(text("archived_at"))
        .from(("private", "work_venues"))
        .and_where(Expr::col("organisation_id").eq(uuid(organisation_id)))
        .order_by_with_nulls(
            ("work_venues", "archived_at"),
            Order::Asc,
            NullOrdering::First,
        )
        .order_by_expr(Expr::col("details").cast_json_field("name"), Order::Asc);
    let limit = match listing {
        Listing::Training(limit) => {
            q.order_by_expr(Expr::col("details").cast_json_field("room"), Order::Asc);
            limit as u64
        }
        Listing::Directory => 500,
    };
    let (sql, args) = statement(q.order_by(("work_venues", "id"), Order::Asc).limit(limit));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn lock_save_targets(
    db: &mut PgConnection,
    organisation_id: &str,
    venue_id: Option<&str>,
    default: bool,
    limit: i64,
) -> Result<Vec<SaveTarget>> {
    let selected = Expr::val(venue_id.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid");
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("revision")
            .expr(text("archived_at"))
            .from(("private", "write_delivery_location"))
            .and_where(Expr::col("organisation_id").eq(uuid(organisation_id)))
            .and_where(
                Expr::col("id")
                    .eq(selected)
                    .or(Expr::val(default).and(Expr::col("is_default"))),
            )
            .order_by(("write_delivery_location", "id"), Order::Asc)
            .limit(limit as u64)
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn unset_default(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    updated_at: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "write_delivery_location"))
            .value("is_default", false)
            .value("revision", revision)
            .value(
                "updated_at",
                Expr::val(updated_at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) struct VenueUpdate<'a> {
    pub(super) id: &'a str,
    pub(super) details: &'a str,
    pub(super) is_default: bool,
    pub(super) archived_at: Option<&'a str>,
    pub(super) revision: i32,
    pub(super) updated_at: &'a str,
    pub(super) expected: i32,
}

pub(super) async fn update(
    db: &mut PgConnection,
    venue: VenueUpdate<'_>,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "write_delivery_location"))
            .value(
                "details",
                Expr::val(venue.details.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            )
            .value("is_default", venue.is_default)
            .value(
                "archived_at",
                Expr::val(venue.archived_at.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value("revision", venue.revision)
            .value(
                "updated_at",
                Expr::val(venue.updated_at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("id").eq(uuid(venue.id)))
            .and_where(Expr::col("revision").eq(venue.expected))
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn insert(
    db: &mut PgConnection,
    organisation_id: &str,
    details: &str,
    is_default: bool,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "write_delivery_location"))
            .columns(["organisation_id", "details", "is_default"])
            .values_panic([
                uuid(organisation_id),
                Expr::val(details.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(is_default),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
