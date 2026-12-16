//! Scoped queries for course exchange intake.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgFunc};
use sqlx::{Error, PgConnection};

pub(super) async fn topics(
    db: &mut PgConnection,
    kinds: Vec<&str>,
) -> Result<Vec<(String, String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["kind", "label_de", "label_en"])
            .from(("private", "import_topics"))
            .and_where(
                Expr::col("kind").eq(PgFunc::any(
                    Expr::val(kinds.into_iter().map(str::to_owned).collect::<Vec<_>>())
                        .cast_as("text[]"),
                )),
            )
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn budget(
    db: &mut PgConnection,
    template: &str,
    amount: String,
    currency: &str,
    unit: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "import_budget"))
            .columns(["template_id", "amount", "currency", "rate_unit"])
            .values_panic([
                uuid(template),
                Expr::val(amount).cast_as("text").cast_as("numeric"),
                Expr::val(currency),
                Expr::val(unit),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn template_statement(
    title: &str,
    description: &str,
    syllabus: &str,
    prerequisites: &str,
    company: &str,
    exam_required: bool,
) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::insert()
        .into_table(("private", "import_templates"))
        .columns([
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "owner_organisation_id",
            "exam_required",
        ])
        .values_panic([
            Expr::val(title.to_owned()),
            Expr::val(description.to_owned()),
            Expr::val(syllabus.to_owned()),
            Expr::val(prerequisites.to_owned()),
            uuid(company),
            Expr::val(exam_required),
        ])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("course_templates", "created", Expr::col(("c", "id")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

pub fn import_template_activity_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(template_statement("", "", "", "", "", false))
    });
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create_template(
    db: &mut PgConnection,
    title: &str,
    description: &str,
    syllabus: &str,
    prerequisites: &str,
    company: &str,
    exam_required: bool,
) -> Result<String, Error> {
    let (sql, args) = statement(&template_statement(
        title,
        description,
        syllabus,
        prerequisites,
        company,
        exam_required,
    ));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
