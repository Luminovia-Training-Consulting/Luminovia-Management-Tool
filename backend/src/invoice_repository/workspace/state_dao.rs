//! Each mutation writes its matching state event in the same statement.
//! Missing optimistic matches never generate receipts or notifications.
use crate::invoice_repository::{
    activity_dao::{state_write_for, wire},
    builder::{statement, text, uuid},
    period::write_time,
};
use sea_query::{Expr, ExprTrait, Func, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;

const PREPARATION: &str = "course.preparation_changed";
const RESOURCES: &str = "course.resources_changed";
fn timestamp(at: String) -> Expr {
    Expr::val(at).cast_as("text").cast_as("timestamptz")
}

fn create_task(run: &str, label: &str, visible: bool) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "ws_edit_preparation"))
        .columns(["run_id", "label", "client_visible", "updated_by"])
        .values_panic([
            uuid(run),
            Expr::val(label.to_owned()),
            Expr::val(visible),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().columns(["run_id", "id"]));
    state_write_for(
        write,
        PREPARATION,
        Expr::col("run_id"),
        Some(Query::select().expr(text("id")).take()),
    )
}
fn copy_tasks_query(run: &str, labels: Vec<String>, visibles: Vec<bool>) -> WithQuery {
    let rows = Query::select()
        .expr(uuid(run))
        .expr(Func::cust("pg_catalog.unnest").arg(Expr::val(labels).cast_as("text[]")))
        .expr(Func::cust("pg_catalog.unnest").arg(Expr::val(visibles).cast_as("boolean[]")))
        .expr(Func::cust("auth.uid"))
        .take();
    let mut write = Query::insert();
    write
        .into_table(("private", "copy_write_tasks"))
        .columns(["run_id", "label", "client_visible", "updated_by"])
        .select_from(rows)
        .expect("fixed copy task fields")
        // The copy view is insert-only. The target key comes from the same bound run.
        .returning(Query::returning().expr(Expr::Constant(1.into())));
    state_write_for(write, PREPARATION, uuid(run), None)
}
pub(in crate::invoice_repository) async fn copy_tasks(
    db: &mut PgConnection,
    run: &str,
    labels: Vec<String>,
    visibles: Vec<bool>,
) -> Result<(), Error> {
    if labels.is_empty() {
        return Ok(());
    }
    let (sql, args) = statement(&copy_tasks_query(run, labels, visibles));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn add_task(
    db: &mut PgConnection,
    run: &str,
    label: &str,
    visible: bool,
) -> Result<String, Error> {
    let (sql, args) = statement(&create_task(run, label, visible));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

fn toggle(id: &str, done: bool, expected: i32, next: i32, at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "ws_edit_preparation"))
        .value("done", done)
        .value("version", next)
        .value("updated_by", Func::cust("auth.uid"))
        .value("updated_at", timestamp(at))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("version").eq(expected))
        .returning(Query::returning().columns(["run_id", "id"]))
        .take();
    state_write_for(
        write,
        PREPARATION,
        Expr::col("run_id"),
        Some(Query::select().column("id").take()),
    )
}
pub(super) async fn change_task(
    db: &mut PgConnection,
    id: &str,
    done: bool,
    expected: i32,
    next: i32,
) -> Result<bool, Error> {
    let (sql, args) = statement(&toggle(id, done, expected, next, write_time()));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn mark(session: &str, user: &str, old: String, new: String, reason: &str) -> WithQuery {
    let data = |json: String| Expr::val(json).cast_as("text").cast_as("jsonb");
    let write = Query::insert()
        .into_table(("private", "ws_edit_history"))
        .columns([
            "session_id",
            "user_id",
            "actor_id",
            "old_state",
            "new_state",
            "reason",
        ])
        .values_panic([
            uuid(session),
            uuid(user),
            Func::cust("auth.uid").into(),
            data(old),
            data(new),
            Expr::val(reason.to_owned()),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    state_write_for(write, "course.attendance_recorded", uuid(session), None)
}
pub(super) async fn attendance(
    db: &mut PgConnection,
    session: &str,
    user: &str,
    old: String,
    new: String,
    reason: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(&mark(session, user, old, new, reason));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn share(run: &str, version: &str, audience: &str, category: &str, owner: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "ws_lock_resource"))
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
            Func::cust("auth.uid").into(),
            Expr::val(owner.to_owned()),
        ])
        .returning(Query::returning().columns(["run_id", "id"]))
        .take();
    state_write_for(
        write,
        RESOURCES,
        Expr::col("run_id"),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn share_resource(
    db: &mut PgConnection,
    run: &str,
    version: &str,
    audience: &str,
    category: &str,
    owner: &str,
) -> Result<String, Error> {
    let (sql, args) = statement(&share(run, version, audience, category, owner));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn withdraw(id: &str, at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "ws_lock_resource"))
        .value("removed_at", timestamp(at))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("removed_at").is_null())
        .returning(Query::returning().columns(["run_id", "id"]))
        .take();
    state_write_for(
        write,
        RESOURCES,
        Expr::col("run_id"),
        Some(Query::select().column("id").take()),
    )
}
pub(super) async fn remove_resource(db: &mut PgConnection, id: &str) -> Result<bool, Error> {
    let (sql, args) = statement(&withdraw(id, write_time()));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub fn workspace_share_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(share("", "", "", "", "")));
    SQL.as_str()
}
pub fn workspace_state_statements(table: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 5]> = LazyLock::new(|| {
        [
            copy_tasks_query("", Vec::new(), Vec::new()),
            create_task("", "", false),
            toggle("", false, 0, 1, String::new()),
            mark("", "", String::new(), String::new(), ""),
            withdraw("", String::new()),
        ]
        .map(wire)
    });
    static S: LazyLock<[&str; 6]> = LazyLock::new(|| {
        [
            &SQL[0],
            &SQL[1],
            &SQL[2],
            &SQL[3],
            &SQL[4],
            workspace_share_signature(),
        ]
    });
    match table {
        "course_preparation_items" => &S[..3],
        "course_attendance_audit" => &S[3..4],
        "course_resources" => &S[4..],
        _ => &[],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_match_only_the_intended_state_events() {
        let probe = "request-probe";
        for (table, q) in [
            (
                "course_preparation_items",
                copy_tasks_query(probe, vec![probe.into()], vec![true]),
            ),
            ("course_preparation_items", create_task(probe, probe, true)),
            (
                "course_preparation_items",
                toggle(probe, true, 8, 9, probe.into()),
            ),
            (
                "course_attendance_audit",
                mark(probe, probe, probe.into(), probe.into(), probe),
            ),
            ("course_resources", share(probe, probe, probe, probe, probe)),
            ("course_resources", withdraw(probe, probe.into())),
        ] {
            let sql = wire(q);
            assert!(!sql.contains(probe));
            for name in [
                "course_preparation_items",
                "course_attendance_audit",
                "course_resources",
                "unknown",
            ] {
                assert_eq!(
                    workspace_state_statements(name).contains(&sql.as_str()),
                    name == table
                );
            }
        }
        assert_eq!(
            workspace_share_signature(),
            wire(share(probe, probe, probe, probe, probe))
        );
    }
}
