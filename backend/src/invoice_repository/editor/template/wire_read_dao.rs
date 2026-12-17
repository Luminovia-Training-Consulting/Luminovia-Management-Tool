use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;

/// Template fields required to create a new course template.
#[derive(Default)]
pub(super) struct CreateTemplateArgs<'a> {
    pub(super) title: &'a str,
    pub(super) description: String,
    pub(super) syllabus: String,
    pub(super) prerequisites: String,
    pub(super) owner: Option<&'a str>,
    pub(super) exam_required: bool,
    pub(super) archived: Option<String>,
}

fn create_statement(input: CreateTemplateArgs<'_>) -> WithQuery {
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
            Expr::val(input.title.to_owned()),
            Expr::val(input.description),
            Expr::val(input.syllabus),
            Expr::val(input.prerequisites),
            Expr::val(input.owner.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
            Expr::val(input.exam_required),
            Expr::val(input.archived)
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("course_templates", "created", Expr::col(("c", "id")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn edit_template_activity_hooks() -> &'static [ActivityHook] {
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(create_statement(CreateTemplateArgs::default())));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create(
    db: &mut PgConnection,
    input: CreateTemplateArgs<'_>,
) -> Result<String, Error> {
    let (sql, args) = statement(&create_statement(input));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
