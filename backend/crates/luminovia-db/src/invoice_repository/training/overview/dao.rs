//! Bounded card and metadata reads. Visit schedule rows as they arrive.
use super::super::{
    operations::dao as operations_dao,
    readiness::dao::{self as readiness_dao, BundleRow, bundle_select, push_bounded},
};
use super::{PgConnection, ReadError, Timestamp, utc};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use crate::invoice_repository::period::stamp;
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, UnionType};

pub(super) struct Run {
    pub id: String,
    pub title: String,
    pub company: Option<String>,
    pub name: Option<String>,
    pub zone: Option<String>,
}
#[derive(Default)]
pub(super) struct CardBundle {
    pub(super) cards: Vec<Run>,
    pub(super) slots: Vec<operations_dao::SlotRow>,
    pub(super) allocations: Vec<operations_dao::AllocationRow>,
    pub(super) readiness: readiness_dao::Bundle,
}
#[derive(sqlx::FromRow)]
struct CardRow {
    id: String,
    title: String,
    organisation_id: Option<String>,
}
#[derive(sqlx::FromRow)]
struct DetailRow {
    id: String,
    title: String,
    organisation_id: Option<String>,
    organisation_name: Option<String>,
    time_zone: String,
}
#[derive(sqlx::FromRow)]
struct StartRow {
    id: String,
    starts_at: Option<String>,
}
impl From<CardRow> for Run {
    fn from(row: CardRow) -> Self {
        Self {
            id: row.id,
            title: row.title,
            company: row.organisation_id,
            name: None,
            zone: None,
        }
    }
}
pub(super) async fn cards_bundle(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<CardBundle, ReadError> {
    if ids.is_empty() {
        return Ok(CardBundle::default());
    }
    let mut query = bundle_select(
        ("card", "rcard", "readiness_runs", "id"),
        ids,
        [
            Some(Expr::col("title")),
            Some(text("organisation_id")),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ],
        [None, None, None, None, None],
        [None, None],
    );
    for arm in operations_dao::schedule_arms(ids) {
        query.union(UnionType::All, arm);
    }
    for arm in readiness_dao::arms(ids) {
        query.union(UnionType::All, arm);
    }
    let (sql, args) = statement(&query);
    let mut bundle = CardBundle::default();
    let mut rows = sqlx::query_as_with::<_, BundleRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "card" => push_bounded(
                &mut bundle.cards,
                Run {
                    id: row.run_id.ok_or(ReadError::Invalid)?,
                    title: row.t1.ok_or(ReadError::Invalid)?,
                    company: row.t2,
                    name: None,
                    zone: None,
                },
            )?,
            "slot" | "allocation" => {
                if !operations_dao::push_schedule_row(
                    row,
                    &mut bundle.slots,
                    &mut bundle.allocations,
                )? {
                    return Err(ReadError::Invalid);
                }
            }
            _ => {
                if !readiness_dao::push_bundle_row(row, &mut bundle.readiness)? {
                    return Err(ReadError::Invalid);
                }
            }
        }
    }
    Ok(bundle)
}
pub(super) async fn next(
    db: &mut PgConnection,
    job: &str,
    now: Timestamp,
    cutoff: Timestamp,
) -> Result<Vec<Run>, ReadError> {
    let matching_job = Query::select()
        .column(("j", "run_id"))
        .from_as(("private", "readiness_next_jobs"), "j")
        .and_where(Expr::col(("j", "run_id")).equals(("r", "id")))
        .and_where(Expr::col(("j", "job_id")).eq(uuid(job)))
        .and_where(
            Expr::col(("j", "ends_at")).gt(Expr::val(now.to_string())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .expr_as(text("organisation_id"), "organisation_id")
            .from_as(("private", "readiness_runs"), "r")
            .and_where(Expr::exists(matching_job))
            .and_where(visible_slots(cutoff.to_string()))
            .limit(1),
    );
    let row = sqlx::query_as_with::<_, CardRow, _>(sql, args)
        .fetch_optional(db)
        .await?;
    Ok(row.into_iter().map(Run::from).collect())
}
pub(super) async fn starts(
    db: &mut PgConnection,
    cutoff: Timestamp,
    mut visit: impl FnMut(&str, Option<Timestamp>),
) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
            .from_as(("private", "readiness_runs"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_slots"),
                "s",
                Expr::col(("s", "run_id")).equals(("r", "id")),
            )
            .and_where(visible_slots(utc(cutoff)))
            .order_by(("r", "id"), Order::Asc)
            .limit(super::super::LIMIT as u64),
    );
    let mut rows = sqlx::query_as_with::<_, StartRow, _>(sql, args).fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if count == super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        visit(&row.id, row.starts_at.as_deref().map(stamp).transpose()?);
        count += 1;
    }
    Ok(())
}
fn visible_slots(cutoff: String) -> Expr {
    let mut slots = Query::select();
    slots
        .column(("x", "run_id"))
        .from_as(("private", "training_slots"), "x")
        .and_where(Expr::col(("x", "run_id")).equals(("r", "id")));
    let empty = Expr::not_exists(slots.clone());
    slots.and_where(
        Expr::col(("x", "ends_at")).gte(Expr::val(cutoff).cast_as("text").cast_as("timestamptz")),
    );
    empty.or(Expr::exists(slots))
}

pub(super) async fn details(db: &mut PgConnection, ids: &[String]) -> Result<Vec<Run>, ReadError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .expr_as(text("organisation_id"), "organisation_id")
            .columns(["organisation_name", "time_zone"])
            .from(("private", "readiness_runs"))
            .and_where(uuid_set("id", ids))
            .limit(super::super::LIMIT as u64),
    );
    let rows = super::super::bounded(
        sqlx::query_as_with::<_, DetailRow, _>(sql, args)
            .fetch_all(db)
            .await?,
    )?;
    // Reconstruct the requested order in Rust, preserving repeated IDs and
    // skipping entries that are no longer visible in this snapshot.
    let index: std::collections::HashMap<_, _> =
        rows.iter().map(|row| (row.id.as_str(), row)).collect();
    Ok(ids
        .iter()
        .filter_map(|key| index.get(key.as_str()))
        .map(|row| Run {
            id: row.id.clone(),
            title: row.title.clone(),
            company: row.organisation_id.clone(),
            name: row.organisation_name.clone(),
            zone: Some(row.time_zone.clone()),
        })
        .collect())
}
