//! Preferences digest checks and native writers share one actor-row lock.
use super::{
    Projection,
    commands::{Commands, path, uid},
};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) const PROJECTIONS: &[Projection] = &[built_view!("plan_preferences_actor", actor())];

fn actor() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .from_as(("private", "reader_identity"), "a")
        .from_as(("private", "reader_installation"), "i")
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(Expr::col(("a", "operational")))
        .and_where(path().eq("/rpc/platform_json_plan"))
        .and_where(crate::plan::authorized_role())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "plan_preferences_",
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "plan_preferences_actor"))
                .take(),
        ),
        &[
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
        ],
    )
}
