//! Self-service and staff-only operations. All command gates are installed
//! separately so an actor on one route cannot reuse another route's scope.
use crate::{
    Projection,
    commands::{Commands, path, uid},
};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
#[path = "staff_api/clock.rs"]
mod clock;
#[path = "staff_api/favourites.rs"]
mod favourites;
#[path = "staff_api/service.rs"]
mod service;
#[path = "staff_api/time.rs"]
mod time;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("favourite_actor", favourites::actor()),
    built_view!("favourite_organisations", favourites::organisations()),
    built_view!("favourite_targets", favourites::targets()),
    built_view!("favourite_items", favourites::items()),
    built_view!("staff_time_actor", time::actor()),
    built_view!("staff_time_items", time::items()),
    built_view!("staff_time_history", time::history()),
    built_view!("staff_time_sessions", time::sessions()),
];

fn col(alias: &'static str, k: &'static str) -> Expr {
    Expr::col((alias, k))
}
fn active() -> Expr {
    Expr::col("id").eq(uid()).and(Expr::col("active"))
}
fn actor(routes: impl IntoIterator<Item = &'static str>) -> SelectStatement {
    Query::select()
        .from_as(("private", "reader_identity"), "i")
        .from_as(("private", "reader_installation"), "a")
        .and_where(col("i", "operational"))
        .and_where(col("a", "edition").eq("internal"))
        .and_where(path().is_in(routes))
        .take()
}
fn pair(source: [&'static str; 2], view: &'static str, keys: [&'static str; 2]) -> Expr {
    Expr::tuple(source.map(Expr::col))
        .in_subquery(Query::select().columns(keys).from(("private", view)).take())
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    clock::commands(c)?;
    favourites::commands(c)?;
    service::mail(c)?;
    service::token(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn installed() -> String {
        let mut out = Vec::new();
        commands(&mut Commands::new(&mut out, Some("staff_fixture"))).unwrap();
        String::from_utf8(out).unwrap()
    }
    #[test]
    fn service_meter_checks_but_never_returns_the_digest() {
        let ddl = installed();
        let meter = ddl
            .split_once("view private.staff_token_meter ")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let (projection, filter) = meter.split_once("where ").unwrap();
        assert!(!projection.contains("secret_hash"));
        for check in [
            "service_token",
            "service_digest",
            "secret_hash",
            "/rpc/use_account_api_token",
        ] {
            assert!(filter.contains(check), "{filter}");
        }
    }
    #[test]
    fn timesheet_rows_and_notices_use_paired_keys() {
        let ddl = installed();
        for (name, keys) in [
            ("rows", r#"("session_id", "lecturer_id")"#),
            ("notice", r#"("user_id", "resource_id")"#),
        ] {
            let view = ddl
                .split_once(&format!("view private.staff_clock_{name} "))
                .unwrap()
                .1
                .split_once(';')
                .unwrap()
                .0;
            assert!(view.contains(keys), "{view}");
        }
    }
}
