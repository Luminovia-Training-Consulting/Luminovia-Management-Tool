//! Transaction-scoped course start alert storage. All runtime identifiers are
//! fixed. The same connection holds both the cursor and course row locks.
use super::{PgConnection, Result, Timestamp, Window, refused};
use luminovia_backend::invoice_repository::builder::SelectFromChecked as _;
use luminovia_backend::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, OnConflict, Order, Query,
    SelectStatement, UnionType,
};

fn instant(value: Timestamp) -> Expr {
    Expr::val(value.to_string())
        .cast_as("text")
        .cast_as("timestamptz")
}

fn setting(key: &'static str, value: &str) -> Expr {
    Func::cust("pg_catalog.set_config")
        .arg(key)
        .arg(value.to_owned())
        .arg(true)
        .into()
}

pub(super) async fn acquire(
    db: &mut PgConnection,
    installation: &str,
) -> Result<(String, Option<i64>)> {
    let (sql, args) =
        statement(Query::select().expr(setting("luminovia.alert_installation", installation)));
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    // SeaQuery exposes row locks only. A table-level SHARE lock also
    // excludes changes to the legacy scheduler when there are no rows.
    luminovia_backend::transaction_dao::Operation::CourseAlerts
        .apply(db)
        .await?;
    let cursor = Query::select()
        .column("last_slot")
        .from(("portal_alerts", "cursor"))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::from(Func::cust("pg_catalog.transaction_timestamp")).cast_as("text"))
            .expr(cursor)
            .from(("portal_alerts", "identity"))
            .and_where(Expr::col("ready")),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

fn missing_policies(window: &Window) -> SelectStatement {
    let existing = Query::select()
        .column("course_run_id")
        .from(("portal_alerts", "policies"))
        .and_where(Expr::col("course_run_id").equals(("r", "id")))
        .take();
    Query::select()
        .column(("r", "id"))
        .from_as(("portal_alerts", "runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("portal_alerts", "windowed"),
            "w",
            Expr::col(("w", "id")).equals(("r", "id")),
        )
        .and_where(
            Expr::col(("w", "starts_at")).between(instant(window.earliest), instant(window.latest)),
        )
        .and_where(
            Expr::col(("w", "starts_at"))
                .lte(instant(window.start_by))
                .or(Expr::col(("w", "preparation_deadline")).lte(instant(window.prepare_by))),
        )
        .and_where(Expr::not_exists(existing))
        .order_by(("w", "starts_at"), Order::Asc)
        .order_by(("r", "id"), Order::Asc)
        .limit(super::BATCH as u64)
        .lock_with_tables_behavior(LockType::Share, ["r"], LockBehavior::SkipLocked)
        .take()
}

pub(super) async fn ensure_policies(db: &mut PgConnection, window: &Window) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("portal_alerts", "policies"))
            .columns(["course_run_id"])
            .select_from_checked(missing_policies(window))
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

type Candidate = (String, String, Option<String>, Option<String>, i32);
pub(super) async fn scan(
    db: &mut PgConnection,
    mut visit: impl FnMut(Candidate) -> Result<()>,
) -> Result<()> {
    const LIMIT: usize = 50_000;
    let (sql, args) = statement(
        Query::select()
            .exprs(
                [
                    ("w", "id"),
                    ("w", "starts_at"),
                    ("w", "preparation_deadline"),
                    ("p", "checked_at"),
                ]
                .map(|column| Expr::col(column).cast_as("text")),
            )
            .column(("p", "version"))
            .from_as(("portal_alerts", "windowed"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("portal_alerts", "policies"),
                "p",
                Expr::col(("p", "course_run_id")).equals(("w", "id")),
            )
            .limit((LIMIT + 1) as u64),
    );
    let mut rows = sqlx::query_as_with::<_, Candidate, _>(sql, args).fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        count += 1;
        if count > LIMIT {
            return Err(refused());
        }
        visit(row?)?;
    }
    Ok(())
}

pub(super) async fn advance(db: &mut PgConnection, slot: i64) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("portal_alerts", "cursor"))
            .value("last_slot", slot),
    );
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(refused());
    }
    Ok(())
}

