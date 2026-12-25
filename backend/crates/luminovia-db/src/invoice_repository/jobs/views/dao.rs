use super::{INVALID, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

const READ: (&str, &str) = ("private", "market_views");
const WRITE: (&str, &str) = ("private", "market_write_views");
pub(super) type Saved = (String, String, String, i32, String, String);

fn projection() -> SelectStatement {
    Query::select()
        .expr(text("id"))
        .column("name")
        .expr(text("filters"))
        .column("version")
        .expr(text("created_at"))
        .expr(text("updated_at"))
        .from(READ)
        .to_owned()
}

fn by_id(key: &str) -> Expr {
    Expr::col("id").eq(uuid(key))
}
fn filters(json: String) -> Expr {
    Expr::val(json).cast_as("text").cast_as("jsonb")
}

pub(super) async fn list(db: &mut PgConnection) -> Result<Vec<Saved>> {
    let (sql, args) = statement(projection().limit(21));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn get(db: &mut PgConnection, key: &str) -> Result<Option<Saved>> {
    let (sql, args) = statement(projection().and_where(by_id(key)));
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    let actor: Expr = crate::invoice_repository::builder::auth_uid();
    let scope = Func::cust("concat")
        .arg(Expr::val("saved-job-views:"))
        .arg(actor.cast_as("text"));
    let hash = Func::cust("hashtextextended")
        .arg(scope)
        .arg(Expr::val(0_i64));
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn insert(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    json: String,
) -> Result<()> {
    let mut q = Query::insert();
    q.into_table(WRITE)
        .columns(["id", "user_id", "name", "filters"])
        .values([
            uuid(key),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(name.to_owned()),
            filters(json),
        ])
        .map_err(|_| INVALID)?;
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    json: String,
    current: i32,
    next: i32,
    now: String,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(WRITE)
            .value("name", name.to_owned())
            .value("filters", filters(json))
            .value("version", next)
            .value(
                "updated_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(by_id(key))
            .and_where(Expr::col("version").eq(current)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn locked_version(db: &mut PgConnection, key: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(WRITE)
            .and_where(by_id(key))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn remove(db: &mut PgConnection, key: &str, version: i32) -> Result<bool> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(WRITE)
            .and_where(by_id(key))
            .and_where(Expr::col("version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable local lum_saved_dao database with actor-scoped market views"]
async fn saved_filter_round_trip() {
    use sqlx::{Connection, postgres::PgConnectOptions};
    let path = std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET").unwrap();
    let options = PgConnectOptions::new()
        .socket(path)
        .database("lum_saved_dao");
    let mut conn = PgConnection::connect_with(&options).await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    let key = "49de9a07-ece4-4775-ac6e-a9a49831b19a";
    let name = "O'Brien – 50%";
    lock(&mut tx).await.unwrap();
    assert!(get(&mut tx, key).await.unwrap().is_none());
    insert(&mut tx, key, name, r#"{"city":"Köln"}"#.into())
        .await
        .unwrap();
    let row = list(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.0 == key)
        .unwrap();
    assert_eq!(row.1, name);
    assert_eq!(super::render(row).unwrap()["filters"]["city"], "Köln");
    let now = jiff::Timestamp::now().to_string();
    assert!(
        !update(&mut tx, key, "stale", "{}".into(), 0, 1, now.clone())
            .await
            .unwrap()
    );
    assert!(
        update(&mut tx, key, "neu", "{}".into(), 1, 2, now)
            .await
            .unwrap()
    );
    assert_eq!(locked_version(&mut tx, key).await.unwrap(), Some(2));
    assert!(!remove(&mut tx, key, 1).await.unwrap());
    assert!(remove(&mut tx, key, 2).await.unwrap());
    assert!(get(&mut tx, key).await.unwrap().is_none());
    tx.rollback().await.unwrap();
}
