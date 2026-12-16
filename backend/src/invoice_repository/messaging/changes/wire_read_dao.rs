//! Queries for direct rooms, general chat, settings and retention.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) async fn actor(
    db: &mut PgConnection,
    peer: &str,
) -> Result<Option<String>, sqlx::Error> {
    let contacts = Query::select()
        .from(("private", "messaging_contacts"))
        .and_where(Expr::col("id").eq(uuid(peer)))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr(Func::cust("auth.uid").cast_as("text"))
            .and_where(Expr::exists(contacts)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn existing(
    db: &mut PgConnection,
    pair: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "messaging_write_dm"))
            .and_where(Expr::col("dm_key").eq(pair)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn direct_room(db: &mut PgConnection, pair: &str) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "messaging_write_dm"))
            .columns(["kind", "dm_key"])
            .values_panic([Expr::Constant("dm".into()), Expr::val(pair)])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn pair_members(
    db: &mut PgConnection,
    room: &str,
    peer: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "messaging_write_pair"))
            .columns(["room_id", "user_id"])
            .values_panic([uuid(room), Func::cust("auth.uid").into()])
            .values_panic([uuid(room), uuid(peer)]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn general_allowed(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let roles = Query::select()
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in([
            Expr::Constant("owner".into()),
            Expr::Constant("admin".into()),
            Expr::Constant("lecturer".into()),
            Expr::Constant("senior_lecturer".into()),
        ]))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(roles)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn general_room(db: &mut PgConnection) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "messaging_write_general"))
            .columns(["kind", "title"])
            .values_panic([
                Expr::Constant("general".into()),
                Expr::val("Luminovia · Dozierende / Lecturers"),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn restore_member(
    db: &mut PgConnection,
    room: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "messaging_write_lounge"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn add_member(db: &mut PgConnection, room: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "messaging_write_lounge"))
            .columns(["room_id", "user_id"])
            .values_panic([uuid(room), Func::cust("auth.uid").into()]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn settings(
    db: &mut PgConnection,
    room: &str,
    title: &str,
    description: &str,
    next: i32,
    current: i32,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "messaging_write_settings"))
            .values([
                ("title", Expr::val(title)),
                ("description", Expr::val(description)),
                ("settings_version", Expr::val(next)),
            ])
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("settings_version").eq(current))
            .returning(Query::returning().columns(["id"])),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn retention(
    db: &mut PgConnection,
    room: Option<&str>,
    hours: Option<i32>,
    next: i32,
    version: i32,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = if let Some(room) = room {
        statement(
            Query::update()
                .table(("private", "messaging_write_retention"))
                .values([
                    ("retention_hours", Expr::val(hours)),
                    ("retention_version", Expr::val(next)),
                ])
                .and_where(Expr::col("id").eq(uuid(room)))
                .and_where(Expr::col("retention_version").eq(version)),
        )
    } else {
        statement(
            Query::update()
                .table(("private", "messaging_write_default"))
                .values([("hours", Expr::val(hours)), ("version", Expr::val(next))])
                .and_where(Expr::col("version").eq(version)),
        )
    };
    sqlx::query_with(sql, args).execute(db).await
}
