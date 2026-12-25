use crate::invoice_repository::{
    activity_dao::{business, business_write, state_write_for, wire},
    builder::{statement, text, uuid},
    period::write_time,
};
use sea_query::{Expr, ExprTrait, JoinType, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
const EVENT: &str = "course.resources_changed";
fn restore_query() -> WithQuery {
    let view = "act_material_restore_file";
    let write = Query::update()
        .table(("private", view))
        .value("deleted_at", Expr::Constant(Option::<String>::None.into()))
        .and_where(Expr::col("deleted_at").is_not_null())
        .returning_all()
        .take();
    let mut events = business("documents", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::InnerJoin,
            ("private", view),
            "old",
            Expr::col(("old", "id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("old", "deleted_at")).is_not_null())
        .and_where(Expr::col(("c", "deleted_at")).is_null())
        .and_where(Expr::col(("c", "kind")).eq("material"))
        .and_where(Expr::col(("c", "scope")).is_in(["job_before", "job_after"]));
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}
pub(super) async fn restore(db: &mut PgConnection) -> sqlx::Result<u64> {
    let (s, a) = statement(&restore_query());
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub fn material_restore_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(restore_query()));
    &SQL
}
fn publish_query(
    run: &str,
    version: &str,
    audience: &str,
    category: &str,
    kind: &str,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "material_publish_shares"))
        .columns([
            "run_id",
            "version_id",
            "audience",
            "category",
            "created_by",
            "ownership_kind",
        ])
        .values_panic([
            uuid(run),
            uuid(version),
            Expr::val(audience.to_owned()),
            Expr::val(category.to_owned()),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(kind.to_owned()),
        ])
        .returning(Query::returning().columns(["run_id", "id"]))
        .take();
    state_write_for(
        write,
        EVENT,
        Expr::col("run_id"),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn publish(
    db: &mut PgConnection,
    run: &str,
    version: &str,
    audience: &str,
    category: &str,
    kind: &str,
) -> sqlx::Result<String> {
    let (s, a) = statement(&publish_query(run, version, audience, category, kind));
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
fn withdraw_query(at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "material_publish_withdraw"))
        .value(
            "removed_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("removed_at").is_null())
        .returning_col("run_id")
        .take();
    state_write_for(write, EVENT, Expr::col("run_id"), None)
}
pub(super) async fn withdraw(db: &mut PgConnection) -> sqlx::Result<u64> {
    let (s, a) = statement(&withdraw_query(write_time()));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub fn material_statements() -> [&'static str; 2] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(publish_query("", "", "", "", "")),
            wire(withdraw_query(String::new())),
        ]
    });
    [&SQL[0], &SQL[1]]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_resource_commands_are_distinct_and_bound() {
        let [publish, withdraw] = material_statements();
        assert_eq!(
            wire(publish_query("run", "file", "staff", "material", "own")),
            publish
        );
        assert_eq!(wire(withdraw_query("now".into())), withdraw);
        assert_ne!(publish, withdraw);
        assert!(material_restore_statement().contains("deleted_at"));
    }
}
