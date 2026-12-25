use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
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
                crate::invoice_repository::builder::auth_uid(),
                uuid(token),
                Expr::val(hash),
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
                crate::invoice_repository::builder::auth_uid(),
                uuid(topic),
                uuid(key),
                Expr::val(checksum),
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

pub(super) async fn document_digest(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("v", "sha256"))
            .from_as(("private", "skill_write_doc"), "d")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "skill_write_clean"),
                "v",
                Expr::col(("v", "document_id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("v", "id")).eq(uuid(key)))
            .lock_with_tables(LockType::Share, ["d", "v"]),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn lock_evidence(
    db: &mut PgConnection,
    key: &str,
    user: &str,
    topic: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("d", "id"))
            .from_as(("private", "skill_write_doc"), "d")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "skill_proofs"),
                "e",
                Expr::col(("e", "document_id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("e", "id")).eq(uuid(key)))
            .and_where(Expr::col(("e", "user_id")).eq(uuid(user)))
            .and_where(Expr::col(("e", "topic_id")).eq(uuid(topic)))
            .lock_with_tables(LockType::Share, ["d"]),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

/// Arguments for recording a qualification attestation event.
pub(super) struct AttestationEventArgs<'a> {
    pub(super) user: &'a str,
    pub(super) topic: &'a str,
    pub(super) version: i32,
    pub(super) proof: Option<&'a str>,
    pub(super) verified: bool,
    pub(super) expiry: Option<&'a str>,
    pub(super) basis: &'a str,
}

pub(super) async fn attestation_event(
    db: &mut PgConnection,
    event: AttestationEventArgs<'_>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "skill_write_events"))
            .columns([
                "user_id",
                "topic_id",
                "actor_id",
                "action",
                "version",
                "evidence_id",
                "verified",
                "valid_until",
                "basis",
            ])
            .values_panic([
                uuid(event.user),
                uuid(event.topic),
                crate::invoice_repository::builder::auth_uid(),
                Expr::Constant("attest".into()),
                Expr::val(event.version),
                Expr::val(event.proof).cast_as("text").cast_as("uuid"),
                Expr::val(event.verified),
                Expr::val(event.expiry)
                    .cast_as("text")
                    .cast_as("timestamptz"),
                Expr::val(event.basis),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
