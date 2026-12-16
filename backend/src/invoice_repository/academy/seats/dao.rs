use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType,
    WithQuery, extension::postgres::PgExpr,
};
use sqlx::postgres::PgRow;

pub(super) enum Source<'a> {
    Signed,
    Worker,
    Installation(&'a str),
}

pub(super) async fn visit(
    db: &mut PgConnection,
    source: Source<'_>,
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = match source {
        Source::Installation(id) => statement(&installation(id)),
        Source::Signed | Source::Worker => {
            let view = if matches!(source, Source::Signed) {
                "academy_seat_facts"
            } else {
                "identity_seat_facts"
            };
            statement(
                Query::select()
                    .columns(["kind", "seat_limit"])
                    .expr_as(text("token"), "request_key")
                    .columns([
                        "bound",
                        "holder_id",
                        "holder_email",
                        "holder_new",
                        "member_id",
                        "member_email",
                        "member_new",
                    ])
                    .from(("private", view)),
            )
        }
    };
    // Stream one snapshot without session-local cursors or a row cap.
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}

fn snapshot(name: &'static str, query: &mut SelectStatement) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).materialized(true).query(query.take());
    cte
}

// Direct operator access only. Keep the licence, active accounts and pending
// reservations in one snapshot, including installations with zero accounts.
fn installation(id: &str) -> WithQuery {
    use crate::invoice_repository::builder::uuid;
    let scope = snapshot(
        "scope",
        Query::select()
            .column(("i", "installation_id"))
            .expr_as(
                Expr::col(("l", "terms"))
                    .get_json_field("limits")
                    .cast_json_field("seat_count")
                    .cast_as("bigint"),
                "seat_limit",
            )
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("i", "installation_id")).equals(("l", "installation_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).cast_as("text").ne("internal"))
            .and_where(Expr::col(("i", "installation_id")).eq(uuid(id))),
    );
    let roles = Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("u", "id")))
        .take();
    let holders = snapshot(
        "holders",
        Query::select()
            .column(("u", "id"))
            .expr_as(Func::lower(Expr::col(("u", "email"))), "email")
            .column(("u", "created_at"))
            .from_as(("auth", "users"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::exists(
                Query::select()
                    .column("installation_id")
                    .from("scope")
                    .take(),
            ))
            .and_where(Expr::exists(roles)),
    );
    let requests = snapshot(
        "requests",
        Query::select()
            .expr_as(Expr::col(("r", "id")), "token")
            .columns([("r", "user_id"), ("r", "email"), ("r", "created_at")])
            .from_as(("private", "academy_account_requests"), "r")
            .inner_join(
                "scope",
                Expr::col(("r", "installation_id")).equals(("scope", "installation_id")),
            )
            .and_where(
                Expr::col(("r", "status"))
                    .cast_as("text")
                    .is_in(["reserved", "cleanup"]),
            ),
    );
    let empty = |ty: &'static str| Expr::val(Option::<String>::None).cast_as(ty);
    let kind = |value: &'static str| Expr::val(value).cast_as("text");
    let mut facts = Query::select();
    facts
        .expr_as(kind("licence"), "kind")
        .column("seat_limit")
        .expr_as(empty("text"), "request_key")
        .expr_as(empty("boolean"), "bound")
        .expr_as(empty("boolean"), "holder_id")
        .expr_as(empty("boolean"), "member_id")
        .expr_as(empty("text"), "holder_created")
        .expr_as(empty("text"), "requested")
        .from("scope");
    let active = Query::select()
        .exprs([
            kind("holder"),
            empty("bigint"),
            empty("text"),
            empty("boolean"),
            empty("boolean"),
            empty("boolean"),
            empty("text"),
            empty("text"),
        ])
        .from("holders")
        .take();
    let pending = Query::select()
        .exprs([
            kind("operator_request"),
            empty("bigint"),
            Expr::col(("q", "token")).cast_as("text"),
            Expr::col(("q", "user_id")).is_not_null(),
            Expr::col(("by_id", "id")).is_not_null(),
            empty("boolean"),
            Expr::col(("by_mail", "created_at")).cast_as("text"),
            Expr::col(("q", "created_at")).cast_as("text"),
        ])
        .from_as("requests", "q")
        .join_as(
            JoinType::LeftJoin,
            "holders",
            "by_id",
            Expr::col(("by_id", "id")).equals(("q", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "holders",
            "by_mail",
            Expr::col(("q", "user_id"))
                .is_null()
                .and(Expr::col(("by_mail", "email")).equals(("q", "email"))),
        )
        .take();
    facts
        .union(UnionType::All, active)
        .union(UnionType::All, pending);
    let mut query = WithQuery::new();
    query.cte(scope).cte(holders).cte(requests).query(facts);
    query
}
