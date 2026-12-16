use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};

pub(super) async fn scope(db: &mut PgConnection) -> Result<Option<(String, Option<bool>, String)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["edition", "premium", "title"])
            .from(("private", "academy_chat_course")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) enum Gate {
    Run,
    Platform,
    Organisation,
    Premium,
    Installation,
}
pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<()> {
    let (table, column, lock) = match gate {
        Gate::Run => ("academy_chat_open_run", "id", LockType::NoKeyUpdate),
        Gate::Platform => ("academy_chat_open_platform", "enabled", LockType::Share),
        Gate::Organisation => ("academy_chat_open_organisation", "id", LockType::Share),
        Gate::Premium => (
            "academy_chat_open_premium",
            "organisation_id",
            LockType::Share,
        ),
        Gate::Installation => (
            "academy_chat_open_installation",
            "installation_id",
            LockType::Share,
        ),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", table))
            .lock(lock),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_chat_open_actor"))
            .lock_shared(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn advisory(db: &mut PgConnection, course: &str) -> Result<()> {
    let hash = Func::cust("pg_catalog.hashtextextended")
        .arg(format!("participant-course:{course}"))
        .arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn lock_room(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_chat_open_room"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn member(db: &mut PgConnection) -> Result<bool> {
    let select = Query::select()
        .column("user_id")
        .from(("private", "academy_chat_open_members"))
        .and_where(Expr::col("user_id").eq(Func::cust("auth.uid")))
        .and_where(Expr::col("removed_at").is_null())
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn create_room(
    db: &mut PgConnection,
    course: &str,
    title: String,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_chat_open_room"))
            .columns(["kind", "title", "owner_id", "course_run_id"])
            .values_panic([
                Expr::Constant("participant_course".into()),
                Expr::val(title),
                Func::cust("auth.uid").into(),
                uuid(course),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn audit(db: &mut PgConnection, room: &str, details: String) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_CHAT_OPEN_AUDIT)
        .bind(room)
        .bind(details)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn open_seed(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "declare academy_chat_seed_cursor no scroll cursor for
        select user_id::text from private.academy_chat_seed order by user_id",
    )
    .persistent(false)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn seed_batch(db: &mut PgConnection) -> Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("fetch forward 256 from academy_chat_seed_cursor")
            .persistent(false)
            .fetch_all(db)
            .await?,
    )
}

pub(super) async fn close_seed(db: &mut PgConnection) -> Result<()> {
    sqlx::query("close academy_chat_seed_cursor")
        .persistent(false)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn add_members(
    db: &mut PgConnection,
    room: &str,
    actor: &str,
    ids: &[String],
    assigned: bool,
) -> Result<()> {
    let mut members = Query::insert();
    members
        .into_table(("private", "academy_chat_open_members"))
        .columns(["room_id", "user_id"]);
    let mut origins = Query::insert();
    origins
        .into_table(("private", "academy_chat_open_origins"))
        .columns(["room_id", "user_id", "manual", "assignment"]);
    for id in ids {
        members.values_panic([uuid(room), uuid(id)]);
        origins.values_panic([
            uuid(room),
            uuid(id),
            Expr::val(id == actor),
            Expr::val(assigned),
        ]);
    }
    let count = ids.len() as u64;
    let (sql, args) = statement(&members);
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != count
    {
        return Err(DENIED);
    }
    let (sql, args) = statement(&origins);
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != count
    {
        return Err(DENIED);
    }
    Ok(())
}
