use super::{PgConnection, Result, Subject};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::postgres::PgRow;

pub(super) async fn subject(db: &mut PgConnection) -> Result<Option<Subject>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("installation_id"), "installation_id")
            .columns([
                "edition",
                "email",
                "release",
                "local_admin",
                "recipient",
                "licensed",
            ])
            .from(("private", "academy_support_actor")),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(
        |(id, installation, edition, email, release, admin, recipient, licensed)| Subject {
            id,
            installation,
            edition,
            email,
            release,
            admin,
            recipient,
            licensed,
        },
    ))
}

fn grant_select(view: &'static str) -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("grantee_id"), "grantee_id")
        .column("grantee_email")
        .expr_as(text("granted_by"), "granted_by")
        .column("scope")
        .expr_as(text("course_id"), "course_id")
        .columns(["purpose", "duration_minutes"])
        .expr_as(text("granted_at"), "granted_at")
        .expr_as(text("expires_at"), "expires_at")
        .expr_as(text("revoked_at"), "revoked_at")
        .expr_as(text("revoked_by"), "revoked_by")
        .from(("private", view))
        .to_owned()
}

pub(super) async fn lock_grant(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(grant_select("academy_support_lock_grant").lock_shared());
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn prior(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&grant_select("academy_support_visible"));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn grants(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        grant_select("academy_support_visible")
            .order_by(("academy_support_visible", "granted_at"), Order::Desc)
            .order_by(("academy_support_visible", "id"), Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn lock_roles(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_support_lock_roles"))
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn course_exists(db: &mut PgConnection) -> Result<bool> {
    let select = Query::select()
        .column("id")
        .from(("private", "academy_support_course_facts"))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn published(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("published")
            .from(("private", "academy_support_course_facts")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn recipient(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_support_recipient_lookup")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) struct Issue<'a> {
    pub(super) id: &'a str,
    pub(super) subject: &'a Subject,
    pub(super) recipient: &'a str,
    pub(super) email: &'a str,
    pub(super) scope: &'a str,
    pub(super) course: Option<&'a str>,
    pub(super) purpose: &'a str,
    pub(super) minutes: i32,
    pub(super) now: String,
    pub(super) expires: String,
}

pub(super) async fn issue(db: &mut PgConnection, i: Issue<'_>) -> Result<()> {
    sqlx::query(crate::admin_activity::ISSUE)
        .bind(i.id)
        .bind(&i.subject.installation)
        .bind(i.recipient)
        .bind(i.email)
        .bind(&i.subject.id)
        .bind(i.scope)
        .bind(i.course)
        .bind(i.purpose)
        .bind(i.minutes)
        .bind(i.now)
        .bind(i.expires)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn revoke(db: &mut PgConnection, now: String) -> Result<()> {
    sqlx::query(crate::admin_activity::REVOKE)
        .bind(now)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn reads(db: &mut PgConnection) -> Result<Vec<(i64, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .expr_as(text("actor_id"), "actor_id")
            .expr_as(text("accessed_at"), "accessed_at")
            .from(("private", "academy_support_audit_reads"))
            .order_by(("academy_support_audit_reads", "accessed_at"), Order::Desc)
            .order_by("id", Order::Desc)
            .limit(100),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn record_read(db: &mut PgConnection, id: &str, now: String) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_support_record_read"))
            .columns(["grant_id", "actor_id", "accessed_at"])
            .values_panic([
                uuid(id),
                Func::cust("auth.uid").into(),
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
