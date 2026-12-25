use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};

pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<()> {
    let actor: Expr = crate::invoice_repository::builder::auth_uid();
    let hash = Func::cust("hashtextextended")
        .arg(actor.cast_as("text"))
        .arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn activity(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    now: &str,
) -> Result<()> {
    let event = crate::invoice_repository::request_keys::fresh()?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "start_confirm_activity"))
            .columns(["id", "actor_id", "action", "resource_id", "created_at"])
            .values_panic([
                uuid(&event),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(action.to_owned()),
                uuid(key),
                Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn save_day(
    db: &mut PgConnection,
    key: &str,
    lecturer: &str,
    day: &str,
    schedule: &str,
    now: &str,
) -> Result<bool> {
    let table = "start_confirm_days";
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns([
                "course_run_id",
                "lecturer_id",
                "teaching_day",
                "schedule_key",
                "prepared_at",
            ])
            .values_panic([
                uuid(key),
                uuid(lecturer),
                Expr::val(day.to_owned()).cast_as("text").cast_as("date"),
                Expr::val(schedule.to_owned()),
                timestamp(now),
            ])
            .on_conflict(
                OnConflict::columns(["course_run_id", "lecturer_id", "teaching_day"])
                    .update_columns(["schedule_key", "prepared_at"])
                    .action_and_where(
                        Expr::col((table, "schedule_key")).not_equals(("excluded", "schedule_key")),
                    )
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}
pub(super) async fn reopen_day(
    db: &mut PgConnection,
    key: &str,
    lecturer: &str,
    day: &str,
    schedule: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "start_confirm_days"))
            .and_where(Expr::col("course_run_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(lecturer)))
            .and_where(
                Expr::col("teaching_day")
                    .eq(Expr::val(day.to_owned()).cast_as("text").cast_as("date")),
            )
            .and_where(Expr::col("schedule_key").eq(schedule.to_owned())),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}
fn timestamp(now: &str) -> Expr {
    Expr::val(now.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
pub(super) async fn confirm_access(
    db: &mut PgConnection,
    key: &str,
    lecturer: &str,
    access: &str,
    now: &str,
) -> Result<bool> {
    let table = "start_confirm_access";
    // The incoming key is mandatory. An earlier NULL also needs replacing.
    let old = Expr::col((table, "access_key"));
    let changed = old
        .clone()
        .is_null()
        .or(old.not_equals(("excluded", "access_key")));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns(["course_run_id", "lecturer_id", "access_key", "confirmed_at"])
            .values_panic([
                uuid(key),
                uuid(lecturer),
                Expr::val(access.to_owned()),
                timestamp(now),
            ])
            .on_conflict(
                OnConflict::columns(["course_run_id", "lecturer_id"])
                    .update_columns(["access_key", "confirmed_at"])
                    .action_and_where(changed)
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}
pub(super) async fn reopen_access(
    db: &mut PgConnection,
    key: &str,
    lecturer: &str,
    access: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "start_confirm_access"))
            .and_where(Expr::col("course_run_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(lecturer)))
            .and_where(Expr::col("access_key").eq(access.to_owned())),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable local lum_saved_dao database with actor-scoped confirmation views"]
async fn confirmation_retries_preserve_newer_access() {
    use sqlx::{Connection, postgres::PgConnectOptions};
    let options = PgConnectOptions::new()
        .socket(std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET").unwrap())
        .database("lum_saved_dao");
    let mut conn = PgConnection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    let key = "00000000-0000-0000-0000-000000000001";
    let lecturer = "00000000-0000-0000-0000-000000000002";
    let now = "2027-01-01T00:00:00Z";
    lock_actor(&mut tx).await.unwrap();
    for (revision, changed) in [("a", true), ("a", false), ("b", true)] {
        assert_eq!(
            save_day(&mut tx, key, lecturer, "2027-01-01", revision, now)
                .await
                .unwrap(),
            changed
        );
        assert_eq!(
            confirm_access(&mut tx, key, lecturer, revision, now)
                .await
                .unwrap(),
            changed
        );
    }
    assert!(
        !reopen_day(&mut tx, key, lecturer, "2027-01-01", "a")
            .await
            .unwrap()
    );
    assert!(
        reopen_day(&mut tx, key, lecturer, "2027-01-01", "b")
            .await
            .unwrap()
    );
    assert!(
        !reopen_day(&mut tx, key, lecturer, "2027-01-01", "b")
            .await
            .unwrap()
    );
    assert!(!reopen_access(&mut tx, key, lecturer, "a").await.unwrap());
    assert!(reopen_access(&mut tx, key, lecturer, "b").await.unwrap());
    assert!(!reopen_access(&mut tx, key, lecturer, "b").await.unwrap());
    tx.rollback().await.unwrap();
}
