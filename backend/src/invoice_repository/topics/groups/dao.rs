use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::PgConnection;

pub(super) async fn candidates(db: &mut PgConnection, include: bool) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from_as(("private", "topics_candidates"), "c")
            .and_where(Expr::col("staff").or(Expr::val(include).and(Expr::col("participant"))))
            .order_by(("c", "id"), Order::Asc)
            .limit(102),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn insert_room(
    db: &mut PgConnection,
    kind: &str,
    title: &str,
    run: Option<&str>,
    restricted: bool,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "topics_write_new"))
            .columns([
                "kind",
                "title",
                "course_run_id",
                "owner_id",
                "invitation_only",
            ])
            .values_panic([
                Expr::val(kind.to_owned()),
                Expr::val(title.to_owned()),
                Expr::val(run.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                Func::cust("auth.uid").into(),
                Expr::val(restricted),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn add_members(db: &mut PgConnection, room: &str, ids: &[String]) -> Result<()> {
    let members = Query::select()
        .expr(uuid(room))
        .expr(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]")),
        )
        .take();
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "topics_write_initial"))
            .columns(["room_id", "user_id"])
            .select_from(members)
            .expect("fixed member projection"),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn member_exists(db: &mut PgConnection, room: &str, user: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_grants"))
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("user_id").eq(uuid(user))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn candidate(db: &mut PgConnection, user: &str, course: bool) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_candidates"))
            .and_where(Expr::col("id").eq(uuid(user)))
            .and_where(Expr::col("staff").or(Expr::val(course).and(Expr::col("participant")))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn manage_member(
    db: &mut PgConnection,
    room: &str,
    user: &str,
    remove: bool,
    at: &str,
) -> Result<u64> {
    let mut q = if remove {
        Query::update()
            .table(("private", "topics_write_members"))
            .value(
                "removed_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("removed_at").is_null())
            .take()
    } else {
        Query::update()
            .table(("private", "topics_write_members"))
            .values([
                ("removed_at", Expr::Constant(Option::<String>::None.into())),
                (
                    "joined_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                ),
            ])
            .take()
    };
    let (s, a) = statement(
        q.and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("user_id").eq(uuid(user))),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub(super) async fn invite(
    db: &mut PgConnection,
    room: &str,
    ids: &[String],
    at: &str,
) -> Result<()> {
    let selected = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "invitee",
        )
        .take();
    let invitations = Query::select()
        .expr(uuid(room))
        .expr(Func::cust("auth.uid"))
        .column("invitee")
        .expr(Expr::Constant("pending".into()))
        .expr(
            Expr::val(at.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .expr(Expr::Constant(Option::<String>::None.into()))
        .from_subquery(selected, "selected")
        .and_where(Expr::col("invitee").ne(Func::cust("auth.uid")))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "topics_write_invite"))
            .columns([
                "room_id",
                "inviter_id",
                "invitee_id",
                "status",
                "created_at",
                "decided_at",
            ])
            .select_from(invitations)
            .expect("fixed invitation projection"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn course_run(db: &mut PgConnection, job: &str) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("course_run_id").cast_as("text"))
            .from(("private", "topics_courses"))
            .and_where(Expr::col("id").eq(uuid(job)))
            .and_where(Expr::col("course_run_id").is_not_null()),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn roster(db: &mut PgConnection, run: &str, limit: i64) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .from(("private", "topics_roster"))
            .and_where(Expr::col("id").eq(uuid(run)))
            .limit(limit as u64),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn room(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<(String, Option<String>)>> {
    let (s, a) = statement(
        Query::select()
            .column("kind")
            .expr(Expr::col("owner_id").cast_as("text"))
            .from(("private", "topics_rooms"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn insert_member(db: &mut PgConnection, room: &str, user: &str) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "topics_write_members"))
            .columns(["room_id", "user_id"])
            .values_panic([uuid(room), uuid(user)]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}

pub(super) async fn origins(
    db: &mut PgConnection,
    room: &str,
    members: &[String],
    manual: &[String],
    assigned: &[String],
) -> Result<()> {
    // Compute both independent membership flags in Rust. Expand three equal-length
    // arrays in one statement, even for rosters larger than the parameter limit.
    let flags = |users: &[String]| {
        let keys: std::collections::HashSet<_> = users.iter().collect();
        let data: Vec<bool> = members.iter().map(|id| keys.contains(id)).collect();
        Func::cust("pg_catalog.unnest").arg(Expr::val(data).cast_as("boolean[]"))
    };
    let selected = Query::select()
        .expr(uuid(room))
        .expr(
            Func::cust("pg_catalog.unnest").arg(
                Expr::val(members.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
        )
        .expr(flags(manual))
        .expr(flags(assigned))
        .expr(Expr::Constant(false.into()))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "topics_write_origins"))
            .columns(["room_id", "user_id", "manual", "assignment", "unknown"])
            .select_from(selected)
            .expect("fixed origins projection"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn origin(
    db: &mut PgConnection,
    room: &str,
    user: &str,
    manual: bool,
) -> Result<()> {
    let mut q = Query::update();
    q.table(("private", "topics_write_origins"))
        .value("manual", manual)
        .value("unknown", false)
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .and_where(Expr::col("user_id").eq(uuid(user)));
    if !manual {
        q.value("assignment", false);
    }
    let (sql, args) = statement(&q);
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "topics_write_origins"))
                .columns(["room_id", "user_id", "manual", "assignment", "unknown"])
                .values_panic([
                    uuid(room),
                    uuid(user),
                    Expr::val(manual),
                    Expr::val(false),
                    Expr::val(false),
                ]),
        );
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}
