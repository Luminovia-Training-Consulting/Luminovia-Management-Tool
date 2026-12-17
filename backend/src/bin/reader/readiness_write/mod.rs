//! Course readiness command scopes for the offline installer. The target and
//! actor come exclusively from the session-scoped, operational actor view.
use crate::commands::{Commands, member, path, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

mod edit;
mod meeting;
mod prepare;
mod task;
mod work;

fn actor(column: &'static str) -> Expr {
    let source = Query::select()
        .column(column)
        .from(("private", "start_actor"))
        .take();
    Expr::SubQuery(None, Box::new(source.into()))
}

fn target() -> Expr {
    actor("target")
}

fn active_run() -> Expr {
    Expr::col("id")
        .eq(target())
        .and(Expr::col("archived_at").is_null())
}

fn internal_manager() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(Expr::col("internal").and(Expr::col("manager")))
                .from(("private", "start_actor"))
                .take()
                .into(),
        ),
    )
}

pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    meeting::install(c)?;
    prepare::install(c)?;
    task::install(c)?;
    work::install(c)?;
    edit::install(c)
}
