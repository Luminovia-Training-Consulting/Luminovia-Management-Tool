use super::{DENIED, PgConnection, Result, Scope, Upload};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::postgres::PgRow;

pub(super) enum Gate {
    Course,
    Company,
    Participant,
    Enrolment,
    Room,
    Member,
    Client,
    Session,
}
pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<()> {
    let (view, column, lock, required) = match gate {
        Gate::Course => (
            "academy_upload_lock_course",
            "id",
            LockType::NoKeyUpdate,
            true,
        ),
        Gate::Company => ("academy_upload_lock_company", "id", LockType::Share, true),
        Gate::Participant => (
            "academy_upload_lock_participant",
            "user_id",
            LockType::Share,
            false,
        ),
        Gate::Enrolment => (
            "academy_upload_lock_enrolment",
            "user_id",
            LockType::Share,
            false,
        ),
        Gate::Room => ("academy_upload_lock_room", "id", LockType::Share, true),
        Gate::Member => (
            "academy_upload_lock_member",
            "user_id",
            LockType::Share,
            true,
        ),
        Gate::Client => (
            "academy_upload_lock_client",
            "user_id",
            LockType::Share,
            false,
        ),
        Gate::Session => ("academy_upload_lock_session", "id", LockType::Share, true),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", view))
            .lock(lock),
    );
    if required {
        sqlx::query_with(sql, args)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    } else {
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn scope(db: &mut PgConnection, purpose: &str) -> Result<Scope> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("installed_release")
            .expr_as(text("room_id"), "room_id")
            .expr_as(text("session_id"), "session_id")
            .from(("private", "academy_upload_scope"))
            .and_where(Expr::col("purpose").eq(purpose.to_owned()))
            .and_where(Expr::col("internal").not()),
    );
    let (run, release, room, session) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(Scope {
        run,
        release,
        room,
        session,
    })
}

pub(super) async fn prior(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    for column in [
        "version_id",
        "document_id",
        "run_id",
        "session_id",
        "room_id",
        "status",
        "document_room",
        "kind",
        "scope",
    ] {
        q.expr_as(text(column), column);
    }
    let (sql, args) = statement(
        q.columns([
            "release_commit",
            "expected_sha256",
            "purpose",
            "available",
            "version",
            "original_name",
            "mime_type",
            "object_path",
            "sha256",
            "message_only",
            "current_version",
        ])
        .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
        .from(("private", "academy_upload_prior")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn intake(
    db: &mut PgConnection,
    version: &str,
    scope: Scope,
    u: Upload,
) -> Result<()> {
    let optional_uuid = |value: Option<String>| Expr::val(value).cast_as("text").cast_as("uuid");
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_upload_lock_intake"))
            .columns([
                "version_id",
                "run_id",
                "release_commit",
                "expected_sha256",
                "purpose",
                "session_id",
                "room_id",
            ])
            .values_panic([
                uuid(version),
                uuid(&scope.run),
                Expr::val(scope.release),
                Expr::val(u.digest),
                Expr::val(u.purpose),
                optional_uuid(scope.session),
                optional_uuid(scope.room),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
