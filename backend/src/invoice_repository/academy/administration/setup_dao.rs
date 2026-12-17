use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::academy_activity_dao as commands;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};

pub(super) type Organisation = (String, String, String);
pub(super) struct Member {
    pub(super) id: String,
    pub(super) display_name: String,
    pub(super) active: bool,
    pub(super) confirmed: bool,
    pub(super) delegated: bool,
    pub(super) version: Option<i32>,
    pub(super) roles: Vec<String>,
}
type MemberRow = (String, String, bool, bool, bool, Option<i32>, Vec<String>);
impl From<MemberRow> for Member {
    fn from((id, display_name, active, confirmed, delegated, version, roles): MemberRow) -> Self {
        Self {
            id,
            display_name,
            active,
            confirmed,
            delegated,
            version,
            roles,
        }
    }
}
fn member_query() -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .columns([
            "display_name",
            "active",
            "confirmed",
            "delegated",
            "version",
            "roles",
        ])
        .from(("private", "academy_members"))
        .to_owned()
}

pub(super) async fn organisations(db: &mut PgConnection) -> Result<Vec<Organisation>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "time_zone"])
            .from(("private", "academy_organisations"))
            .order_by("name", Order::Asc)
            .order_by(("academy_organisations", "id"), Order::Asc)
            .limit(200),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn members(db: &mut PgConnection) -> Result<Vec<Member>> {
    let (sql, args) = statement(
        member_query()
            .order_by("display_name", Order::Asc)
            .order_by(("academy_members", "id"), Order::Asc)
            .limit(200),
    );
    let members = sqlx::query_as_with::<_, MemberRow, _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(members.into_iter().map(Member::from).collect())
}

pub(super) async fn member(db: &mut PgConnection) -> Result<Member> {
    let (sql, args) = statement(&member_query());
    let row = sqlx::query_as_with::<_, MemberRow, _>(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(row.into())
}

pub(super) async fn person(db: &mut PgConnection) -> Result<Option<(bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["active", "confirmed"])
            .from(("private", "academy_members")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn assignments(
    db: &mut PgConnection,
) -> Result<Vec<(String, Option<String>, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .expr_as(text("id"), "id")
            .column("name")
            .from(("private", "academy_member_assignments"))
            .order_by("role", Order::Asc)
            .order_by("name", Order::Asc)
            .order_by(("academy_member_assignments", "id"), Order::Asc),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn lock_installation(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("installation_id")
            .from(("private", "academy_admin_lock_installation"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_admin_lock_actor"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_admin_lock_roles"))
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}

pub(super) async fn lock_create(db: &mut PgConnection) -> Result<()> {
    let hash = Func::cust("hashtextextended")
        .arg("academy-local-organisation")
        .arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn prior(db: &mut PgConnection, request: &str) -> Result<Option<Organisation>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("organisation_id"), "organisation_id")
            .columns(["name", "time_zone"])
            .from(("private", "academy_create_requests"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn organisation(db: &mut PgConnection, id: &str) -> Result<Option<Organisation>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "time_zone"])
            .from(("private", "academy_create_organisation"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn duplicate(db: &mut PgConnection, name: &str) -> Result<bool> {
    let stored = Expr::from(Func::lower(Expr::col("name")));
    let matching = Query::select()
        .column("id")
        .from(("private", "academy_create_organisation"))
        .and_where(stored.eq(Func::lower(Expr::val(name.to_owned()))))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(matching)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn create(db: &mut PgConnection, name: &str, zone: &str) -> Result<Organisation> {
    let (sql, args) = statement(&commands::organisation(name, zone));
    Ok(sqlx::query_as_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    name: &str,
    zone: &str,
    id: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_create_requests"))
            .columns([
                "actor_id",
                "request_id",
                "name",
                "time_zone",
                "organisation_id",
            ])
            .values_panic([
                uuid(actor),
                uuid(request),
                Expr::val(name.to_owned()),
                Expr::val(zone.to_owned()),
                uuid(id),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn audit(db: &mut PgConnection, actor: &str, id: &str) -> Result<()> {
    crate::invoice_repository::journal_dao::academy_create_audit(db, actor, id).await?;
    Ok(())
}
