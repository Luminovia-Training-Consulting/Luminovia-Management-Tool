use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn create_company(
    key: &str,
    name: &str,
    country: Option<&str>,
    zone: &str,
    industry: &str,
    city: &str,
    tags: Vec<String>,
    date: Option<String>,
) -> WithQuery {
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
            builder::uuid(key),
            Expr::val(name.to_owned()),
            Expr::val(country.map(str::to_owned)),
            Expr::val(zone.to_owned()),
            Expr::val(industry.to_owned()),
            Expr::val(city.to_owned()),
            Expr::val(tags),
            Expr::val(date).cast_as("text").cast_as("timestamptz"),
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
    key: &str,
    name: &str,
    country: Option<&str>,
    zone: &str,
    industry: &str,
    city: &str,
    tags: Vec<String>,
    date: Option<String>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = builder::statement(&create_company(
        key, name, country, zone, industry, city, tags, date,
    ));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

fn update_company(
    key: &str,
    name: &str,
    country: Option<&str>,
    zone: &str,
    industry: &str,
    city: &str,
    tags: Vec<String>,
    date: Option<String>,
) -> WithQuery {
    let write = Query::update()
        .table(("private", "catalogue_org_company"))
        .value("name", name.to_owned())
        .value("country", Expr::val(country.map(str::to_owned)))
        .value("time_zone", zone.to_owned())
        .value("industry", industry.to_owned())
        .value("city", city.to_owned())
        .value("tags", Expr::val(tags))
        .value(
            "archived_at",
            Expr::val(date).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(builder::uuid(key)))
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
    key: &str,
    name: &str,
    country: Option<&str>,
    zone: &str,
    industry: &str,
    city: &str,
    tags: Vec<String>,
    date: Option<String>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = builder::statement(&update_company(
        key, name, country, zone, industry, city, tags, date,
    ));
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
        LazyLock::new(|| wire(create_company("", "", None, "", "", "", vec![], None)));
    static UPDATE: LazyLock<String> =
        LazyLock::new(|| wire(update_company("", "", None, "", "", "", vec![], None)));
    static QUERIES: LazyLock<[&str; 2]> = LazyLock::new(|| [CREATE.as_str(), UPDATE.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.organisations", "id", "all", &*QUERIES)]);
    &*HOOKS
}
