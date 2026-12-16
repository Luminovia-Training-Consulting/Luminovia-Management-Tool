//! Installation pinning, locked licence snapshots and compare-and-set writes.
use super::{PgConnection, Result, Terms, require};
use luminovia_backend::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::postgres::PgRow;

const LICENCE: (&str, &str) = ("private", "installation_verified_licence");
fn stamp(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
fn terms(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as("jsonb")
}

pub(super) async fn populated(db: &mut PgConnection) -> Result<bool> {
    let mut any = Expr::val(false);
    for table in [
        ("auth", "users"),
        ("public", "profiles"),
        ("public", "organisations"),
        ("public", "course_runs"),
        ("public", "jobs"),
        ("public", "contracts"),
        ("public", "invoices"),
        ("public", "documents"),
        ("public", "messages"),
    ] {
        any = any.or(Expr::exists(
            Query::select().expr(Expr::val(true)).from(table).take(),
        ));
    }
    let (sql, args) = statement(Query::select().expr(any));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn pin(db: &mut PgConnection, t: &Terms) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "installation_identity"))
            .value("installation_id", uuid(&t.installation_id))
            .value("edition", t.edition.clone())
            .value("pinned_at", stamp(&jiff::Timestamp::now().to_string()))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal")),
    );
    require(
        sqlx::query_with(sql, args)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}
pub(super) async fn stored(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    let mut q = Query::select();
    for field in ["terms", "starts_at", "expires_at", "grace_until"] {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.from(LICENCE)
            .and_where(Expr::col("installation_id").eq(uuid(id)))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
fn owner() -> Expr {
    let actor = Expr::from(Func::cust("pg_catalog.current_user"));
    let owned = Query::select()
        .column("oid")
        .from(("pg_catalog", "pg_class"))
        .and_where(
            Expr::col("oid").eq(Expr::val("private.installation_verified_licence")
                .cast_as("text")
                .cast_as("regclass")),
        )
        .and_where(
            Expr::from(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("relowner")))
                .eq(actor.clone()),
        )
        .take();
    let deliveries = Expr::val("private.company_course_webhook_deliveries").cast_as("text");
    let privilege = |name: &'static str| {
        Expr::from(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(deliveries.clone())
                .arg(name),
        )
    };
    Expr::from(Func::cust("pg_catalog.session_user"))
        .eq(actor)
        .and(Expr::exists(owned))
        .and(privilege("UPDATE"))
        .and(privilege("SELECT"))
        .and(
            Expr::from(
                Func::cust("pg_catalog.row_security_active").arg(deliveries.cast_as("regclass")),
            )
            .not(),
        )
}
pub(super) async fn predecessor(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("issued_at"), "issued_at")
            .expr_as(text("terms"), "terms")
            .expr_as(owner(), "owner")
            .from(LICENCE)
            .and_where(Expr::col("installation_id").eq(uuid(id)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn downgrade(db: &mut PgConnection, context: Option<(&str, &str)>) -> Result<()> {
    let (id, release) = context.map_or_else(
        || (Expr::val(""), ""),
        |(id, release)| (uuid(id).cast_as("text"), release),
    );
    let local = |name: &'static str, v: Expr| {
        Func::cust("pg_catalog.set_config")
            .arg(name)
            .arg(v)
            .arg(true)
    };
    let (sql, args) = statement(
        Query::select()
            .expr(local("luminovia.academy_downgrade", id))
            .expr(local(
                "luminovia.academy_previous_release",
                Expr::val(release.to_owned()),
            )),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn write(
    db: &mut PgConnection,
    t: &Terms,
    raw: &str,
    previous: Option<&str>,
    existing: bool,
) -> Result<()> {
    let (sql, args) = if existing {
        let mut q = Query::update();
        q.table(LICENCE)
            .value("terms", terms(raw))
            .value("issued_at", stamp(&t.issued_at))
            .value("starts_at", stamp(&t.starts_at))
            .value("expires_at", stamp(&t.expires_at))
            .value("grace_until", stamp(&t.grace_until))
            .and_where(Expr::col("installation_id").eq(uuid(&t.installation_id)))
            .and_where(Expr::col("issued_at").lt(stamp(&t.issued_at)));
        if let Some(old) = previous {
            q.and_where(Expr::col("terms").eq(terms(old)));
        }
        statement(&q)
    } else {
        require(previous.is_none())?;
        statement(
            Query::insert()
                .into_table(LICENCE)
                .columns([
                    "installation_id",
                    "terms",
                    "issued_at",
                    "starts_at",
                    "expires_at",
                    "grace_until",
                ])
                .values_panic([
                    uuid(&t.installation_id),
                    terms(raw),
                    stamp(&t.issued_at),
                    stamp(&t.starts_at),
                    stamp(&t.expires_at),
                    stamp(&t.grace_until),
                ]),
        )
    };
    require(
        sqlx::query_with(sql, args)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}
pub(super) async fn cancel_pending(db: &mut PgConnection, release: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "company_course_webhook_deliveries"))
            .value("state", Expr::Constant("cancelled".into()))
            .value("lease_token", Expr::null())
            .and_where(Expr::col("state").eq(Expr::Constant("pending".into())))
            .and_where(Expr::col("academy_release_commit").eq(release.to_owned()))
            .and_where(
                Expr::col("event_type")
                    .is_in(["course.exam_published", "course.completion_changed"]),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn verify(db: &mut PgConnection, id: &str, raw: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("installation_id")
            .from(LICENCE)
            .and_where(Expr::col("installation_id").eq(uuid(id)))
            .and_where(Expr::col("terms").eq(terms(raw))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
