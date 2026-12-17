//! Queries for the integration worker's scoped transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Query, WithQuery,
};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) async fn key_lock(
    db: &mut PgConnection,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col("window_requests").cast_as("integer"),
                "window_requests",
            )
            .expr_as(text("window_started_at"), "window_started_at")
            .from(("private", "ciw_key"))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn charge(
    db: &mut PgConnection,
    start: String,
    next: i32,
    used: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ciw_key"))
            .value(
                "window_started_at",
                Expr::val(start).cast_as("text").cast_as("timestamptz"),
            )
            .value("window_requests", next)
            .value(
                "last_used_at",
                Expr::val(used).cast_as("text").cast_as("timestamptz"),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn rooms(db: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "ciw_rooms"))
            .order_by(("ciw_rooms", "id"), sea_query::Order::Asc)
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

fn grant_rooms_query(rooms: &[String], user: &str, joined: String) -> WithQuery {
    // Match enrolments::chat's assignment provenance. A live manual grant
    // survives enrolment. A reactivated member starts with assignment only.
    let target_rows = Query::select()
        .expr_as(Expr::col(("r", "r")), "room_id")
        .expr_as(
            Expr::col(("m", "room_id"))
                .is_not_null()
                .and(Expr::col(("m", "removed_at")).is_null()),
            "live",
        )
        .from_function(
            Func::cust("pg_catalog.unnest").arg(
                Expr::val(rooms.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
            "r",
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "ciw_members"),
            "m",
            Expr::col(("m", "room_id")).equals(("r", "r")),
        )
        .take();
    let mut target_rooms = CommonTableExpression::new();
    target_rooms.table_name("target_rooms").query(target_rows);

    let origin_rows = Query::select()
        .column("room_id")
        .expr(uuid(user))
        .expr(Expr::Constant(true.into()))
        .column("live")
        .from("target_rooms")
        .take();
    let upsert_origins_stmt = Query::insert()
        .into_table(("private", "ciw_origins"))
        .columns(["room_id", "user_id", "assignment", "unknown"])
        .select_from(origin_rows)
        .expect("fixed ciw_origins projection")
        .on_conflict(
            OnConflict::columns(["room_id", "user_id"])
                .value("assignment", Expr::Constant(true.into()))
                .value(
                    "manual",
                    Expr::col(("ciw_origins", "manual")).and(Expr::col(("excluded", "unknown"))),
                )
                .value(
                    "unknown",
                    Expr::col(("ciw_origins", "unknown")).and(Expr::col(("excluded", "unknown"))),
                )
                .to_owned(),
        )
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    let mut upsert_origins = CommonTableExpression::new();
    upsert_origins
        .table_name("upsert_origins")
        .query(upsert_origins_stmt);

    let member_rows = Query::select()
        .column("room_id")
        .expr(uuid(user))
        .from("target_rooms")
        .take();
    let upsert_members = Query::insert()
        .into_table(("private", "ciw_members"))
        .columns(["room_id", "user_id"])
        .select_from(member_rows)
        .expect("fixed ciw_members projection")
        .on_conflict(
            OnConflict::columns(["room_id", "user_id"])
                .value(
                    "joined_at",
                    Expr::val(joined).cast_as("text").cast_as("timestamptz"),
                )
                .value("removed_at", Expr::Constant(Option::<String>::None.into()))
                .to_owned(),
        )
        .take();

    let mut query = WithQuery::new();
    query
        .cte(target_rooms)
        .cte(upsert_origins)
        .query(upsert_members);
    query
}

pub(super) async fn grant_rooms(
    db: &mut PgConnection,
    rooms: &[String],
    user: &str,
    joined: String,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&grant_rooms_query(rooms, user, joined));
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn index(
    db: &mut PgConnection,
    after: Option<&str>,
    limit: u8,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["title", "time_zone"])
        .from(("private", "ciw_index"));
    if let Some(cursor) = after {
        q.and_where(Expr::col("id").gt(uuid(cursor)));
    }
    let (sql, args) = statement(
        q.order_by(("ciw_index", "id"), sea_query::Order::Asc)
            .limit(u64::from(limit) + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn report(db: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val("session").cast_as("text"))
            .from(("private", "ciw_sessions"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .expr(text("status"))
                    .from(("private", "ciw_report"))
                    .take(),
            ),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_rooms_query_batches_origins_and_members_in_one_statement() {
        let rooms = vec![
            "00000000-0000-0000-0000-000000000001".to_owned(),
            "00000000-0000-0000-0000-000000000002".to_owned(),
        ];
        let (sql, args) = statement(&grant_rooms_query(
            &rooms,
            "00000000-0000-0000-0000-000000000003",
            "2026-01-01T00:00:00Z".to_owned(),
        ));
        let sql = sql.0.as_str();
        assert!(sql.contains(r#"WITH "target_rooms" AS"#));
        assert!(sql.contains(r#"pg_catalog.unnest"#));
        assert!(sql.contains(r#"LEFT JOIN "private"."ciw_members" AS "m""#));
        assert!(sql.contains(r#"INTO "private"."ciw_origins""#));
        assert!(sql.contains(r#"ON CONFLICT ("room_id", "user_id") DO UPDATE"#));
        assert!(sql.contains(r#""ciw_origins"."manual" AND "excluded"."unknown""#));
        assert!(sql.contains(r#"INTO "private"."ciw_members""#), "{sql}");
        assert!(sql.contains(r#""removed_at" = NULL"#), "{sql}");
        assert_eq!(args.0.0.len(), 4);
    }
}
