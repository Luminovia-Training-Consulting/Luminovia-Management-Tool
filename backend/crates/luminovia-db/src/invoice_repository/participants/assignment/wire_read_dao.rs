use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn courses() -> sea_query::SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
        .expr(Expr::col(("c", "status")).cast_as("text"))
        .columns([("c", "published"), ("c", "offered")])
        .from_as(("private", "participant_courses"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "participant_assign_runs"),
            "r",
            Expr::col(("r", "id")).equals(("c", "id")),
        )
        .order_by(("c", "id"), Order::Asc)
        .to_owned()
}

fn slots(runs: &[String]) -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("course_run_id"), "course_run_id")
        .expr_as(text("starts_at"), "starts_at")
        .from(("private", "participant_sessions"))
        .and_where(crate::invoice_repository::builder::uuid_set(
            "course_run_id",
            runs,
        ))
        .limit(super::LIMIT as u64)
        .to_owned()
}

fn rooms(run: &str) -> sea_query::SelectStatement {
    Query::select()
        .expr(text("id"))
        .from(("private", "participant_assign_rooms"))
        .and_where(Expr::col("course_run_id").eq(uuid(run)))
        .order_by("id", Order::Asc)
        .limit(super::LIMIT as u64)
        .lock_exclusive()
        .to_owned()
}

fn update_origin(room: &str, manual: bool, unknown: bool) -> sea_query::UpdateStatement {
    Query::update()
        .table(("private", "participant_assign_origins"))
        .value("assignment", Expr::Constant(true.into()))
        .value("manual", manual)
        .value("unknown", unknown)
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .to_owned()
}

fn insert_origin(room: &str, user: &str, active: bool) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(("private", "participant_assign_origins"))
        .columns(["room_id", "user_id", "assignment", "unknown"])
        .values_panic([
            uuid(room),
            uuid(user),
            Expr::Constant(true.into()),
            Expr::val(active),
        ])
        .to_owned()
}

fn update_member(room: &str, at: &str) -> sea_query::UpdateStatement {
    Query::update()
        .table(("private", "participant_assign_members"))
        .value("removed_at", Expr::Constant(Option::<String>::None.into()))
        .value(
            "joined_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .to_owned()
}

fn insert_member(room: &str, user: &str) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(("private", "participant_assign_members"))
        .columns(["room_id", "user_id"])
        .values_panic([uuid(room), uuid(user)])
        .to_owned()
}

pub(super) async fn read_courses(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&courses());
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn read_slots(
    db: &mut PgConnection,
    runs: &[String],
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(&slots(runs));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn lock_rooms(
    db: &mut PgConnection,
    run: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(&rooms(run));
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn save_origin(
    db: &mut PgConnection,
    room: &str,
    manual: bool,
    unknown: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&update_origin(room, manual, unknown));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn create_origin(
    db: &mut PgConnection,
    room: &str,
    user: &str,
    active: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&insert_origin(room, user, active));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn save_member(
    db: &mut PgConnection,
    room: &str,
    at: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&update_member(room, at));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn create_member(
    db: &mut PgConnection,
    room: &str,
    user: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&insert_member(room, user));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn membership(
    db: &mut PgConnection,
    room: &str,
    source: super::MembershipSource,
) -> Result<PgRow, sqlx::Error> {
    use sea_query::LockType;
    let (members, origins) = match source {
        super::MembershipSource::ParticipantAssignment => {
            ("participant_assign_members", "participant_assign_origins")
        }
        super::MembershipSource::PathwayEnrolment => ("path_enrol_chat", "path_enrol_origins"),
    };
    let seed = Query::select().expr(Expr::val(1)).take();
    let member = Query::select()
        .columns(["room_id", "removed_at"])
        .from(("private", members))
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .lock(LockType::Update)
        .take();
    let origin = Query::select()
        .columns(["room_id", "manual", "unknown"])
        .from(("private", origins))
        .and_where(Expr::col("room_id").eq(uuid(room)))
        .and_where(
            Expr::col(("m", "room_id"))
                .is_null()
                .or(Expr::col(("m", "room_id")).eq(uuid(room))),
        )
        .lock(LockType::Update)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("m", "room_id")).is_not_null(), "member_exists")
            .expr_as(Expr::col(("m", "removed_at")).is_null(), "active")
            .columns([("o", "manual"), ("o", "unknown")])
            .expr_as(Expr::col(("o", "room_id")).is_not_null(), "origin_exists")
            .from_subquery(seed, "seed")
            .join_lateral(JoinType::LeftJoin, member, "m", Expr::val(true))
            .join_lateral(JoinType::LeftJoin, origin, "o", Expr::val(true)),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_lock_and_writes_keep_scope_and_bind_values() {
        let key = "test-room";
        let (lock, _) = statement(&rooms(key));
        assert!(lock.0.contains("FOR UPDATE"));
        assert!(lock.0.contains("ORDER BY"));
        assert!(lock.0.contains("LIMIT"));
        for (sql, _) in [
            statement(&update_origin(key, true, false)),
            statement(&insert_origin(key, "test-user", true)),
            statement(&update_member(key, "test-time")),
            statement(&insert_member(key, "test-user")),
        ] {
            assert!(!sql.0.contains(key));
            assert!(!sql.0.contains("test-user"));
            assert!(!sql.0.contains("test-time"));
            assert!(sql.0.contains("$1"));
        }
    }
}
