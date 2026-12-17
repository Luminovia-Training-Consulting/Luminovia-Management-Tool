use crate::commands::{Commands, path, uid};
use sea_query::{Expr, ExprTrait};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "waiting_",
        Expr::exists(
            sea_query::Query::select()
                .expr(Expr::val(1))
                .from(("private", "market_actor"))
                .take(),
        )
        .and(path().eq("/rpc/set_job_waitlist")),
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "interests",
                "user_id,job_id",
                "private.job_waitlist",
                Expr::col("user_id").eq(uid()),
                "select,delete",
            ),
            (
                "notices",
                "user_id,kind,resource_id",
                "public.notifications",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("kind").eq("job_waitlist_available")),
                "select,delete",
            ),
        ],
    )
}
