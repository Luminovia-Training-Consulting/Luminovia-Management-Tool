use sea_query::JoinType::InnerJoin;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn request(schema: &'static str, table: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), "r")
        .and_where(c("r", "id").equals(("s", "request_id")))
        .and_where(c("r", "status").eq("reserved"))
        .and_where(c("r", "actor_id").equals(("s", "actor")))
        .and_where(c("r", "email").eq(Func::lower(c("u", "email"))))
        .and_where(c("u", "created_at").gte(c("r", "created_at")))
        .take()
}
pub(super) fn statement(signatures: [&str; 2]) -> SelectStatement {
    let creation = request("private", "account_creation_requests")
        .and_where(c("r", "auth_user_id").is_null())
        .take();
    let invitation = request("public", "invitation_requests")
        .and_where(c("r", "id").equals(("s", "invitation")))
        .and_where(c("r", "auth_user_id").is_null())
        .take();
    let academy = request("private", "academy_account_requests")
        .and_where(c("r", "installation_id").equals(("s", "installation_id")))
        .and_where(c("r", "user_id").is_null())
        .take();
    let absent = |table, field| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", table), "p")
                .and_where(c("p", field).equals(("u", "id")))
                .take(),
        )
        .not()
    };
    let json: Expr = Func::cust("to_jsonb").arg(Expr::col("u")).into();
    let banned = json
        .clone()
        .binary(PgBinOper::CastJsonField, "banned_until")
        .cast_as("timestamptz")
        .lte(Func::cust("now"));
    let digest =
        crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into());
    let operation = c("s", "op");
    Query::select()
        .column(("u", "id"))
        .from_as(("private", "identity_scope"), "s")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            c("u", "id").equals(("s", "target")),
        )
        .and_where(c("s", "provision_profiles"))
        .and_where(c("s", "actor").ne(c("s", "target")))
        .and_where(
            json.binary(PgBinOper::CastJsonField, "deleted_at")
                .is_null(),
        )
        .and_where(Expr::from(Func::coalesce([banned, Expr::val(true)])))
        .and_where(digest.is_in(signatures))
        .and_where(absent("profiles", "id"))
        .and_where(absent("user_roles", "user_id"))
        .and_where(
            operation
                .clone()
                .eq("creation")
                .and(Expr::exists(creation))
                .or(operation
                    .clone()
                    .eq("invitation")
                    .and(Expr::exists(invitation)))
                .or(operation.eq("academy").and(Expr::exists(academy))),
        )
        .take()
}
