//! Typed import writes and byte-identical installer statements.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
    business_activity,
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn slots_query(job: &str) -> WithQuery {
    let sessions = Query::select()
        .expr(uuid(job))
        .columns(["id", "starts_at", "ends_at"])
        .from(("private", "plan_cat_sessions"))
        .take();
    let write = Query::insert()
        .into_table(("private", "act_plan_cat_slots"))
        .columns(["job_id", "course_session_id", "starts_at", "ends_at"])
        .select_from_checked(sessions)
        .returning_col("id")
        .take();
    business_write(
        write,
        business("job_sessions", "created", Expr::col(("c", "id"))),
        None,
    )
}
pub(super) async fn slots(db: &mut PgConnection, job: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&slots_query(job));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn upload_query(scope: &str, job: &str, document: &str, version: &str) -> WithQuery {
    // The old scope is personal, so a successful transition into a job scope
    // always changes the row. Preserve the material-only event restriction.
    let write = Query::update()
        .table(("private", "act_plan_cat_uploads"))
        .value("scope", scope)
        .value("job_id", uuid(job))
        .and_where(Expr::col("id").eq(uuid(document)))
        .and_where(Expr::col("current_version_id").eq(uuid(version)))
        .and_where(Expr::col("scope").eq("personal"))
        .returning(Query::returning().columns(["id", "kind", "scope"]))
        .take();
    let mut events = business("documents", "updated", Expr::col(("c", "id")));
    events
        .and_where(Expr::col(("c", "kind")).eq("material"))
        .and_where(Expr::col(("c", "scope")).is_in(["job_before", "job_after"]));
    business_write(write, events, Some(Query::select().column("id").take()))
}
pub(super) async fn attach(
    db: &mut PgConnection,
    scope: &str,
    job: &str,
    document: &str,
    version: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&upload_query(scope, job, document, version));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 2]> =
    LazyLock::new(|| [wire(slots_query("")), wire(upload_query("", "", "", ""))]);
static COMMANDS: LazyLock<[&str; 4]> = LazyLock::new(|| {
    [
        business_activity::REVIEWED_CREATED_PLAN_CAT_SLOTS,
        &SQL[0],
        business_activity::REVIEWED_UPDATED_PLAN_CAT_UPLOADS,
        &SQL[1],
    ]
});
pub fn plan_activity_hooks() -> &'static [Hook] {
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            ("public.job_sessions", "id", "all", &COMMANDS[1..2]),
            ("public.documents", "id", "job_material", &COMMANDS[3..4]),
        ]
    });
    &*HOOKS
}
pub fn plan_activity_signatures(view: &str) -> &'static [&'static str] {
    match view {
        "plan_cat_slots" => &COMMANDS[..2],
        "plan_cat_uploads" => &COMMANDS[2..],
        _ => &[],
    }
}
#[test]
fn import_signatures_bind_inputs() {
    assert_eq!(
        wire(slots_query("job")),
        plan_activity_signatures("plan_cat_slots")[1]
    );
    assert_eq!(
        wire(upload_query("job_before", "job", "file", "version")),
        plan_activity_signatures("plan_cat_uploads")[1]
    );
}
