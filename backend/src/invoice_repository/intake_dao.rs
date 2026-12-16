//! Shared run, staffing and document writes for course and training-block imports.
use super::{
    ReadError,
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
    taxonomy,
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, InsertStatement, JoinType, Query,
    SelectStatement, UpdateStatement, WithQuery,
};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;
fn actor() -> Expr {
    Func::cust("auth.uid").into()
}
fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn create(mut write: InsertStatement, table: &'static str) -> WithQuery {
    write.returning_col("id");
    business_write(
        write,
        business(table, "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
fn revise(
    mut write: UpdateStatement,
    view: &'static str,
    table: &'static str,
    result: SelectStatement,
) -> WithQuery {
    write.returning_all();
    let fields = |alias: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(alias)))
            .sub(fixed("updated_at").cast_as("text"))
            .sub(fixed("last_seen_at").cast_as("text"))
    };
    let mut events = business(table, "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(fields("c").ne(fields("previous"))),
        );
    if table == "documents" {
        events
            .and_where(Expr::col(("c", "kind")).eq(fixed("material")))
            .and_where(Expr::col(("c", "scope")).is_in([fixed("job_before"), fixed("job_after")]));
    }
    business_write(write, events, Some(result))
}

#[derive(Default)]
pub(super) struct Run<'a> {
    pub template: &'a str,
    pub company: &'a str,
    pub zone: &'a str,
    pub delivery: &'a str,
    pub venue: &'a str,
    pub language: Option<&'a str>,
    pub origin: &'a str,
}
fn run(a: Run<'_>) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "import_runs"))
            .columns([
                "template_id",
                "organisation_id",
                "time_zone",
                "delivery_type",
                "venue",
                "teaching_language",
                "published",
                "creation_origin",
            ])
            .values_panic([
                uuid(a.template),
                uuid(a.company),
                Expr::val(a.zone),
                Expr::val(a.delivery),
                Expr::val(a.venue),
                Expr::val(a.language.map(str::to_owned)),
                Expr::Constant(false.into()),
                Expr::val(a.origin),
            ])
            .take(),
        "course_runs",
    )
}
fn block_run(template: &str, org: &str, origin: &str) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "block_load_runs"))
            .columns([
                "template_id",
                "organisation_id",
                "time_zone",
                "creation_origin",
            ])
            .values_panic([
                uuid(template),
                uuid(org),
                fixed("Europe/Berlin"),
                Expr::val(origin),
            ])
            .take(),
        "course_runs",
    )
}
fn publish(id: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "import_runs"))
        .value("published", Expr::Constant(true.into()))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("published").not())
        .returning_col("id")
        .take();
    business_write(
        write,
        business("course_runs", "updated", Expr::col(("c", "id"))),
        None,
    )
}
fn block_job(run: &str, title: &str) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "block_load_jobs"))
            .columns([
                "course_run_id",
                "title",
                "description",
                "customer_name",
                "delivery_type",
                "time_zone",
                "status",
                "amount",
                "total_amount",
                "currency",
                "rate_unit",
                "terms",
                "requires_contract",
                "created_by",
            ])
            .values_panic([
                uuid(run),
                Expr::val(title),
                fixed(""),
                fixed("Luminovia Management"),
                fixed("online"),
                fixed("Europe/Berlin"),
                fixed("draft"),
                Expr::Constant(0.into()),
                Expr::Constant(0.into()),
                fixed("EUR"),
                fixed("fixed_total"),
                fixed(""),
                Expr::Constant(true.into()),
                actor(),
            ])
            .take(),
        "jobs",
    )
}
#[derive(Default)]
pub(super) struct Offer<'a> {
    pub job: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub terms: &'a str,
    pub fee: String,
    pub delivery: &'a str,
    pub location: Option<&'a str>,
    pub next: i32,
    pub capacity: i32,
}
fn edit(o: Offer<'_>) -> WithQuery {
    let value = Expr::val(o.fee).cast_as("text").cast_as("numeric");
    let write = Query::update()
        .table(("private", "block_edit_jobs"))
        .value("title", o.title)
        .value("description", o.description)
        .value("terms", o.terms)
        .value("amount", value.clone())
        .value("total_amount", value)
        .value("delivery_type", o.delivery)
        .value(
            "location",
            Func::coalesce([
                Expr::val(o.location.map(str::to_owned)),
                Expr::col("location"),
            ]),
        )
        .value("terms_version", o.next)
        .value("capacity", o.capacity)
        .and_where(Expr::col("id").eq(uuid(o.job)))
        .take();
    revise(
        write,
        "block_edit_jobs",
        "jobs",
        Query::select()
            .columns(["title", "description", "delivery_type", "location"])
            .take(),
    )
}
fn delivery(kind: &str, venue: Option<&str>) -> WithQuery {
    let write = Query::update()
        .table(("private", "block_edit_runs"))
        .value("delivery_type", kind)
        .value("venue", venue.map(str::to_owned))
        .take();
    revise(
        write,
        "block_edit_runs",
        "course_runs",
        Query::select().column("id").take(),
    )
}
fn material(scope: &str, job: &str, id: &str, version: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "act_import_uploads"))
        .value("scope", scope)
        .value("job_id", uuid(job))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("current_version_id").eq(uuid(version)))
        .and_where(Expr::col("scope").eq(fixed("personal")))
        .take();
    revise(
        write,
        "act_import_uploads",
        "documents",
        Query::select().column("id").take(),
    )
}

