use super::super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, extension::postgres::PgFunc};

pub(super) async fn teacher(db: &mut PgConnection, course: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("run")
            .from(("private", "paths_teachers"))
            .and_where(Expr::col("run").eq(uuid(course)))
            .and_where(Expr::col("teacher").eq(Func::cust("auth.uid"))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn shares(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "id")).cast_as("text"))
            .expr(Expr::col(("s", "entry_id")).cast_as("text"))
            .expr(Expr::col(("s", "revision")).cast_as("int"))
            .expr(Expr::col(("s", "shared_at")).cast_as("text"))
            .expr(Expr::col(("s", "revoked_at")).cast_as("text"))
            .columns([("s", "title"), ("s", "display_name")])
            .from_as(("private", "paths_shares"), "s")
            .and_where(Expr::col(("s", "entry_id")).eq(PgFunc::any(
                Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
            )))
            .order_by(("s", "shared_at"), Order::Desc)
            .order_by(("s", "id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn targets(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("l", "run")).cast_as("text"), "run")
            .column(("l", "title"))
            .expr_as(Expr::col(("t", "teacher")).cast_as("text"), "teacher")
            .column(("t", "display_name"))
            .from_as(("private", "paths_learners"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_teachers"),
                "t",
                Expr::col(("l", "run")).equals(("t", "run")),
            )
            .and_where(Expr::col(("l", "learner")).eq(Func::cust("auth.uid")))
            .and_where(Expr::col(("t", "teacher")).ne(Func::cust("auth.uid")))
            .order_by(("l", "title"), Order::Asc)
            .order_by(("t", "display_name"), Order::Asc)
            .order_by(("l", "run"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn inbox(db: &mut PgConnection, offset: u64) -> Result<Vec<PgRow>> {
    use crate::invoice_repository::builder::text;
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("entry_id"), "entry_id")
            .expr_as(Expr::col("revision").cast_as("int"), "revision")
            .columns(["title", "body", "display_name"])
            .expr_as(text("reflection"), "reflection")
            .expr_as(text("shared_at"), "shared_at")
            .from_as(("private", "paths_shared"), "s")
            .order_by(("s", "shared_at"), Order::Desc)
            .order_by(("s", "id"), Order::Asc)
            .offset(offset)
            .limit(21),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn headers(db: &mut PgConnection, entry: Option<&str>) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for (alias, name, ty) in [
        ("e", "id", "text"),
        ("e", "archived_at", "text"),
        ("e", "state_revision", "int"),
        ("v", "revision", "int"),
        ("v", "created_at", "text"),
    ] {
        q.expr_as(Expr::col((alias, name)).cast_as(ty), name);
    }
    q.from_as(("private", "paths_entries"), "e").join_as(
        JoinType::InnerJoin,
        ("private", "paths_history"),
        "v",
        Expr::col(("v", "entry_id")).equals(("e", "id")),
    );
    if let Some(id) = entry {
        q.and_where(Expr::col(("e", "id")).eq(uuid(id)));
    }
    let (sql, args) = statement(
        q.order_by(("e", "id"), Order::Asc)
            .order_by(("v", "revision"), Order::Desc),
    );
    crate::invoice_repository::ordered_rows::first(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn history(
    db: &mut PgConnection,
    ids: &[String],
    full: bool,
    heads: Vec<i32>,
) -> Result<Vec<PgRow>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut q = Query::select();
    for name in ["entry_id", "reflection", "created_at"] {
        q.expr_as(Expr::col(("h", name)).cast_as("text"), name);
    }
    q.expr_as(Expr::col(("h", "revision")).cast_as("int"), "revision")
        .columns([("h", "title"), ("h", "body")])
        .from_as(("private", "paths_history"), "h");
    if full {
        q.and_where(crate::invoice_repository::builder::uuid_set(
            "entry_id", ids,
        ));
    } else {
        let selected = Query::select()
            .expr_as(
                Func::cust("unnest")
                    .arg(Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]")),
                "entry_id",
            )
            .expr_as(
                Func::cust("unnest").arg(Expr::val(heads).cast_as("int[]")),
                "revision",
            )
            .take();
        q.join_subquery(
            JoinType::InnerJoin,
            selected,
            "chosen",
            Expr::col(("chosen", "entry_id"))
                .equals(("h", "entry_id"))
                .and(Expr::col(("chosen", "revision")).equals(("h", "revision"))),
        );
    }
    let (sql, args) = statement(q.order_by(("h", "revision"), Order::Desc));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
