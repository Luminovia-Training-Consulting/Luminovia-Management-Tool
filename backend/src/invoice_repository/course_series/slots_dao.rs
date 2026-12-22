//! Every changed session and its business event are written atomically.
//! The editor's run guard is mandatory. Series revisions use the locked receipt.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{Expr, ExprTrait, Func, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;
#[derive(Clone, Copy)]
enum Scope<'a> {
    Editor(&'a str),
    Calendar,
}
impl Scope<'_> {
    fn view(self) -> &'static str {
        match self {
            Self::Editor(_) => "edit_slot",
            Self::Calendar => "calendar_slots",
        }
    }
}

fn delete(scope: Scope<'_>, ids: &[String]) -> WithQuery {
    let mut write = Query::delete();
    write
        .from_table(("private", scope.view()))
        .and_where(uuid_set("id", ids));
    if let Scope::Editor(run) = scope {
        write.and_where(Expr::col("course_run_id").eq(uuid(run)));
    }
    write.returning(Query::returning().columns(["id"]));
    business_write(
        write,
        business("course_sessions", "deleted", Expr::col(("c", "id"))),
        None,
    )
}
fn insert(scope: Scope<'_>, run: &str, slots: Vec<(String, String)>) -> WithQuery {
    let (starts, ends): (Vec<_>, Vec<_>) = slots.into_iter().unzip();
    let times = |values: Vec<String>| {
        Func::cust("pg_catalog.unnest")
            .arg(Expr::val(values).cast_as("text[]").cast_as("timestamptz[]"))
    };
    let rows = Query::select()
        .expr(uuid(run))
        .expr(times(starts))
        .expr(times(ends))
        .take();
    let mut write = Query::insert();
    write
        .into_table(("private", scope.view()))
        .columns(["course_run_id", "starts_at", "ends_at"])
        .select_from_checked(rows);
    let result = match scope {
        Scope::Editor(_) => {
            write.returning(Query::returning().columns(["id"]));
            None
        }
        Scope::Calendar => {
            write.returning(Query::returning().columns(["id", "starts_at"]));
            Some(
                Query::select()
                    .expr(text("id"))
                    .expr(text("starts_at"))
                    .take(),
            )
        }
    };
    business_write(
        write,
        business("course_sessions", "created", Expr::col(("c", "id"))),
        result,
    )
}
pub(in crate::invoice_repository) async fn edit(
    db: &mut PgConnection,
    run: &str,
    remove: Vec<String>,
    add: Vec<(String, String)>,
) -> Result<(), Error> {
    if !remove.is_empty() {
        let (sql, args) = statement(&delete(Scope::Editor(run), &remove));
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    if !add.is_empty() {
        let (sql, args) = statement(&insert(Scope::Editor(run), run, add));
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    Ok(())
}
pub(super) async fn remove(db: &mut PgConnection, ids: &[String]) -> Result<u64, Error> {
    let (sql, args) = statement(&delete(Scope::Calendar, ids));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn add(
    db: &mut PgConnection,
    run: &str,
    slots: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(&insert(Scope::Calendar, run, slots));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn course_slot_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            delete(Scope::Calendar, &[]),
            delete(Scope::Editor(""), &[]),
            insert(Scope::Calendar, "", vec![]),
            insert(Scope::Editor(""), "", vec![]),
        ]
        .map(wire)
    });
    static COMMANDS: LazyLock<[&str; 4]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3]]);
    static HOOKS: LazyLock<[Hook; 3]> = LazyLock::new(|| {
        let setup = super::plan::setup_signatures();
        [
            ("public.course_sessions", "id", "all", &*COMMANDS),
            ("private.course_exam_settings", "run_id", "all", &setup[..1]),
            (
                "private.course_class_assignments",
                "course_id",
                "all",
                &setup[1..],
            ),
        ]
    });
    &*HOOKS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_are_stable_across_session_counts() {
        let sessions = vec![("start-probe".to_string(), "end-probe".to_string()); 3];
        let keys = vec!["id-probe".to_string(); 3];
        let allowed = course_slot_hooks()[0].3;
        for scope in [Scope::Calendar, Scope::Editor("run-probe")] {
            for query in [
                delete(scope, &keys),
                insert(scope, "run-probe", sessions.clone()),
            ] {
                let sql = wire(query);
                assert!(allowed.contains(&sql.as_str()));
                assert!(!sql.contains("-probe"));
            }
        }
    }
}
