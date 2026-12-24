//! Scoped run titles used when saving a learning programme.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn titles(
    db: &mut PgConnection,
    org: &str,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from(("private", "paths_runs_v2"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn member(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("person")
        .from(("private", "paths_actor"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "paths_members"))
            .and_where(Expr::col("user_id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("active")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("org")
        .from(("private", "paths_actor"))
        .and_where(Expr::col("writable"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "paths_orgs"))
            .and_where(Expr::col("id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("manager")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::WithQuery;
use std::sync::LazyLock;

fn create_program_statement(
    pid: &str,
    org: &str,
    title: &str,
    description: &str,
    sequential: bool,
    archived_at: Option<&str>,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "path_write_program"))
        .columns([
            "id",
            "organisation_id",
            "title",
            "description",
            "sequential",
            "archived_at",
        ])
        .values_panic([
            uuid(pid),
            uuid(org),
            Expr::val(title.to_owned()),
            Expr::val(description.to_owned()),
            Expr::val(sequential),
            Expr::val(archived_at.map(str::to_owned))
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning_col("id")
        .take();
    business_write(
        write,
        business("learning_programs", "created", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn create_program(
    db: &mut PgConnection,
    pid: &str,
    org: &str,
    title: &str,
    description: &str,
    sequential: bool,
    archived_at: Option<&str>,
) -> Result<(), Error> {
    let (sql, args) = statement(&create_program_statement(
        pid,
        org,
        title,
        description,
        sequential,
        archived_at,
    ));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

use sea_query::Func;
pub(in crate::invoice_repository::pathways) enum Change<'a> {
    Details {
        title: &'a str,
        description: &'a str,
        sequential: bool,
        archived: Option<String>,
    },
    Rules(String),
    Curriculum,
}
fn update_statement(pid: &str, version: i32, next: i32, change: Change<'_>) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "path_write_program"));
    match change {
        Change::Details {
            title,
            description,
            sequential,
            archived,
        } => {
            q.value("title", title.to_owned())
                .value("description", description.to_owned())
                .value("sequential", sequential)
                .value(
                    "archived_at",
                    Expr::val(archived).cast_as("text").cast_as("timestamptz"),
                );
        }
        Change::Rules(encoded) => {
            q.value(
                "path_rules",
                Expr::val(encoded).cast_as("text").cast_as("jsonb"),
            );
        }
        Change::Curriculum => {}
    }
    q.value("version", next)
        .and_where(Expr::col("id").eq(uuid(pid)))
        .and_where(Expr::col("version").eq(version))
        .returning(Query::returning().columns(["id"]));
    business_write(
        q,
        business("learning_programs", "updated", Expr::col(("c", "id"))),
        None,
    )
}
pub(in crate::invoice_repository::pathways) async fn update_program(
    db: &mut PgConnection,
    pid: &str,
    version: i32,
    next: i32,
    change: Change<'_>,
) -> super::super::Result<()> {
    let (sql, args) = statement(&update_statement(pid, version, next, change));
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(super::super::STALE);
    }
    Ok(())
}

fn delete_steps_statement(pid: &str) -> WithQuery {
    let q = Query::delete()
        .from_table(("private", "path_write_steps"))
        .and_where(Expr::col("program_id").eq(uuid(pid)))
        .returning(Query::returning().columns(["program_id"]))
        .take();
    business_write(
        q,
        business(
            "learning_program_courses",
            "deleted",
            Expr::col(("c", "program_id")),
        ),
        None,
    )
}
fn insert_steps_statement(pid: &str, items: Vec<(String, String)>) -> WithQuery {
    // One sequence, one ordinal per step. The curriculum reference is always the selected course.
    let positions: Vec<i32> = (1..=items.len() as i32).collect();
    let (ids, titles): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    let data = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(positions).cast_as("int[]")),
            "position",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "course_id",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(titles).cast_as("text[]")),
            "title",
        )
        .take();
    let rows = Query::select()
        .expr(uuid(pid))
        .columns(["position", "course_id", "title", "course_id"])
        .from_subquery(data, "steps")
        .take();
    let mut write = Query::insert();
    write
        .into_table(("private", "path_write_steps"))
        .columns([
            "program_id",
            "position",
            "course_id",
            "title",
            "curriculum_course_id",
        ])
        .select_from_checked(rows)
        .returning(Query::returning().columns(["program_id"]));
    business_write(
        write,
        business(
            "learning_program_courses",
            "created",
            Expr::col(("c", "program_id")),
        ),
        None,
    )
}
pub fn path_step_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(insert_steps_statement("", vec![])));
    SQL.as_str()
}
pub(super) async fn replace_steps(
    db: &mut PgConnection,
    pid: &str,
    items: Vec<(String, String)>,
) -> super::super::Result<()> {
    let (sql, args) = statement(&delete_steps_statement(pid));
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    crate::invoice_repository::taxonomy::arm(db, path_step_signature()).await?;
    let count = items.len();
    let (sql, args) = statement(&insert_steps_statement(pid, items));
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != count as u64
    {
        return Err(super::super::STALE);
    }
    Ok(())
}
fn enrol_statement(pid: &str, user: &str) -> WithQuery {
    // The enrolment view grants insert only; do not read protected member fields.
    let write = Query::insert()
        .into_table(("private", "path_enrol_members"))
        .columns(["program_id", "user_id"])
        .values_panic([uuid(pid), uuid(user)])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("learning_program_members", "created", uuid(pid)),
        None,
    )
}
pub(in crate::invoice_repository::pathways) async fn enrol_member(
    db: &mut PgConnection,
    pid: &str,
    user: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(&enrol_statement(pid, user));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn path_program_create_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 6]> = LazyLock::new(|| {
        [
            create_program_statement("", "", "", "", false, None),
            update_statement(
                "",
                1,
                2,
                Change::Details {
                    title: "",
                    description: "",
                    sequential: false,
                    archived: None,
                },
            ),
            update_statement("", 1, 2, Change::Rules(String::new())),
            update_statement("", 1, 2, Change::Curriculum),
            delete_steps_statement(""),
            enrol_statement("", ""),
        ]
        .map(wire)
    });
    static QUERIES: LazyLock<[&str; 7]> = LazyLock::new(|| {
        [
            &SQL[0],
            &SQL[1],
            &SQL[2],
            &SQL[3],
            &SQL[4],
            path_step_signature(),
            &SQL[5],
        ]
    });
    static HOOKS: LazyLock<[Hook; 3]> = LazyLock::new(|| {
        [
            ("private.learning_programs", "id", "all", &QUERIES[..4]),
            (
                "private.learning_program_courses",
                "program_id",
                "all",
                &QUERIES[4..6],
            ),
            (
                "private.learning_program_members",
                "program_id",
                "all",
                &QUERIES[6..],
            ),
        ]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_batches_bind_course_and_title_and_match_both_gates() {
        let sql = wire(insert_steps_statement(
            "program-probe",
            vec![("course-probe".to_string(), "title-probe".to_string()); 3],
        ));
        assert!(!sql.contains("-probe"));
        assert_eq!(sql, path_step_signature());
        assert!(
            path_program_create_hooks()
                .iter()
                .any(|hook| hook.0 == "private.learning_program_courses"
                    && hook.3.contains(&sql.as_str()))
        );
    }
}
