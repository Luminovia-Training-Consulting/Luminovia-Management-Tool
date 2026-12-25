use super::{PgConnection, Result, Subject};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, OnConflict, Order, Query, SelectStatement,
    SubQueryStatement, WithQuery,
};
use sqlx::postgres::PgRow;
use std::sync::LazyLock;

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

#[derive(Default)]
pub(super) struct Issue<'a> {
    pub(super) id: &'a str,
    pub(super) installation: &'a str,
    pub(super) actor: &'a str,
    pub(super) recipient: &'a str,
    pub(super) email: &'a str,
    pub(super) scope: &'a str,
    pub(super) course: Option<&'a str>,
    pub(super) purpose: &'a str,
    pub(super) minutes: i32,
    pub(super) now: String,
    pub(super) expires: String,
}

fn timestamp(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
// Only an accepted write can create a receipt. The issue view has no
// SELECT permission, so only return a constant on that path.
fn journal(
    write: impl Into<SubQueryStatement>,
    actor: Expr,
    action: &'static str,
    grant: Expr,
) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let events = Query::select()
        .expr(actor)
        .expr(Expr::Constant(action.into()))
        .expr(grant)
        .from("changed")
        .take();
    let record = Query::insert()
        .into_table(("private", "journal_support"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from_checked(events)
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    let mut q = WithQuery::new();
    q.cte(changed).query(record);
    q
}
fn issue_query(i: Issue<'_>) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "academy_support_mutate_issue"))
        .columns([
            "id",
            "installation_id",
            "grantee_id",
            "grantee_email",
            "granted_by",
            "scope",
            "course_id",
            "purpose",
            "duration_minutes",
            "granted_at",
            "expires_at",
        ])
        .values_panic([
            uuid(i.id),
            uuid(i.installation),
            uuid(i.recipient),
            Expr::val(i.email),
            uuid(i.actor),
            Expr::val(i.scope),
            Expr::val(i.course.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
            Expr::val(i.purpose),
            Expr::val(i.minutes),
            timestamp(i.now),
            timestamp(i.expires),
        ])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    journal(
        write,
        crate::invoice_repository::builder::auth_uid(),
        "academy.support.granted",
        uuid(i.id),
    )
}
fn revoke_query(now: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "academy_support_mutate_revoke"))
        .value("revoked_at", timestamp(now))
        .value("revoked_by", crate::invoice_repository::builder::auth_uid())
        .and_where(Expr::col("revoked_at").is_null())
        .returning(Query::returning().columns(["id", "revoked_by"]))
        .take();
    journal(
        write,
        Expr::col("revoked_by"),
        "academy.support.revoked",
        Expr::col("id"),
    )
}
pub(super) async fn issue(db: &mut PgConnection, i: Issue<'_>) -> Result<()> {
    let (s, a) = statement(&issue_query(i));
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn revoke(db: &mut PgConnection, now: String) -> Result<()> {
    let (s, a) = statement(&revoke_query(now));
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub fn support_grant_signatures() -> [&'static str; 2] {
    use crate::invoice_repository::activity_dao::wire;
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(issue_query(Issue::default())),
            wire(revoke_query(String::new())),
        ]
    });
    [&SQL[0], &SQL[1]]
}
#[test]
fn course_grants_do_not_leak_fields_or_change_signatures() {
    use crate::invoice_repository::activity_dao::wire;
    let [issue, revoke] = support_grant_signatures();
    let sample = Issue {
        course: Some("course"),
        email: "confidential@example.org",
        minutes: 90,
        ..Issue::default()
    };
    assert_eq!(wire(issue_query(sample)), issue);
    assert_eq!(wire(revoke_query("later".into())), revoke);
    assert!(revoke.contains("IS NULL"));
    assert_eq!(issue.matches("ON CONFLICT").count(), 2);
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
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
