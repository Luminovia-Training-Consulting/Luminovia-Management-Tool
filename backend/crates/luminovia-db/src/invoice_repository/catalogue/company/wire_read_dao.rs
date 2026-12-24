use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

/// Arguments for creating or updating a company record.
#[derive(Default)]
pub(super) struct CompanyArgs<'a> {
    pub(super) key: &'a str,
    pub(super) name: &'a str,
    pub(super) country: Option<&'a str>,
    pub(super) zone: &'a str,
    pub(super) industry: &'a str,
    pub(super) city: &'a str,
    pub(super) tags: Vec<String>,
    pub(super) date: Option<String>,
}

fn create_company(company: CompanyArgs<'_>) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "catalogue_org_company"))
        .columns([
            "id",
            "name",
            "country",
            "time_zone",
            "industry",
            "city",
            "tags",
            "archived_at",
        ])
        .values_panic([
            builder::uuid(company.key),
            Expr::val(company.name.to_owned()),
            Expr::val(company.country.map(str::to_owned)),
            Expr::val(company.zone.to_owned()),
            Expr::val(company.industry.to_owned()),
            Expr::val(company.city.to_owned()),
            Expr::val(company.tags),
            Expr::val(company.date)
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("organisations", "created", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn create(
    db: &mut PgConnection,
    company: CompanyArgs<'_>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = builder::statement(&create_company(company));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

fn update_company(company: CompanyArgs<'_>) -> WithQuery {
    let write = Query::update()
        .table(("private", "catalogue_org_company"))
        .value("name", company.name.to_owned())
        .value("country", Expr::val(company.country.map(str::to_owned)))
        .value("time_zone", company.zone.to_owned())
        .value("industry", company.industry.to_owned())
        .value("city", company.city.to_owned())
        .value("tags", Expr::val(company.tags))
        .value(
            "archived_at",
            Expr::val(company.date)
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(builder::uuid(company.key)))
        .returning_all()
        .to_owned();
    business_write(
        write,
        business("organisations", "updated", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn update(
    db: &mut PgConnection,
    company: CompanyArgs<'_>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = builder::statement(&update_company(company));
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

pub fn company_activity_hooks() -> &'static [Hook] {
    static CREATE: LazyLock<String> =
        LazyLock::new(|| wire(create_company(CompanyArgs::default())));
    static UPDATE: LazyLock<String> =
        LazyLock::new(|| wire(update_company(CompanyArgs::default())));
    static QUERIES: LazyLock<[&str; 2]> = LazyLock::new(|| [CREATE.as_str(), UPDATE.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.organisations", "id", "all", &*QUERIES)]);
    &*HOOKS
}
