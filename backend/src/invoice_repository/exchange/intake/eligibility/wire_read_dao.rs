use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{Error, PgConnection};

fn teacher_exists(table: &'static str, column: &'static str, teacher: &str) -> SelectStatement {
    Query::select()
        .expr(Expr::col(column))
        .from(("private", table))
        .and_where(Expr::col(column).eq(uuid(teacher)))
        .to_owned()
}

pub(super) async fn credentials(
    db: &mut PgConnection,
    teacher: &str,
) -> Result<(bool, bool), Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::exists(teacher_exists(
                "import_exemptions",
                "lecturer_id",
                teacher,
            )))
            .expr(Expr::exists(teacher_exists(
                "import_cvs",
                "owner_id",
                teacher,
            ))),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

pub(super) async fn roster(
    db: &mut PgConnection,
    company: &str,
    teacher: &str,
) -> Result<(bool, bool), Error> {
    let source = |table| {
        Query::select()
            .expr(Expr::col("lecturer_id"))
            .from(("private", table))
            .and_where(Expr::col("organisation_id").eq(uuid(company)))
            .and_where(Expr::col("lecturer_id").eq(uuid(teacher)))
            .to_owned()
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::exists(source("exchange_blocks")))
            .expr(Expr::exists(source("exchange_roster"))),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

pub(super) async fn rejected(
    db: &mut PgConnection,
    job: &str,
    teacher: &str,
) -> Result<bool, Error> {
    let sub = Query::select()
        .expr(Expr::col(("r", "claim_id")))
        .from_as(("private", "import_rejected"), "r")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("private", "import_claims"),
            "c",
            Expr::col(("r", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "job_id")).eq(uuid(job)))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uuid(teacher)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(sub)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn teachers(
    db: &mut PgConnection,
    account: Option<String>,
) -> Result<Vec<(String, String)>, Error> {
    use crate::invoice_repository::builder::text;
    let mut q = Query::select();
    q.expr(text("id"))
        .column("display_name")
        .from(("private", "exchange_teachers"))
        .order_by("id", sea_query::Order::Asc)
        .limit(50001);
    if let Some(id) = account {
        q.and_where(Expr::col("id").eq(uuid(&id)));
    }
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn plan(
    db: &mut PgConnection,
    job: &str,
    teacher: &str,
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let mut invited = Query::select();
    invited
        .column("job_id")
        .from(("private", "import_invitees"))
        .and_where(Expr::col("job_id").eq(uuid(job)))
        .and_where(Expr::col("lecturer_id").eq(uuid(teacher)));
    let (sql, args) = statement(
        Query::select()
            .columns(["state", "audience"])
            .expr(crate::invoice_repository::builder::text(
                "selection_ends_at",
            ))
            .expr_as(Expr::exists(invited), "invited")
            .from(("private", "import_plans"))
            .and_where(Expr::col("job_id").eq(uuid(job))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn busy(
    db: &mut PgConnection,
    teacher: &str,
    start: String,
    end: String,
) -> Result<Vec<(String, String, bool)>, Error> {
    use crate::invoice_repository::builder::text;
    use sea_query::UnionType;
    let time = |v: &str| {
        Expr::val(v.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    let ranges = |view: &'static str, column: &'static str, personal: bool| {
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .expr(Expr::Constant(personal.into()))
            .from(("private", view))
            .and_where(Expr::col(column).eq(uuid(teacher)))
            .and_where(Expr::col("starts_at").lt(time(&end)))
            .and_where(Expr::col("ends_at").gt(time(&start)))
            .to_owned()
    };
    let mut q = ranges("import_assignments", "lecturer_id", false);
    q.union(
        UnionType::All,
        ranges("import_unavailable", "user_id", false),
    )
    .union(UnionType::All, ranges("import_events", "user_id", true))
    .limit(50001);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
