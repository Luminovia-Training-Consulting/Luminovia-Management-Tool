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
