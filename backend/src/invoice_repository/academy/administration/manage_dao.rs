use super::{DENIED, PgConnection, Result, Value};
use crate::invoice_repository::activity_dao::{business, business_write};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, WithQuery};

pub(super) async fn lock_management(db: &mut PgConnection) -> Result<Option<(bool, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_manage_member_lock"))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    lock_roles(db, "academy_manage_role_lock").await?;
    let (sql, args) = statement(
        Query::select()
            .columns(["enabled", "version"])
            .from(("private", "academy_manage_delegation"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

async fn lock_roles(db: &mut PgConnection, view: &'static str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", view))
            .order_by("role", Order::Asc)
            .lock_shared(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}

pub(super) async fn change_role(db: &mut PgConnection, member: &str, enable: bool) -> Result<bool> {
    let sql = if enable {
        crate::invoice_repository::business_activity::CREATED_ACADEMY_MANAGE_MANAGEMENT_ROLE
    } else {
        crate::invoice_repository::business_activity::DELETED_ACADEMY_MANAGE_MANAGEMENT_ROLE
    };
    let changed = sqlx::query(sql).bind(member).execute(db).await?;
    Ok(enable || changed.rows_affected() == 1)
}

pub(super) async fn update_delegation(
    db: &mut PgConnection,
    member: &str,
    enable: bool,
    revision: i32,
    prior: i32,
    actor: &str,
    now: String,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_manage_delegation"))
            .value("enabled", enable)
            .value("version", revision)
            .value("updated_by", uuid(actor))
            .value(
                "updated_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(uuid(member)))
            .and_where(Expr::col("version").eq(prior)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn insert_delegation(
    db: &mut PgConnection,
    member: &str,
    enable: bool,
    revision: i32,
    actor: &str,
) -> Result<()> {
    let query = delegation_insert(member, enable, revision, actor);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn audit_management(
    db: &mut PgConnection,
    actor: &str,
    action: &str,
    member: &str,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::academy_manage_audit(
        db,
        &actor,
        &action,
        &member,
        &(details.to_string()),
    )
    .await?;
    Ok(())
}

pub(super) async fn lock_activation(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("active")
            .from(("private", "academy_activation_member"))
            .lock_exclusive(),
    );
    let active = sqlx::query_scalar_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    lock_roles(db, "academy_activation_member_roles").await?;
    Ok(active)
}

pub(super) async fn set_active(db: &mut PgConnection, active: bool) -> Result<()> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_ACTIVATION_MEMBER,
    )
    .bind(active)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn audit_activation(
    db: &mut PgConnection,
    actor: &str,
    action: &str,
    member: &str,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::academy_activation_audit(
        db,
        &actor,
        &action,
        &member,
        &(details.to_string()),
    )
    .await?;
    Ok(())
}

pub(super) struct Licence {
    pub(super) issued: String,
    pub(super) starts: String,
    pub(super) expires: String,
    pub(super) grace: String,
    pub(super) storage: i64,
    pub(super) api_requests: i64,
}

pub(super) async fn licence(db: &mut PgConnection) -> Result<Licence> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("issued_at"), "issued_at")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("expires_at"), "expires_at")
            .expr_as(text("grace_until"), "grace_until")
            .columns(["storage_limit", "api_requests_per_minute"])
            .from(("private", "academy_licence_limits")),
    );
    let (issued, starts, expires, grace, storage, api_requests) = sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(Licence {
        issued,
        starts,
        expires,
        grace,
        storage,
        api_requests,
    })
}

fn delegation_insert(member: &str, enable: bool, revision: i32, actor: &str) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "academy_manage_delegation"))
        .columns(["user_id", "enabled", "version", "updated_by"])
        .values_panic([
            uuid(member),
            Expr::val(enable),
            Expr::val(revision),
            uuid(actor),
        ])
        .returning_col("user_id");
    business_write(
        write,
        business(
            "academy_management_delegations",
            "created",
            Expr::col(("c", "user_id")),
        ),
        None,
    )
}

/// The installer signs the same statement used by the delegation writer.
pub fn academy_manage_delegation_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| statement(&delegation_insert("", false, 1, "")).0.0);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> = LazyLock::new(|| {
        static SIGNATURES: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
        [(
            "private.academy_management_delegations",
            "user_id",
            "all",
            &*SIGNATURES,
        )]
    });
    &*HOOKS
}
