//! Offline profile bootstrap. Only fixed GoTrue evidence is selected.
//! No names, addresses or credentials are returned by admission checks.
use super::{PgConnection, Result, Terms, require};
use luminovia_backend::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, LockType, Query};
use sqlx::postgres::PgRow;

pub(super) async fn administrator(db: &mut PgConnection, t: &Terms) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("administrator_id"))
            .from(("private", "academy_first_administrator"))
            .and_where(Expr::col("installation_id").eq(uuid(&t.installation_id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn active_admin(db: &mut PgConnection, id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "r",
                Expr::col(("r", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "id")).eq(uuid(id)))
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("r", "role")).eq(Expr::Constant("admin".into()))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
pub(super) async fn role_conflict(db: &mut PgConnection, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("public", "user_roles"))
            .and_where(
                Expr::col("role")
                    .is_in([
                        Expr::Constant("owner".into()),
                        Expr::Constant("admin".into()),
                    ])
                    .or(Expr::col("user_id").eq(uuid(id))),
            )
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn account(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .column(("p", "active"))
            .expr_as(
                Expr::col(("u", "email_confirmed_at")).cast_as("text"),
                "confirmed",
            )
            .expr_as(Expr::col(("u", "email")).ne(""), "has_address")
            .from_as(("auth", "users"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("u", "id")).eq(uuid(id)))
            .lock_with_tables(LockType::Update, ["p"]),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn policy(db: &mut PgConnection) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .column("mode")
            .from(("private", "privileged_authenticator_policy"))
            .and_where(Expr::col("singleton"))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn verified_factor(db: &mut PgConnection, id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("auth", "mfa_factors"))
            .and_where(Expr::col("user_id").eq(uuid(id)))
            .and_where(Expr::col("factor_type").eq(Expr::Constant("totp".into())))
            .and_where(Expr::col("status").eq(Expr::Constant("verified".into())))
            .limit(1),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
pub(super) async fn install_admin(db: &mut PgConnection, t: &Terms, id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("public", "user_roles"))
            .columns(["user_id", "role"])
            .values_panic([uuid(id), Expr::Constant("admin".into())]),
    );
    require(
        sqlx::query_with(sql, args)
            .execute(&mut *db)
            .await?
            .rows_affected()
            == 1,
    )?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_first_administrator"))
            .columns(["installation_id", "administrator_id", "release_commit"])
            .values_panic([
                uuid(&t.installation_id),
                uuid(id),
                Expr::val(t.release_commit.clone()),
            ]),
    );
    require(
        sqlx::query_with(sql, args)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}
pub(super) async fn handover(db: &mut PgConnection, t: &Terms, id: &str) -> Result<PgRow> {
    let mut q = Query::select();
    q.column(("u", "email"));
    for field in [
        "created_at",
        "email_confirmed_at",
        "last_sign_in_at",
        "banned_until",
        "deleted_at",
    ] {
        q.expr_as(Expr::col(("u", field)).cast_as("text"), field);
    }
    let (sql, args) = statement(
        q.columns([
            ("u", "is_anonymous"),
            ("u", "is_sso_user"),
            ("u", "aud"),
            ("u", "role"),
        ])
        .expr_as(Expr::col(("i", "pinned_at")).cast_as("text"), "pinned_at")
        .from_as(("auth", "users"), "u")
        .from_as(("private", "installation_identity"), "i")
        .and_where(Expr::col(("u", "id")).eq(uuid(id)))
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "installation_id")).eq(uuid(&t.installation_id)))
        .and_where(Expr::col(("i", "edition")).eq(t.edition.clone()))
        .lock_with_tables(LockType::Update, ["u"]),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
fn occupied(table: (&'static str, &'static str)) -> Expr {
    Expr::exists(Query::select().expr(Expr::val(true)).from(table).take())
}
pub(super) async fn handover_conflict(db: &mut PgConnection, id: &str) -> Result<bool> {
    let mut conflict = Expr::exists(
        Query::select()
            .column("id")
            .from(("auth", "users"))
            .and_where(Expr::col("id").ne(uuid(id)))
            .take(),
    );
    for name in ["deletion_operations", "deletion_plans"] {
        conflict = conflict.or(Expr::exists(
            Query::select()
                .column("target_id")
                .from(("private", name))
                .and_where(Expr::col("kind").eq(Expr::Constant("account".into())))
                .and_where(Expr::col("target_id").eq(uuid(id)))
                .take(),
        ));
    }
    for table in [
        ("public", "user_roles"),
        ("private", "academy_course_access"),
        ("private", "academy_account_requests"),
        ("private", "academy_first_administrator"),
    ] {
        conflict = conflict.or(occupied(table));
    }
    let (sql, args) = statement(Query::select().expr(conflict));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn existing(db: &mut PgConnection, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("public", "profiles"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn defaults_exist(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(
            occupied(("public", "profiles"))
                .or(occupied(("private", "delivery_preferences")))
                .or(occupied(("private", "notification_preferences"))),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn create(db: &mut PgConnection, id: &str, reference: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("public", "profiles"))
            .columns(["id", "luminovia_user_id"])
            .values_panic([uuid(id), Expr::val(reference.to_owned())])
            .returning_col("time_zone"),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn preferences(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("d", "user_id")).cast_as("text"), "delivery")
            .expr_as(Expr::col(("n", "user_id")).cast_as("text"), "inbox")
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "delivery_preferences"),
                "d",
                Expr::col(("d", "user_id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "notification_preferences"),
                "n",
                Expr::col(("n", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "id")).eq(uuid(id))),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn delivery(db: &mut PgConnection, id: &str, zone: String) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "delivery_preferences"))
            .columns(["user_id", "time_zone"])
            .values_panic([uuid(id), Expr::val(zone)]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn inbox(db: &mut PgConnection, id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "notification_preferences"))
            .columns(["user_id"])
            .values_panic([uuid(id)]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn verify(db: &mut PgConnection, id: &str, reference: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "delivery_preferences"),
                "d",
                Expr::col(("d", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("d", "time_zone")).equals(("p", "time_zone"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "notification_preferences"),
                "n",
                Expr::col(("n", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "id")).eq(uuid(id)))
            .and_where(Expr::col(("p", "luminovia_user_id")).eq(reference.to_owned()))
            .and_where(Expr::col(("p", "active"))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
