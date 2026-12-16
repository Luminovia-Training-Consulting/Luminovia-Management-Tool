//! All reads and writes use the authorized deployment on the current transaction.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

fn timestamp(at: String) -> Expr {
    Expr::val(at).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn prune(db: &mut PgConnection, at: String, version: i32) -> Result<(), Error> {
    let (s, a) = statement(
        Query::delete()
            .from_table(("private", "lw_tokens"))
            .and_where(
                Expr::col("expires_at")
                    .lte(timestamp(at))
                    .or(Expr::col("registration_version").ne(version)),
            ),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn reserve(
    db: &mut PgConnection,
    deployment: &str,
    id: String,
    expires: String,
) -> Result<bool, Error> {
    let expiry = timestamp(expires);
    let mut q = Query::select();
    q.expr(uuid(deployment))
        .expr(Expr::val(id))
        .expr(expiry.clone())
        .and_where(expiry.gt(Func::cust("pg_catalog.clock_timestamp")));
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "lw_assertions"))
            .columns(["registration_id", "assertion_id", "expires_at"])
            .select_from(q)
            .expect("three assertion fields")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn respond(
    db: &mut PgConnection,
    selection: Option<String>,
) -> Result<Option<PgRow>, Error> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "lw_stage"))
            .value("responded", true)
            .value(
                "selection",
                Expr::val(selection).cast_as("text").cast_as("jsonb"),
            )
            .and_where(Expr::col("responded").eq(false))
            .returning(Query::returning().exprs([text("id"), Expr::col("portal_origin")])),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn full(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "lw_existing"))
            .limit(1)
            .offset(19),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn consume(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(Query::delete().from_table(("private", "lw_grant")));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn roster(
    db: &mut PgConnection,
    deployment: &str,
    people: Vec<String>,
    after: Option<String>,
    limit: u64,
) -> Result<Vec<PgRow>, Error> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let mut source = Query::select();
    source.expr(uuid(deployment)).expr(
        Func::cust("unnest").arg(
            Expr::val(people.clone())
                .cast_as("text[]")
                .cast_as("uuid[]"),
        ),
    );
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "lw_new_subjects"))
            .columns(["registration_id", "user_id"])
            .select_from(source)
            .expect("two subject fields")
            .on_conflict(
                OnConflict::columns(["registration_id", "user_id"])
                    .do_nothing()
                    .to_owned(),
            ),
    );
    sqlx::query_with(s, a).execute(&mut *db).await?;
    let mut q = Query::select();
    q.expr(text("user_id"))
        .expr(text("subject_id"))
        .from(("private", "lw_subjects"))
        .and_where(uuid_set("user_id", &people))
        .order_by("subject_id", Order::Asc)
        .limit(limit);
    if let Some(cursor) = after {
        q.and_where(Expr::col("subject_id").gt(uuid(&cursor)));
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn results(
    db: &mut PgConnection,
    subject: Option<String>,
    after: Option<String>,
    limit: u64,
) -> Result<Vec<PgRow>, Error> {
    let mut member = Query::select();
    member
        .column("user_id")
        .from(("private", "lw_learners"))
        .and_where(Expr::col("user_id").equals(("s", "user_id")));
    let mut q = Query::select();
    q.expr(Expr::col(("g", "subject_id")).cast_as("text"))
        .expr(Expr::col(("g", "score_ratio")).cast_as("text"))
        .column(("g", "comment"))
        .from_as(("private", "lw_results"), "g")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lw_subjects"),
            "s",
            Expr::col(("g", "registration_id"))
                .equals(("s", "registration_id"))
                .and(Expr::col(("g", "subject_id")).equals(("s", "subject_id"))),
        )
        .and_where(Expr::exists(member))
        .and_where(
            Expr::col(("g", "score_ratio"))
                .is_not_null()
                .or(Expr::col(("g", "comment")).is_not_null()),
        )
        .order_by(("g", "subject_id"), Order::Asc)
        .limit(limit);
    if let Some(id) = subject {
        q.and_where(Expr::col(("g", "subject_id")).eq(uuid(&id)));
    }
    if let Some(id) = after {
        q.and_where(Expr::col(("g", "subject_id")).gt(uuid(&id)));
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) struct Pending<'a> {
    pub id: String,
    pub client: String,
    pub title: &'a str,
    pub login: &'a str,
    pub redirect: &'a str,
    pub target: &'a str,
    pub roster: bool,
    pub grades: bool,
    pub picker: Option<&'a str>,
    pub scopes: &'a [String],
}
pub(super) async fn register(
    db: &mut PgConnection,
    p: Pending<'_>,
) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.expr(uuid(&p.id))
        .column("run_id")
        .expr(Expr::val(p.title.to_owned()))
        .expr(Expr::val(p.client).cast_as("text"))
        .expr(Expr::val(p.login.to_owned()))
        .expr(Expr::val(p.redirect.to_owned()))
        .expr(Expr::val(p.target.to_owned()))
        .expr(Expr::val(false))
        .column("verification_key")
        .expr(Expr::val(p.roster))
        .expr(Expr::val(p.grades))
        .expr(Expr::val(p.picker.map(str::to_owned)))
        .expr(Expr::val(p.scopes.to_vec()).cast_as("text[]"))
        .from(("private", "lw_manager"));
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "lw_pending"))
            .columns([
                "id",
                "run_id",
                "title",
                "client_id",
                "login_uri",
                "redirect_uri",
                "target_uri",
                "active",
                "tool_public_key",
                "nrps_enabled",
                "ags_enabled",
                "deep_link_uri",
                "registration_scopes",
            ])
            .select_from(q)
            .expect("all pending fields")
            .returning(Query::returning().exprs([text("id"), Expr::col("client_id")])),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
