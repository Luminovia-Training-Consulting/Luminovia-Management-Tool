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

fn sessions_statement(run: &str, starts: Vec<String>, ends: Vec<String>) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    // Parallel unnest keeps each start paired with its end at every batch size.
    let times = |values: Vec<String>| {
        sea_query::Func::cust("unnest")
            .arg(Expr::val(values).cast_as("text[]").cast_as("timestamptz[]"))
    };
    let slots = Query::select()
        .expr(uuid(run))
        .expr(times(starts))
        .expr(times(ends))
        .take();
    let write = Query::insert()
        .into_table(("private", "import_sessions"))
        .columns(["course_run_id", "starts_at", "ends_at"])
        .select_from(slots)
        .expect("fixed session fields")
        .returning_col("id")
        .take();
    business_write(
        write,
        business("course_sessions", "created", Expr::col(("c", "id"))),
        None,
    )
}

fn exam_statement(run: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    // The command view only grants insert. Return a constant and journal the
    // same bound run key instead of requesting read access to any columns.
    let write = Query::insert()
        .into_table(("private", "import_exams"))
        .columns(["run_id", "required", "updated_by"])
        .values_panic([
            uuid(run),
            Expr::Constant(true.into()),
            sea_query::Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().exprs([Expr::Constant(1.into())]))
        .take();
    business_write(
        write,
        business("course_exam_settings", "created", uuid(run)),
        None,
    )
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn import_template_activity_hooks() -> &'static [Hook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            wire(template_statement("", "", "", "", "", false)),
            wire(sessions_statement("", vec![], vec![])),
            wire(exam_statement("")),
            wire(assignment(Assignment::default())),
        ]
    });
    static COMMANDS: LazyLock<[[&str; 1]; 4]> =
        LazyLock::new(|| SQL.each_ref().map(|sql| [sql.as_str()]));
    static HOOKS: LazyLock<[Hook; 4]> = LazyLock::new(|| {
        [
            ("public.jobs", "id", "all", &COMMANDS[3]),
            ("public.course_templates", "id", "all", &COMMANDS[0]),
            ("public.course_sessions", "id", "all", &COMMANDS[1]),
            (
                "private.course_exam_settings",
                "run_id",
                "all",
                &COMMANDS[2],
            ),
        ]
    });
    &*HOOKS
}

pub(super) async fn create_sessions(
    db: &mut PgConnection,
    run: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Result<(), Error> {
    let (sql, args) = statement(&sessions_statement(run, starts, ends));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn require_exam(db: &mut PgConnection, run: &str) -> Result<(), Error> {
    let (sql, args) = statement(&exam_statement(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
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

#[derive(Default)]
pub(super) struct Assignment<'a> {
    pub run: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub company: &'a str,
    pub delivery: &'a str,
    pub location: &'a str,
    pub zone: &'a str,
    pub terms: &'a str,
    pub deadline: Option<&'a str>,
}
fn assignment(a: Assignment<'_>) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::insert()
        .into_table(("private", "import_jobs"))
        .columns([
            "course_run_id",
            "title",
            "description",
            "customer_name",
            "delivery_type",
            "location",
            "time_zone",
            "status",
            "amount",
            "currency",
            "rate_unit",
            "total_amount",
            "terms",
            "requires_contract",
            "created_by",
            "company_internal",
            "claim_deadline",
        ])
        .values_panic([
            uuid(a.run),
            Expr::val(a.title),
            Expr::val(a.description),
            Expr::val(a.company),
            Expr::val(a.delivery),
            Expr::val(a.location),
            Expr::val(a.zone),
            Expr::Constant("filled".into()),
            Expr::Constant(0.into()),
            Expr::Constant("EUR".into()),
            Expr::Constant("fixed_total".into()),
            Expr::Constant(0.into()),
            Expr::val(a.terms),
            Expr::Constant(false.into()),
            sea_query::Func::cust("auth.uid").into(),
            Expr::Constant(true.into()),
            Expr::val(a.deadline.map(str::to_owned))
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning_col("id")
        .take();
    business_write(
        write,
        business("jobs", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn create_job(db: &mut PgConnection, a: Assignment<'_>) -> Result<String, Error> {
    let (sql, args) = statement(&assignment(a));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
