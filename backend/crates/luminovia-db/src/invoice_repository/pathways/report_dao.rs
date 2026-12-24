//! Programme reports and individual progress use the same membership snapshot.
//! Only individual progress needs the history behind a missing receipt.
use crate::invoice_repository::builder::{statement, text, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, TableRef, extension::postgres::PgFunc};
use sqlx::{Error, PgConnection, postgres::PgRow};
type Rows<'a, T> = BoxStream<'a, Result<T, Error>>;
pub(super) fn exceptions<'a>(
    db: &'a mut PgConnection,
    users: &[String],
) -> Rows<'a, (String, i32, i32, bool)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .expr(Expr::col("position").cast_as("int"))
            .expr(Expr::col("revision").cast_as("int"))
            .column("active")
            .from(("private", "paths_exceptions"))
            .and_where(uuid_set("user_id", users)),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
fn selected(source: &'static str, users: &[String]) -> Expr {
    Expr::col((source, "user_id")).eq(PgFunc::any(
        Expr::val(users.to_vec())
            .cast_as("text[]")
            .cast_as("uuid[]"),
    ))
}
pub(super) enum Scope {
    Class,
    Progress,
}
pub(super) async fn receipts(
    db: &mut PgConnection,
    users: &[String],
    scope: Scope,
) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    let mut enrolment = Expr::col(("e", "course_run_id"))
        .equals(("s", "run"))
        .and(Expr::col(("e", "user_id")).equals(("m", "user_id")));
    let recipient = match scope {
        Scope::Class => {
            enrolment = enrolment.and(
                Expr::col(("e", "status"))
                    .cast_as("text")
                    .is_in(["enrolled", "completed"]),
            );
            "e"
        }
        Scope::Progress => {
            let history = Query::select()
                .column("run_id")
                .from_as(("private", "paths_receipts"), "h")
                .and_where(Expr::col(("h", "run_id")).equals(("s", "run")))
                .and_where(Expr::col(("h", "user_id")).equals(("m", "user_id")))
                .take();
            q.expr_as(Expr::col(("s", "position")).cast_as("int"), "position")
                .columns([("s", "title"), ("s", "published")])
                .expr_as(Expr::col(("s", "archived_at")).is_not_null(), "archived")
                .expr_as(Expr::exists(history), "history")
                .order_by(("s", "position"), Order::Asc);
            for (table, name) in [
                ("s", "course_id"),
                ("e", "status"),
                ("e", "updated_at"),
                ("r", "created_at"),
            ] {
                q.expr_as(Expr::col((table, name)).cast_as("text"), name);
            }
            "m"
        }
    };
    q.expr_as(Expr::col(("m", "user_id")).cast_as("text"), "user_id")
        .expr_as(
            Expr::col(("s", "curriculum_course_id")).cast_as("text"),
            "curriculum_course_id",
        )
        .expr_as(Expr::col(("r", "id")).cast_as("text"), "receipt")
        .from_as(("private", "paths_members"), "m")
        .cross_join(TableRef::from(("private", "paths_steps")).alias("s"))
        .join_as(
            JoinType::LeftJoin,
            ("private", "paths_enrolments"),
            "e",
            enrolment,
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "paths_receipts"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("s", "run"))
                .and(Expr::col(("r", "user_id")).equals((recipient, "user_id")))
                .and(Expr::col(("r", "revoked_at")).is_null()),
        )
        .and_where(selected("m", users));
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) fn grades<'a>(db: &'a mut PgConnection, users: &[String]) -> Rows<'a, PgRow> {
    let mut q = Query::select();
    for (name, ty) in [
        ("user_id", "text"),
        ("run_id", "text"),
        ("revision", "int"),
        ("released_at", "text"),
        ("policy_version", "int"),
    ] {
        q.expr_as(Expr::col(("g", name)).cast_as(ty), name);
    }
    let (sql, args) = statement(
        q.expr_as(Expr::col(("s", "position")).cast_as("int"), "position")
            .columns([("s", "title"), ("g", "percent"), ("g", "passed")])
            .from_as(("private", "paths_grades"), "g")
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_steps"),
                "s",
                Expr::col(("s", "run")).equals(("g", "run_id")),
            )
            .and_where(selected("g", users))
            .order_by(("g", "user_id"), Order::Asc)
            .order_by(("s", "position"), Order::Asc)
            .order_by(("g", "revision"), Order::Desc),
    );
    sqlx::query_with(sql, args).fetch(db)
}