fn claim(job: &str, teacher: &str, key: &str, contract: Option<&str>) -> WithQuery {
    let rows = Query::select()
        .column("id")
        .expr(uuid(teacher))
        .expr(uuid(key))
        .expr(Expr::Constant(0.into()))
        .expr(Expr::Constant(0.into()))
        .expr(fixed("EUR"))
        .expr(fixed("fixed_total"))
        .columns(["terms", "terms_version"])
        .expr(
            Expr::val(contract.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .from(("private", "import_jobs"))
        .and_where(Expr::col("id").eq(uuid(job)))
        .take();
    let write = Query::insert()
        .into_table(("private", "import_claims"))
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
            "contract_id",
        ])
        .select_from(rows)
        .expect("fixed claim fields")
        .returning_col("id")
        .take();
    confirmed_claim(write)
}

pub(super) fn confirmed_claim(write: sea_query::InsertStatement) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(
        Query::insert()
            .into_table(("private", "command_transitions"))
            .columns(["actor_id", "action", "resource_id"])
            .select_from(
                Query::select()
                    .expr(actor())
                    .expr(fixed("claim.confirmed"))
                    .column("id")
                    .from("changed")
                    .take(),
            )
            .expect("fixed claim transition")
            .take(),
    );
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(
        Query::insert()
            .into_table(("private", "command_business_activity"))
            .columns(["actor_id", "action", "resource_id", "resource_kind"])
            .select_from(business("job_claims", "created", Expr::col(("c", "id"))))
            .expect("fixed claim activity")
            .take(),
    );
    let mut q = WithQuery::new();
    q.cte(changed)
        .cte(notified)
        .cte(recorded)
        .query(Query::select().expr(text("id")).from("changed").take());
    q
}

async fn created(db: &mut PgConnection, q: WithQuery) -> Result<String, Error> {
    let (sql, args) = statement(&q);
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
async fn changed(db: &mut PgConnection, q: WithQuery) -> Result<u64, Error> {
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn create_run(db: &mut PgConnection, input: Run<'_>) -> Result<String, ReadError> {
    taxonomy::arm(db, IntakeWrite::Run.signature()).await?;
    Ok(created(db, run(input)).await?)
}
pub(super) async fn create_block(
    db: &mut PgConnection,
    template: &str,
    org: &str,
    origin: &str,
) -> Result<String, ReadError> {
    taxonomy::arm(db, IntakeWrite::BlockRun.signature()).await?;
    Ok(created(db, block_run(template, org, origin)).await?)
}
pub(super) async fn publish_run(db: &mut PgConnection, id: &str) -> Result<u64, ReadError> {
    taxonomy::arm(db, IntakeWrite::Publish.signature()).await?;
    Ok(changed(db, publish(id)).await?)
}
pub(super) async fn create_job(
    db: &mut PgConnection,
    run: &str,
    title: &str,
) -> Result<String, Error> {
    created(db, block_job(run, title)).await
}
pub(super) async fn assign(
    db: &mut PgConnection,
    job: &str,
    teacher: &str,
    key: &str,
    contract: Option<&str>,
) -> Result<String, Error> {
    created(db, claim(job, teacher, key, contract)).await
}
pub(super) async fn edit_job(
    db: &mut PgConnection,
    o: Offer<'_>,
) -> Result<(String, String, String, Option<String>), Error> {
    let (sql, args) = statement(&edit(o));
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
pub(super) async fn set_delivery(
    db: &mut PgConnection,
    kind: &str,
    venue: Option<&str>,
) -> Result<u64, Error> {
    changed(db, delivery(kind, venue)).await
}
pub(super) async fn attach(
    db: &mut PgConnection,
    scope: &str,
    job: &str,
    id: &str,
    version: &str,
) -> Result<u64, Error> {
    changed(db, material(scope, job, id, version)).await
}

#[derive(Clone, Copy)]
pub enum IntakeWrite {
    Run,
    BlockRun,
    Publish,
    Delivery,
    BlockJob,
    Edit,
    Material,
    Claim,
}
static SQL: LazyLock<[String; 8]> = LazyLock::new(|| {
    [
        run(Run::default()),
        block_run("", "", ""),
        publish(""),
        delivery("", None),
        block_job("", ""),
        edit(Offer::default()),
        material("", "", "", ""),
        claim("", "", "", None),
    ]
    .map(wire)
});
impl IntakeWrite {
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
pub fn intake_hooks() -> &'static [Hook] {
    static QUERIES: LazyLock<[&str; 8]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 4]> = LazyLock::new(|| {
        [
            ("public.course_runs", "id", "all", &QUERIES[..4]),
            ("public.jobs", "id", "all", &QUERIES[4..6]),
            ("public.documents", "id", "job_material", &QUERIES[6..7]),
            ("public.job_claims", "id", "all", &QUERIES[7..]),
        ]
    });
    &*HOOKS
}
#[test]
fn import_signatures_bind_optional_values() {
    assert_eq!(
        wire(claim("job", "teacher", "nonce", Some("contract"))),
        IntakeWrite::Claim.signature()
    );
    assert_eq!(
        wire(edit(Offer {
            location: Some("Berlin"),
            ..Default::default()
        })),
        IntakeWrite::Edit.signature()
    );
    assert_eq!(
        wire(run(Run {
            language: Some("de"),
            ..Default::default()
        })),
        IntakeWrite::Run.signature()
    );
    assert!(IntakeWrite::Claim.signature().contains("claim.confirmed"));
}
