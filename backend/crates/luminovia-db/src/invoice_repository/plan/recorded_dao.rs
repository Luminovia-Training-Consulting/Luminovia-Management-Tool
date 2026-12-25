use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    ReadError,
    activity_dao::{business, business_write, revised_by, wire},
    builder::{statement, text, uuid},
    taxonomy,
};
use sea_query::{Expr, ExprTrait, Func, InsertStatement, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
#[derive(Default)]
pub(super) struct Record<'a> {
    pub run: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub customer: &'a str,
    pub delivery: &'a str,
    pub location: Option<&'a str>,
    pub zone: &'a str,
    pub terms: &'a str,
}
fn zero() -> Expr {
    Expr::Constant(0.into())
}
impl Record<'_> {
    fn query(self) -> WithQuery {
        let insert = Query::insert()
            .into_table(("private", "plan_cat_records"))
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
            ])
            .values_panic([
                uuid(self.run),
                Expr::val(self.title),
                Expr::val(self.description),
                Expr::val(self.customer),
                Expr::val(self.delivery),
                Expr::val(self.location.map(str::to_owned)),
                Expr::val(self.zone),
                Expr::val("filled"),
                zero(),
                Expr::val("EUR"),
                Expr::val("fixed_total"),
                zero(),
                Expr::val(self.terms),
                Expr::Constant(false.into()),
                crate::invoice_repository::builder::auth_uid(),
                Expr::Constant(true.into()),
            ])
            .returning(Query::returning().columns(["id", "terms_version"]))
            .take();
        business_write(
            insert,
            business("jobs", "created", Expr::col(("c", "id"))),
            Some(
                Query::select()
                    .expr(text("id"))
                    .column("terms_version")
                    .take(),
            ),
        )
    }
    pub(super) async fn save(self, db: &mut PgConnection) -> Result<(String, i32), sqlx::Error> {
        let (sql, args) = statement(&self.query());
        sqlx::query_as_with(sql, args).fetch_one(db).await
    }
}
fn topics(job: &str, ids: Vec<String>) -> InsertStatement {
    Query::insert()
        .into_table(("private", "plan_cat_requirements"))
        .columns(["job_id", "topic_id"])
        .select_from_checked(
            Query::select()
                .expr(uuid(job))
                .expr(Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")))
                .take(),
        )
        .take()
}
pub(super) async fn requirements(
    db: &mut PgConnection,
    job: &str,
    ids: Vec<String>,
) -> Result<(), ReadError> {
    taxonomy::topics(db, &ids, RecordedWrite::Topics.signature()).await?;
    let (sql, args) = statement(&topics(job, ids));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn claim(job: &str, user: &str, key: &str, terms: &str, version: i32) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "plan_cat_claims"))
        .columns([
            "job_id",
            "lecturer_id",
            "idempotency_key",
            "amount",
            "total_amount",
            "currency",
            "rate_unit",
            "terms",
            "terms_version",
        ])
        .values_panic([
            uuid(job),
            uuid(user),
            uuid(key),
            zero(),
            zero(),
            Expr::val("EUR"),
            Expr::val("fixed_total"),
            Expr::val(terms),
            Expr::val(version),
        ])
        .returning_col("id")
        .take();
    crate::invoice_repository::intake_dao::confirmed_claim(write)
}
pub(super) async fn assign(
    db: &mut PgConnection,
    job: &str,
    user: &str,
    key: &str,
    terms: &str,
    version: i32,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&claim(job, user, key, terms, version));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn publication(run: &str) -> WithQuery {
    revised_by(
        Query::update()
            .table(("private", "plan_cat_runs"))
            .value("published", Expr::Constant(true.into()))
            .and_where(Expr::col("id").eq(uuid(run)))
            .take(),
        "course_runs",
        "plan_cat_runs",
        "id",
        Expr::Constant(1.into()),
    )
}
pub(super) async fn publish(
    db: &mut PgConnection,
    run: &str,
) -> Result<sqlx::postgres::PgQueryResult, ReadError> {
    taxonomy::arm(db, RecordedWrite::Publish.signature()).await?;
    let (sql, args) = statement(&publication(run));
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
#[derive(Clone, Copy)]
pub enum RecordedWrite {
    Record,
    Claim,
    Publish,
    Topics,
}
static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
    [
        wire(Record::default().query()),
        wire(claim("", "", "", "", 0)),
        wire(publication("")),
        statement(&topics("", vec![])).0.0,
    ]
});
impl RecordedWrite {
    pub fn signature(self) -> &'static str {
        &SQL[self as usize]
    }
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn recorded_hooks() -> &'static [Hook] {
    static TEXT: LazyLock<[&str; 4]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 3]> = LazyLock::new(|| {
        [
            ("public.jobs", "id", "all", &TEXT[..1]),
            ("public.job_claims", "id", "all", &TEXT[1..2]),
            ("public.course_runs", "id", "all", &TEXT[2..3]),
        ]
    });
    &*HOOKS
}
#[test]
fn recorded_signatures_keep_terms_locations_and_topics_bound() {
    assert_eq!(
        RecordedWrite::Record.signature(),
        wire(
            Record {
                location: Some("Berlin"),
                terms: "private",
                ..Default::default()
            }
            .query()
        )
    );
    assert_eq!(
        RecordedWrite::Claim.signature(),
        wire(claim("job", "user", "key", "terms", 4))
    );
    assert!(RecordedWrite::Claim.signature().contains("claim.confirmed"));
    assert_eq!(
        RecordedWrite::Topics.signature(),
        statement(&topics("job", vec!["id".into()])).0.0
    );
}
