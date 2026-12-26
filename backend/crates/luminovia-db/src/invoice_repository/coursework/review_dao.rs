use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    ordered_rows,
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, LockType, Order, Query, WithQuery,
};
use sqlx::Row;
fn instant(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn files(
    db: &mut PgConnection,
    cursor: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .column("original_name")
        .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
        .expr_as(text("created_at"), "created_at")
        .columns(["participant", "own"])
        .from_as(("private", "coursework_files"), "f")
        .and_where(Expr::col("status").eq("clean"));
    if let Some((at, key)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")])
                .lt(Expr::tuple([instant(at), uuid(&key)])),
        );
    }
    let (s, a) = statement(
        q.order_by(("f", "created_at"), Order::Desc)
            .order_by(("f", "id"), Order::Desc)
            .limit(51),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn review(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col("version").cast_as("int"))
            .from(("private", "coursework_reviews"))
            .and_where(Expr::col("attempt_id").eq(uuid(key))),
    );
    let head = ordered_rows::number(db, sqlx::query_with(s, a)).await?;
    let same_user = Expr::col(("a", "team_id"))
        .is_null()
        .and(Expr::col(("l", "team_id")).is_null())
        .and(Expr::col(("l", "user_id")).equals(("a", "user_id")));
    let later = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "coursework_attempts"), "l")
        .and_where(Expr::col(("l", "attempt_no")).gt(Expr::col(("a", "attempt_no"))))
        .and_where(
            Expr::col(("l", "team_id"))
                .equals(("a", "team_id"))
                .or(same_user),
        )
        .take();
    let mut q = Query::select();
    for field in ["user_id", "team_id", "team_rubric", "rubric"] {
        q.expr_as(Expr::col(("a", field)).cast_as("text"), field);
    }
    q.columns([
        ("a", "mine"),
        ("a", "assignment_version"),
        ("a", "current_member"),
        ("r", "version"),
        ("r", "state"),
        ("r", "feedback"),
        ("r", "private_note"),
    ])
    .expr_as(Expr::col(("r", "scores")).cast_as("text"), "scores")
    .expr_as(Expr::exists(later), "later")
    .from_as(("private", "coursework_attempts"), "a")
    .join_as(
        JoinType::LeftJoin,
        ("private", "coursework_reviews"),
        "r",
        Expr::col(("r", "attempt_id"))
            .equals(("a", "id"))
            .and(Expr::col(("r", "version")).eq(head)),
    )
    .and_where(Expr::col(("a", "id")).eq(uuid(key)));
    let (s, a) = statement(&q);
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn reviews_batch(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<std::collections::HashMap<String, PgRow>> {
    use sea_query::Func;
    if keys.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let (hs, ha) = statement(
        Query::select()
            .expr_as(text("attempt_id"), "attempt_id")
            .expr_as(Func::max(Expr::col("version").cast_as("int")), "head")
            .from(("private", "coursework_reviews"))
            .and_where(uuid_set("attempt_id", &key_refs))
            .group_by_col("attempt_id"),
    );
    let heads: std::collections::HashMap<String, i32> =
        sqlx::query_as_with::<_, (String, i32), _>(hs, ha)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect();

    let (head_keys, head_vals): (Vec<String>, Vec<i32>) = heads.into_iter().unzip();
    let pairs = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(head_keys).cast_as("text[]").cast_as("uuid[]")),
            "attempt_id",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(head_vals).cast_as("int4[]")),
            "head_version",
        )
        .take();

    let same_user = Expr::col(("a", "team_id"))
        .is_null()
        .and(Expr::col(("l", "team_id")).is_null())
        .and(Expr::col(("l", "user_id")).equals(("a", "user_id")));
    let later = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "coursework_attempts"), "l")
        .and_where(Expr::col(("l", "attempt_no")).gt(Expr::col(("a", "attempt_no"))))
        .and_where(
            Expr::col(("l", "team_id"))
                .equals(("a", "team_id"))
                .or(same_user),
        )
        .take();
    let mut q = Query::select();
    q.expr_as(Expr::col(("a", "id")).cast_as("text"), "attempt_id");
    for field in ["user_id", "team_id", "team_rubric", "rubric"] {
        q.expr_as(Expr::col(("a", field)).cast_as("text"), field);
    }
    q.columns([
        ("a", "mine"),
        ("a", "assignment_version"),
        ("a", "current_member"),
        ("r", "version"),
        ("r", "state"),
        ("r", "feedback"),
        ("r", "private_note"),
    ])
    .expr_as(Expr::col(("r", "scores")).cast_as("text"), "scores")
    .expr_as(Expr::exists(later), "later")
    .from_as(("private", "coursework_attempts"), "a")
    .join_subquery(
        JoinType::LeftJoin,
        pairs,
        "h",
        Expr::col(("h", "attempt_id")).equals(("a", "id")),
    )
    .join_as(
        JoinType::LeftJoin,
        ("private", "coursework_reviews"),
        "r",
        Expr::col(("r", "attempt_id"))
            .equals(("a", "id"))
            .and(Expr::col(("r", "version")).equals(("h", "head_version"))),
    )
    .and_where(
        Expr::col(("a", "id")).eq(sea_query::extension::postgres::PgFunc::any(
            Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]"),
        )),
    );
    let (s, a) = statement(&q);
    let rows = sqlx::query_with(s, a).fetch_all(&mut *db).await?;
    let mut map = std::collections::HashMap::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("attempt_id")?;
        map.insert(id, row);
    }
    Ok(map)
}
pub(super) async fn subjects(db: &mut PgConnection, team: &str) -> Result<Vec<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("user_id"))
            .from(("private", "coursework_members"))
            .and_where(Expr::col("team_id").eq(uuid(team)))
            .and_where(Expr::col("status").is_not_null())
            .order_by("user_id", Order::Asc),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
pub(super) async fn refresh(
    db: &mut PgConnection,
    key: &str,
    subjects: &[String],
    at: String,
) -> Result<Vec<String>> {
    let mut recipients = CommonTableExpression::new();
    recipients
        .table_name("recipients")
        .materialized(true)
        .query(
            Query::select()
                .expr_as(Expr::col("id"), "recipient_id")
                .from(("private", "cw_assign_notifications"))
                .and_where(uuid_set("user_id", subjects))
                .and_where(Expr::col("resource_id").eq(uuid(key)))
                .order_by("user_id", Order::Asc)
                .order_by("id", Order::Asc)
                .lock(LockType::Update)
                .take(),
        );
    let mut update = Query::update();
    update
        .table(("private", "cw_assign_notifications"))
        .value("created_at", instant(at))
        .value("read_at", Expr::Constant(Option::<String>::None.into()))
        .from("recipients")
        .and_where(Expr::col("id").equals(("recipients", "recipient_id")))
        .returning(Query::returning().expr(text("user_id")));
    let mut q = WithQuery::new();
    q.cte(recipients).query(update);
    let (s, a) = statement(&q);
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
