use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;

fn create_statement(
    title: &str,
    description: String,
    syllabus: String,
    prerequisites: String,
    owner: Option<&str>,
    exam_required: bool,
    archived: Option<String>,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "edit_template"))
        .columns([
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "owner_organisation_id",
            "exam_required",
            "archived_at",
        ])
        .values_panic([
            Expr::val(title.to_owned()),
            Expr::val(description),
            Expr::val(syllabus),
            Expr::val(prerequisites),
            Expr::val(owner.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
            Expr::val(exam_required),
            Expr::val(archived).cast_as("text").cast_as("timestamptz"),
        ])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("course_templates", "created", Expr::col(("c", "id")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

pub fn edit_template_activity_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    static SQL: LazyLock<String> = LazyLock::new(|| {
        wire(create_statement(
            "",
            String::new(),
            String::new(),
            String::new(),
            None,
            false,
            None,
        ))
    });
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create(
    db: &mut PgConnection,
    title: &str,
    description: String,
    syllabus: String,
    prerequisites: String,
    owner: Option<&str>,
    exam_required: bool,
    archived: Option<String>,
) -> Result<String, Error> {
    let (sql, args) = statement(&create_statement(
        title,
        description,
        syllabus,
        prerequisites,
        owner,
        exam_required,
        archived,
    ));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
