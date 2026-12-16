use super::super::{DENIED, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn lock_organisation(db: &mut PgConnection, enabled: bool) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_role_organisation"))
            .and_where(Expr::val(!enabled).or(Expr::col("archived_at").is_null()))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn lock_member(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_role_member"))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn lock_roles(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_role_role_lock"))
            .order_by("role", sea_query::Order::Asc)
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}
pub(super) async fn delegation_version(db: &mut PgConnection, grant: bool) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_delegation"))
            .and_where(Expr::col("enabled").eq(true).or(Expr::val(grant)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn create_participant_link(
    db: &mut PgConnection,
    actor: &str,
    expires: &str,
    request: &str,
) -> Result<String> {
    let rows = Query::select()
        .column("organisation_id")
        .expr(uuid(actor))
        .expr(uuid(request))
        .column("luminovia_user_id")
        .column("id")
        .expr(Expr::Constant("accepted".into()))
        .expr(
            Expr::val(expires.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .from(("private", "academy_role_target"))
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "academy_role_participant_link"))
        .columns([
            "organisation_id",
            "requested_by",
            "request_id",
            "luminovia_user_id",
            "target_user_id",
            "status",
            "expires_at",
        ])
        .select_from(rows)
        .map_err(|_| super::super::INVALID)?;
    let (sql, args) = statement(insert.returning(Query::returning().expr(text("id"))));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn participant_version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_participant"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn active_participant_version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_participant"))
            .and_where(Expr::col("status").eq(Expr::Constant("active".into())))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

use crate::invoice_repository::business_activity as journal;

pub(super) async fn audit(
    db: &mut PgConnection,
    actor: &str,
    member: &str,
    details: String,
) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_ROLE_AUDIT)
        .bind(actor)
        .bind(member)
        .bind(details)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn grant_assignment(db: &mut PgConnection) -> Result<()> {
    sqlx::query(journal::CREATED_ACADEMY_ROLE_ASSIGNMENT)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn grant_client(db: &mut PgConnection) -> Result<()> {
    if sqlx::query(journal::REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        sqlx::query(journal::CREATED_ACADEMY_ROLE_CLIENT)
            .execute(db)
            .await?;
    }
    Ok(())
}
pub(super) async fn create_delegation(db: &mut PgConnection, actor: &str) -> Result<bool> {
    Ok(sqlx::query(journal::CREATED_ACADEMY_ROLE_DELEGATION)
        .bind(actor)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn update_delegation(
    db: &mut PgConnection,
    actor: &str,
    grant: bool,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    let sql = if grant {
        journal::UPDATED_ACADEMY_ROLE_DELEGATION
    } else {
        journal::UPDATED_ACADEMY_ROLE_DELEGATION_2
    };
    Ok(sqlx::query(sql)
        .bind(actor)
        .bind(next)
        .bind(prior)
        .bind(now)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn update_participant(
    db: &mut PgConnection,
    link: &str,
    actor: &str,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    Ok(sqlx::query(journal::UPDATED_ACADEMY_ROLE_PARTICIPANT)
        .bind(link)
        .bind(actor)
        .bind(next)
        .bind(prior)
        .bind(now)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn create_participant(
    db: &mut PgConnection,
    link: &str,
    actor: &str,
    now: String,
) -> Result<bool> {
    Ok(sqlx::query(journal::CREATED_ACADEMY_ROLE_PARTICIPANT)
        .bind(link)
        .bind(actor)
        .bind(now)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn revoke_client(db: &mut PgConnection, now: String) -> Result<()> {
    sqlx::query(journal::REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT_2)
        .bind(now)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn revoke_participant(
    db: &mut PgConnection,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    Ok(sqlx::query(journal::UPDATED_ACADEMY_ROLE_PARTICIPANT_2)
        .bind(next)
        .bind(prior)
        .bind(now)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn revoke_enrolments(db: &mut PgConnection, now: String) -> Result<()> {
    sqlx::query(journal::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS)
        .bind(now)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn revoke_assignment(db: &mut PgConnection) -> Result<()> {
    sqlx::query(journal::DELETED_ACADEMY_ROLE_ASSIGNMENT)
        .execute(db)
        .await?;
    Ok(())
}
