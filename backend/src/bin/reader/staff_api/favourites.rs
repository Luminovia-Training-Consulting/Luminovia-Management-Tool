use super::{active, col, pair};
use crate::{
    commands::{Commands, path, uid},
    reader_scope::teaching_role,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};
const SET: &str = "/rpc/set_favourite";
pub(super) fn actor() -> SelectStatement {
    super::actor(["/rpc/my_favourites", SET])
        .column(("i", "id"))
        .take()
}

fn assigned() -> Expr {
    let disclosed = Query::select()
        .expr(1)
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("private", "reader_customer_runs"),
            "v",
            col("v", "id").equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "course_run_id").equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id").equals(("j", "id")),
        )
        .and_where(col("r", "organisation_id").equals(("o", "id")))
        .and_where(col("c", "lecturer_id").equals(("a", "id")))
        .and_where(col("c", "status").eq("confirmed"))
        .take();
    let blocked = Query::select()
        .expr(1)
        .from(("private", "reader_company_blocks"))
        .and_where(Expr::col("organisation_id").equals(("o", "id")))
        .take();
    teaching_role()
        .and(Expr::exists(blocked).not())
        .and(Expr::exists(disclosed))
}

pub(super) fn organisations() -> SelectStatement {
    let runs = Query::select()
        .expr(1)
        .from(("public", "course_runs"))
        .and_where(Expr::col("organisation_id").equals(("o", "id")))
        .take();
    let permission = Query::select()
        .expr(1)
        .from(("private", "reader_grants"))
        .and_where(
            Expr::col("permission")
                .eq("organisations.manage")
                .or(Expr::col("permission")
                    .eq("courses.manage")
                    .and(Expr::exists(runs))),
        )
        .take();
    let member = Query::select()
        .expr(1)
        .from(("private", "dashboard_memberships"))
        .and_where(Expr::col("organisation_id").equals(("o", "id")))
        .take();
    Query::select()
        .columns([("o", "id"), ("o", "name")])
        .from_as(("public", "organisations"), "o")
        .from_as(("private", "favourite_actor"), "a")
        .and_where(col("o", "archived_at").is_null())
        .and_where(
            Expr::exists(permission)
                .or(Expr::exists(member))
                .or(assigned()),
        )
        .take()
}
fn signed_in() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "favourite_actor"))
            .take(),
    )
}
pub(super) fn targets() -> SelectStatement {
    let companies = Query::select()
        .expr(Expr::val("organisation"))
        .columns(["id", "name"])
        .from(("private", "favourite_organisations"))
        .and_where(Expr::col("name").is_not_null())
        .take();
    Query::select()
        .expr_as(Expr::val("topic").cast_as("text"), "kind")
        .column("id")
        .expr_as(Expr::col("label_de"), "label")
        .from(("public", "topics"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("label_de").is_not_null())
        .and_where(signed_in())
        .union(UnionType::All, companies)
        .take()
}
pub(super) fn items() -> SelectStatement {
    Query::select()
        .columns([("f", "kind"), ("f", "resource_id"), ("f", "created_at")])
        .from_as(("private", "personal_favourites"), "f")
        .join_as(
            InnerJoin,
            ("private", "favourite_actor"),
            "a",
            col("a", "id").equals(("f", "user_id")),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let own = Expr::col("user_id").eq(uid());
    let target = pair(["kind", "resource_id"], "favourite_targets", ["kind", "id"]);
    let defs = [
        (
            "profile",
            "id",
            "public.profiles",
            active(),
            "select,update(id)",
        ),
        (
            "add",
            "user_id,kind,resource_id",
            "private.personal_favourites",
            own.clone().and(target),
            "insert(user_id,kind,resource_id)",
        ),
        (
            "remove",
            "user_id,kind,resource_id",
            "private.personal_favourites",
            own.and(Expr::col("kind").is_in(["topic", "organisation"])),
            "select,delete",
        ),
    ];
    c.install_built("favourite_write_", path().eq(SET).and(signed_in()), &defs)
}