pub(super) async fn lock_policy(
    db: &mut PgConnection,
    run: &str,
    version: i32,
) -> Result<Option<(Option<String>, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("portal_alerts", "runs"))
            .and_where(Expr::col("id").eq(uuid(run)))
            .lock_with_behavior(LockType::Share, LockBehavior::SkipLocked),
    );
    if sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let (sql, args) = statement(
        Query::select()
            .exprs(["responsible_user_id", "backup_user_id"].map(text))
            .from(("portal_alerts", "policies"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(Expr::col("version").eq(version))
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn target(
    db: &mut PgConnection,
    run: &str,
) -> Result<Option<(String, Option<String>, String)>> {
    let (sql, args) = statement(
        Query::select()
            .exprs(["starts_at", "preparation_deadline"].map(text))
            .expr(setting("luminovia.alert_target", run))
            .from(("portal_alerts", "windowed"))
            .and_where(Expr::col("id").eq(uuid(run))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn mark_checked(db: &mut PgConnection, run: &str, now: Timestamp) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("portal_alerts", "policies"))
            .value("checked_at", instant(now))
            .and_where(Expr::col("course_run_id").eq(uuid(run))),
    );
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(refused());
    }
    Ok(())
}

pub(super) async fn alerted(
    db: &mut PgConnection,
    run: &str,
    deadline: Timestamp,
    stage: &'static str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("portal_alerts", "alerts"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(Expr::col("deadline").eq(instant(deadline)))
            .and_where(Expr::col("stage").eq(stage)),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn staff_query(preferred: Option<&str>) -> SelectStatement {
    // Limit only the fallback branch, so a preferred recipient outside
    // the first two is still considered. Keep PostgreSQL UUID ordering.
    let first = Query::select()
        .column("id")
        .from(("portal_alerts", "staff"))
        .order_by("id", Order::Asc)
        .limit(2)
        .take();
    let mut staff = Query::select();
    staff.column("id").from_subquery(first, "fallback");
    if let Some(person) = preferred {
        let specific = Query::select()
            .column("id")
            .from(("portal_alerts", "staff"))
            .and_where(Expr::col("id").eq(uuid(person)))
            .take();
        staff.union(UnionType::Distinct, specific);
    }
    Query::select()
        .expr(text("id"))
        .from_subquery(staff, "s")
        .order_by(("s", "id"), Order::Asc)
        .take()
}
pub(super) async fn staff(db: &mut PgConnection, preferred: Option<&str>) -> Result<Vec<String>> {
    let (sql, args) = statement(&staff_query(preferred));
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn notify(
    db: &mut PgConnection,
    run: &str,
    deadline: Timestamp,
    stage: &'static str,
    recipient: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("portal_alerts", "alerts"))
            .columns(["course_run_id", "deadline", "stage"])
            .values_panic([uuid(run), instant(deadline), Expr::val(stage)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    let Some(alert) = sqlx::query_scalar_with::<_, String, _>(sql, args)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(false);
    };
    let (sql, args) = statement(
        Query::insert()
            .into_table(("portal_alerts", "notices"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([uuid(recipient), Expr::val(stage), uuid(&alert)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_limit_does_not_truncate_preferred_staff() {
        let id = "00000000-0000-0000-0000-000000000003";
        let (sql, _) = statement(&staff_query(Some(id)));
        assert!(!sql.0.contains(id));
        let (first, preferred) = sql.0.split_once(" UNION ").unwrap();
        assert!(first.contains("LIMIT"));
        assert!(!preferred.contains("LIMIT"));
        assert!(!statement(&staff_query(None)).0.0.contains("UNION"));
    }
    #[test]
    fn missing_responsibilities_lock_the_run_after_bounded_ordering() {
        let window = Window::new("2027-01-01T12:00:00Z".parse().unwrap()).unwrap();
        let (sql, _) = statement(&missing_policies(&window));
        assert!(sql.0.contains("ORDER BY"));
        assert!(sql.0.contains("LIMIT"));
        assert!(sql.0.contains(r#"FOR SHARE OF "r" SKIP LOCKED"#));
        assert!(!sql.0.contains("2027-01"));
    }
}
