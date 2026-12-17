use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use serde_json::Value;

pub(super) async fn lock_entry(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<(i32, bool, bool)>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("state_revision").cast_as("int"))
            .expr(Expr::col("archived_at").is_not_null())
            .expr(Expr::col("deleted_at").is_not_null())
            .from(("private", "path_port_entries"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn latest(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<(i32, String, String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("revision").cast_as("int"))
            .columns(["title", "body"])
            .expr(Expr::col("reflection").cast_as("text"))
            .from(("private", "path_port_revisions"))
            .and_where(Expr::col("entry_id").eq(uuid(id)))
            .order_by("revision", sea_query::Order::Desc)
            .limit(1),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn delete_revisions(db: &mut PgConnection, id: &str) -> Result<()> {
    let (s, a) = statement(
        Query::delete()
            .from_table(("private", "path_port_revisions"))
            .and_where(Expr::col("entry_id").eq(uuid(id))),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn archive(db: &mut PgConnection, id: &str, state: i32, at: &str) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "path_port_entries"))
            .values([
                (
                    "archived_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                ),
                ("state_revision", Expr::val(state)),
            ])
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn restore(db: &mut PgConnection, id: &str, state: i32) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "path_port_entries"))
            .values([
                ("archived_at", Expr::Constant(Option::<String>::None.into())),
                ("state_revision", Expr::val(state)),
            ])
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn tombstone(db: &mut PgConnection, id: &str, state: i32, at: &str) -> Result<()> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "path_port_entries"))
            .values([
                (
                    "deleted_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                ),
                ("archived_at", Expr::Constant(Option::<String>::None.into())),
                ("state_revision", Expr::val(state)),
            ])
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}

pub(super) async fn evidence_versions(
    db: &mut PgConnection,
    id: &str,
    rev: i32,
) -> Result<Vec<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("version_id").cast_as("text"))
            .from(("private", "path_port_evidence"))
            .and_where(Expr::col("entry_id").eq(uuid(id)))
            .and_where(Expr::col("revision").eq(rev)),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
pub(super) async fn file_owned(db: &mut PgConnection, file: &str) -> Result<bool> {
    let sub = Query::select()
        .column("id")
        .from(("private", "paths_files"))
        .and_where(Expr::col("id").eq(uuid(file)))
        .and_where(Expr::col("owner_id").eq(sea_query::Func::cust("auth.uid")))
        .take();
    let (s, a) = statement(Query::select().expr(Expr::exists(sub)));
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
pub(super) async fn insert_revision(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    title: &str,
    body: &str,
    reflection: &Value,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "path_port_revisions"))
            .columns(["entry_id", "revision", "title", "body", "reflection"])
            .values_panic([
                uuid(id),
                Expr::val(revision),
                Expr::val(title),
                Expr::val(body),
                Expr::val(reflection.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn insert_link(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    file: &str,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "path_port_evidence"))
            .columns(["entry_id", "revision", "version_id"])
            .values_panic([
                uuid(id),
                Expr::val(revision),
                uuid(file),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn share_existing(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    run: &str,
    teacher: &str,
) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("id").cast_as("text"))
            .from(("private", "path_port_shares"))
            .and_where(Expr::col("entry_id").eq(uuid(id)))
            .and_where(Expr::col("revision").eq(revision))
            .and_where(Expr::col("course_id").eq(uuid(run)))
            .and_where(Expr::col("teacher_id").eq(uuid(teacher)))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn insert_share(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    run: &str,
    teacher: &str,
) -> Result<String> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "path_port_shares"))
            .columns(["entry_id", "revision", "course_id", "teacher_id"])
            .values_panic([
                uuid(id),
                Expr::val(revision),
                uuid(run),
                uuid(teacher),
            ])
            .returning(Query::returning().expr(Expr::col("id").cast_as("text"))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}

pub(super) async fn revoke_all(db: &mut PgConnection, key: &str, at: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "path_port_shares"))
            .value(
                "revoked_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("entry_id").eq(uuid(key)))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn at_quota(
    db: &mut PgConnection,
    entry: Option<&str>,
    limit: i64,
) -> Result<bool> {
    if limit <= 0 {
        return Ok(true);
    }
    let table = if entry.is_some() {
        "path_port_shares"
    } else {
        "paths_entries"
    };
    let mut query = Query::select();
    query
        .expr(Expr::Constant(1.into()))
        .from(("private", table))
        .limit(1)
        .offset((limit - 1) as u64);
    if let Some(key) = entry {
        query.and_where(Expr::col("entry_id").eq(uuid(key)));
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn create(
    db: &mut PgConnection,
    key: &str,
) -> std::result::Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "path_port_entries"))
            .columns(["id", "owner_id"])
            .values_panic([uuid(key), sea_query::Func::cust("auth.uid").into()]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn copy_evidence(
    db: &mut PgConnection,
    key: &str,
    previous: i32,
    next: i32,
    excluded: Option<&str>,
) -> Result<()> {
    let mut select = Query::select();
    select
        .column("entry_id")
        .expr(Expr::val(next))
        .column("version_id")
        .from(("private", "path_port_evidence"))
        .and_where(Expr::col("entry_id").eq(uuid(key)))
        .and_where(Expr::col("revision").eq(previous));
    if let Some(excluded) = excluded {
        select.and_where(
            Expr::col("version_id")
                .ne(uuid(excluded))
                .or(Expr::col("version_id").is_null()),
        );
    } else {
        select.and_where(Expr::col("version_id").is_not_null());
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "path_port_evidence"))
            .columns(["entry_id", "revision", "version_id"])
            .select_from(select)
            .expect("fixed evidence projection"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn share_allowed(db: &mut PgConnection, run: &str, teacher: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column(("l", "run"))
            .from_as(("private", "paths_learners"), "l")
            .join_as(
                sea_query::JoinType::Join,
                ("private", "paths_teachers"),
                "t",
                Expr::col(("l", "run")).equals(("t", "run")),
            )
            .and_where(Expr::col(("l", "learner")).eq(sea_query::Func::cust("auth.uid")))
            .and_where(Expr::col(("t", "teacher")).ne(sea_query::Func::cust("auth.uid")))
            .and_where(Expr::col(("l", "run")).eq(uuid(run)))
            .and_where(Expr::col(("t", "teacher")).eq(uuid(teacher))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn premium(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "paths_course_access"))
            .and_where(Expr::col("premium")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn revoke(
    db: &mut PgConnection,
    key: &str,
    entry: &str,
    at: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "path_port_shares"))
            .value(
                "revoked_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("entry_id").eq(uuid(entry)))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}

pub(super) async fn revoked(db: &mut PgConnection, key: &str, entry: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "path_port_shares"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("entry_id").eq(uuid(entry)))
            .and_where(Expr::col("revoked_at").is_not_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
