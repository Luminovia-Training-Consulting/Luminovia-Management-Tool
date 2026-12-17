use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, Query, SelectStatement, UnionType, WithClause,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn seat_limit() -> Expr {
    c("l", "terms")
        .binary(PgBinOper::GetJsonField, "limits")
        .binary(PgBinOper::CastJsonField, "seat_count")
        .cast_as("bigint")
}

pub(super) fn reader() -> SelectStatement {
    let path = crate::commands::path();
    let live =
        c("a", "administrator").and(c("a", "expires_at").gt(Func::cust("statement_timestamp")));
    let member = Query::select()
        .expr(1)
        .from(("private", "academy_members"))
        .take();
    let scope = Query::select()
        .columns([("pin", "installation_id"), ("a", "member_id")])
        .expr_as(seat_limit(), "seat_limit")
        .from_as(("private", "installation_identity"), "pin")
        .join_as(
            InnerJoin,
            ("private", "installation_verified_licence"),
            "l",
            c("l", "installation_id").equals(("pin", "installation_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_actor"),
            "a",
            sea_query::Condition::all(),
        )
        .and_where(c("pin", "singleton"))
        .and_where(
            live.clone()
                .and(path.clone().is_in([
                    "/rpc/reserve_academy_account",
                    "/rpc/academy_reserve_invitation_delivery_retry",
                ]))
                .or(c("a", "admin").and(path.clone().eq("/rpc/academy_licence_receipt")))
                .or(live
                    .and(path.eq("/rpc/academy_set_member_active"))
                    .and(Expr::exists(member))),
        )
        .take();
    statement(scope)
}

pub(crate) fn identity() -> SelectStatement {
    let now = || Func::cust("statement_timestamp");
    let terms = c("l", "terms");
    let scope = Query::select()
        .column(("s", "installation_id"))
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "member_id",
        )
        .expr_as(seat_limit(), "seat_limit")
        .from_as(("private", "identity_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", "installation_verified_licence"),
            "l",
            c("l", "installation_id").equals(("s", "installation_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "a",
            c("a", "installation_id").equals(("s", "installation_id")),
        )
        .and_where(c("s", "op").eq("reserve"))
        .and_where(
            terms
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(c("a", "release_commit")),
        )
        .and_where(c("l", "starts_at").lte(now()))
        .and_where(c("l", "expires_at").gt(now()))
        .take();
    statement(scope)
}

// Return one licence row even on empty installations. Each reservation
// receives a statement-local token to group alternative email matches.
fn statement(scope: SelectStatement) -> SelectStatement {
    let scope_exists = Query::select().expr(1).from("scope").take();
    let role = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "r")
        .and_where(c("r", "user_id").equals(("u", "id")))
        .take();
    let holders = Query::select()
        .column(("u", "id"))
        .expr_as(Func::lower(c("u", "email")), "email")
        .column(("u", "created_at"))
        .from_as(("auth", "users"), "u")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id").equals(("u", "id")).and(c("p", "active")),
        )
        .and_where(Expr::exists(scope_exists))
        .and_where(Expr::exists(role))
        .take();
    let requests = Query::select()
        .expr_as(Func::cust("gen_random_uuid"), "token")
        .columns([("q", "user_id"), ("q", "email"), ("q", "created_at")])
        .from_as(("private", "academy_account_requests"), "q")
        .join_as(
            InnerJoin,
            "scope",
            "s",
            c("s", "installation_id").equals(("q", "installation_id")),
        )
        .and_where(c("q", "status").is_in(["reserved", "cleanup"]))
        .take();
    let null = || Expr::val(Option::<String>::None);
    let mut licence = Query::select();
    licence
        .expr_as(Expr::val("licence").cast_as("text"), "kind")
        .column("seat_limit")
        .expr_as(null().cast_as("uuid"), "token")
        .from("scope");
    for name in [
        "bound",
        "holder_id",
        "holder_email",
        "holder_new",
        "member_id",
        "member_email",
        "member_new",
    ] {
        licence.expr_as(null().cast_as("boolean"), name);
    }
    let mut holder = Query::select();
    holder.expr("holder").from("holders");
    for _ in 0..9 {
        holder.expr(null());
    }
    let request = Query::select()
        .expr("request")
        .expr(null())
        .column(("q", "token"))
        .expr(c("q", "user_id").is_not_null())
        .expr(c("by_id", "id").is_not_null())
        .expr(c("by_mail", "id").is_not_null())
        .expr(c("by_mail", "created_at").gte(c("q", "created_at")))
        .expr(c("u", "id").equals(("q", "user_id")))
        .expr(Expr::from(Func::lower(c("u", "email"))).eq(c("q", "email")))
        .expr(c("u", "created_at").gte(c("q", "created_at")))
        .from_as("requests", "q")
        .join_as(CrossJoin, "scope", "s", Expr::val(true))
        .join_as(
            LeftJoin,
            "holders",
            "by_id",
            c("by_id", "id").equals(("q", "user_id")),
        )
        .join_as(
            LeftJoin,
            "holders",
            "by_mail",
            c("q", "user_id")
                .is_null()
                .and(c("by_mail", "email").equals(("q", "email"))),
        )
        .join_as(
            LeftJoin,
            ("auth", "users"),
            "u",
            c("u", "id").equals(("s", "member_id")).and(
                c("q", "user_id")
                    .is_null()
                    .or(c("u", "id").equals(("q", "user_id"))),
            ),
        )
        .take();
    let cte = |name, query| {
        CommonTableExpression::new()
            .table_name(name)
            .materialized(true)
            .query(query)
            .to_owned()
    };
    licence
        .union(UnionType::All, holder)
        .union(UnionType::All, request)
        .with_cte(
            WithClause::new()
                .cte(cte("scope", scope))
                .cte(cte("holders", holders))
                .cte(cte("requests", requests))
                .to_owned(),
        )
        .take()
}
