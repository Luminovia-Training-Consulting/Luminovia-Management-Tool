use super::super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query, SelectStatement};
use sqlx::{Row, postgres::PgRow};

pub(super) async fn lock_check(db: &mut PgConnection, claim: &str) -> Result<i32> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "start_teach_claims"))
            .and_where(Expr::col("id").eq(uuid(claim)))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_teach_checks"))
            .columns(["claim_id"])
            .values_panic([uuid(claim)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "start_teach_checks"))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn set_check(
    db: &mut PgConnection,
    claim: &str,
    item: &'static str,
    done: bool,
    prior: i32,
    version: i32,
    now: &str,
) -> Result<Option<(bool, bool, bool, i32)>> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "start_teach_checks"))
            .value(item, done)
            .value("version", version)
            .value(
                "updated_at",
                Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .and_where(Expr::col("version").eq(prior))
            .returning(Query::returning().columns([
                "materials_ready",
                "location_ready",
                "contact_ready",
                "version",
            ])),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

// Both queries use the bounded per-owner LATERAL projection and its overflow scan.
fn files(ids: &[impl AsRef<str>], courses: bool, overflow: bool) -> SelectStatement {
    let ids: Vec<_> = ids.iter().map(|id| id.as_ref().to_owned()).collect();
    let owners = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .take();
    let (table, owner, limit) = if courses {
        ("start_materials", "run_id", 10)
    } else {
        ("start_job_files", "job_id", 20)
    };
    let mut page = Query::select();
    page.from(("private", table))
        .and_where(Expr::col(owner).equals(("k", "id")));
    if !courses {
        page.and_where(Expr::col("direct_job").equals("job_id"))
            .and_where(Expr::col("kind").eq("material"));
    }
    let mut result = Query::select();
    result
        .from_subquery(owners, "k")
        .expr_as(Expr::col(("k", "id")).cast_as("text"), "owner_id");
    if overflow {
        // Only the number of excess rows matters. Preserve streaming and skip sorting.
        page.column("id").offset(limit);
    } else {
        page.columns(["id", "name", "created_at"])
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(limit);
        result.expr_as(Expr::col(("f", "id")).cast_as("text"), "id");
        if courses {
            page.columns(["version_id", "sha256", "category"]);
            result.expr_as(Expr::col(("f", "version_id")).cast_as("text"), "version_id");
        }
        result.column(("f", "name"));
        if courses {
            result.columns([("f", "sha256"), ("f", "category")]);
        }
        result
            .order_by(("k", "id"), Order::Asc)
            .order_by(("f", "created_at"), Order::Asc)
            .order_by(("f", "id"), Order::Asc);
    }
    result
        .join_lateral(JoinType::InnerJoin, page, "f", Expr::val(true))
        .take()
}

pub(super) async fn file_page(
    db: &mut PgConnection,
    ids: &[&str],
    courses: bool,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&files(ids, courses, false));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn visit_file_tail(
    db: &mut PgConnection,
    owners: &[String],
    courses: bool,
    mut visit: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&files(owners, courses, true));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?.try_get(0)?)?;
    }
    Ok(())
}

pub(super) async fn visit_preparation(
    db: &mut PgConnection,
    ids: &[&str],
    mut visit: impl FnMut(&str, bool) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .column("done")
            .from(("private", "start_preparation"))
            .and_where(uuid_set("run_id", ids)),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        visit(row.try_get(0)?, row.try_get(1)?)?;
    }
    Ok(())
}

pub(super) async fn sessions(
    db: &mut PgConnection,
    start: String,
    end: String,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("job_id"), "job_id")
            .columns(["title", "time_zone", "delivery_type"])
            .expr_as(text("course_run_id"), "course_run_id")
            .columns([
                "customer_name",
                "location",
                "customer",
                "materials_ready",
                "location_ready",
                "contact_ready",
                "version",
                "materials",
            ])
            .from_as(("private", "start_teaching"), "s")
            .and_where(
                Expr::col(("s", "starts_at"))
                    .lt(Expr::val(end).cast_as("text").cast_as("timestamptz")),
            )
            .and_where(
                Expr::col(("s", "ends_at"))
                    .gt(Expr::val(start).cast_as("text").cast_as("timestamptz")),
            )
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
