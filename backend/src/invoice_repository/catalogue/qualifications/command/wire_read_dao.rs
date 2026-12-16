use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn target(user: &str, topic: &str) -> sea_query::Condition {
    sea_query::Condition::all()
        .add(Expr::col("user_id").eq(uuid(user)))
        .add(Expr::col("topic_id").eq(uuid(topic)))
}

pub(super) async fn topic(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("verified")
            .expr_as(text("valid_until"), "valid_until")
            .from(("private", "skill_write_topics"))
            .cond_where(target(user, topic))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn state(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
) -> Result<Option<(i32, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(text("evidence_id"), "evidence_id")
            .from(("private", "skill_write_state"))
            .cond_where(target(user, topic))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn request(
    db: &mut PgConnection,
    token: &str,
    hash: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "skill_write_requests"))
            .columns(["actor_id", "request_id", "request_hash"])
            .values_panic([
                Expr::from(Func::cust("auth.uid")).into(),
                uuid(token).into(),
                Expr::val(hash).into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn withdraw(
    db: &mut PgConnection,
    previous: &str,
    topic: &str,
    at: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "skill_write_proof"))
            .value(
                "withdrawn_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("id").eq(uuid(previous)))
            .and_where(Expr::col("topic_id").eq(uuid(topic)))
            .returning(Query::returning().column("id")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn proof(
    db: &mut PgConnection,
    topic: &str,
    key: &str,
    checksum: Option<String>,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "skill_write_proof"))
            .columns(["user_id", "topic_id", "document_version_id", "sha256"])
            .values_panic([
                Expr::from(Func::cust("auth.uid")).into(),
                uuid(topic).into(),
                uuid(key).into(),
                Expr::val(checksum).into(),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn verify(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
    verified: bool,
    expiry: Option<&str>,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "skill_write_topics"))
            .value("verified", verified)
            .value(
                "valid_until",
                Expr::val(expiry).cast_as("text").cast_as("timestamptz"),
            )
            .cond_where(target(user, topic))
            .returning(Query::returning().column("verified")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
