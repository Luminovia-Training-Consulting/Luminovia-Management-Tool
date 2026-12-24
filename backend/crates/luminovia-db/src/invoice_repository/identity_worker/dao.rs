//! Scope and lock the current identity before changing roles or invitations.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, OnConflict, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};
pub(super) enum Gate<'a> {
    Platform,
    Profile(&'a str),
    Client(&'a str),
}
pub(super) async fn lock(db: &mut PgConnection, gate: Gate<'_>) -> Result<bool, Error> {
    let mut q = Query::select();
    match gate {
        Gate::Platform => q
            .column("enabled")
            .from(("private", "identity_platform"))
            .and_where(Expr::col("enabled")),
        Gate::Profile(actor) => q
            .column("id")
            .from(("private", "identity_profile"))
            .and_where(Expr::col("id").eq(uuid(actor)))
            .and_where(Expr::col("active")),
        Gate::Client(actor) => q
            .column("user_id")
            .from(("private", "identity_client"))
            .and_where(Expr::col("user_id").eq(uuid(actor)))
            .and_where(Expr::col("removed_at").is_null()),
    };
    let (s, a) = statement(q.lock_shared());
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn grant(db: &mut PgConnection, user: &str, role: &str) -> Result<(), Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "identity_assign"))
            .columns(["user_id", "role"])
            .values_panic([uuid(user), Expr::val(role.to_owned())])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn password(db: &mut PgConnection, user: &str) -> Result<(), Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "identity_password_gate"))
            .columns(["user_id"])
            .values_panic([uuid(user)])
            .on_conflict(OnConflict::column("user_id").do_nothing().to_owned()),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn organisation(db: &mut PgConnection) -> Result<Option<String>, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .from(("private", "identity_course"))
            .and_where(Expr::col("organisation_id").is_not_null())
            .lock_shared(),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn exists(db: &mut PgConnection, email: &str) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "identity_users"))
            .and_where(Expr::from(Func::lower(Expr::col("email"))).eq(email.to_owned()))
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn allowed(db: &mut PgConnection, user: &str) -> Result<Option<bool>, Error> {
    let (s, a) = statement(
        Query::select()
            .column("provision_profiles")
            .from(("private", "identity_scope"))
            .and_where(Expr::col("target").eq(uuid(user)))
            .and_where(Expr::col("actor").ne(Expr::col("target")))
            .and_where(Expr::col("op").is_in(["creation", "invitation", "academy"])),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn targets(
    db: &mut PgConnection,
    user: Option<&str>,
) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    q.expr(Expr::col(("u", "id")).cast_as("text"))
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "confirmed",
        )
        .from_as(("private", "identity_users"), "u")
        .from_as(("private", "identity_academy"), "a")
        .and_where(
            Expr::col(("a", "user_id"))
                .is_null()
                .or(Expr::col(("a", "user_id")).equals(("u", "id"))),
        )
        .and_where(Expr::from(Func::lower(Expr::col(("u", "email")))).eq(Expr::col(("a", "email"))))
        .and_where(Expr::col(("u", "created_at")).gte(Expr::col(("a", "created_at"))))
        .limit(2)
        .lock_with_tables(LockType::Update, ["u"]);
    if let Some(id) = user {
        q.and_where(Expr::col(("u", "id")).eq(uuid(id)));
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) enum Link {
    Pending,
    Accepted,
}
pub(super) async fn link(
    db: &mut PgConnection,
    org: &str,
    actor: &str,
    request: &str,
    user: &str,
    status: Link,
    deadline: String,
) -> Result<Option<String>, Error> {
    let mut q = Query::select();
    q.expr(uuid(org))
        .expr(uuid(actor))
        .expr(uuid(request))
        .columns(["luminovia_user_id", "id"])
        .expr(Expr::Constant(
            match status {
                Link::Pending => "pending",
                Link::Accepted => "accepted",
            }
            .into(),
        ))
        .expr(Expr::val(deadline).cast_as("text").cast_as("timestamptz"))
        .from(("private", "identity_profile"))
        .and_where(Expr::col("id").eq(uuid(user)))
        .and_where(Expr::col("active"));
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "identity_link"))
            .columns([
                "organisation_id",
                "requested_by",
                "request_id",
                "luminovia_user_id",
                "target_user_id",
                "status",
                "expires_at",
            ])
            .select_from_checked(q)
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}

fn optional_uuid(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
pub(super) enum Origin<'a> {
    Invitation(&'a str),
    Link(&'a str),
}

pub(super) async fn change_class(
    db: &mut PgConnection,
    class_id: Option<&str>,
    version: i32,
    next: i32,
) -> Result<Option<i32>, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "identity_membership"))
            .value("class_id", optional_uuid(class_id))
            .value("version", next)
            .and_where(Expr::col("version").eq(version))
            .returning(Query::returning().column("version")),
    );
    sqlx::query_scalar_with::<_, i32, _>(sql, args)
        .fetch_optional(db)
        .await
}
pub(super) struct Pending<'a> {
    pub actor: &'a str,
    pub user: &'a str,
    pub org: &'a str,
    pub class_id: Option<&'a str>,
    pub origin: Origin<'a>,
}
pub(super) async fn pending(
    db: &mut PgConnection,
    previous: Option<i32>,
    next: i32,
    placement: Pending<'_>,
) -> Result<Option<i32>, Error> {
    let Pending {
        actor,
        user,
        org,
        class_id,
        origin,
    } = placement;
    let (invite, link) = match origin {
        Origin::Invitation(id) => (Some(id), None),
        Origin::Link(id) => (None, Some(id)),
    };
    let (sql, args) = if let Some(version) = previous {
        statement(
            Query::update()
                .table(("private", "identity_membership"))
                .value("status", Expr::Constant("pending".into()))
                .value("invitation_id", optional_uuid(invite))
                .value("link_request_id", optional_uuid(link))
                .value("invited_by", uuid(actor))
                .value("class_id", optional_uuid(class_id))
                .value("joined_at", Expr::Constant(sea_query::Value::String(None)))
                .value("removed_at", Expr::Constant(sea_query::Value::String(None)))
                .value("version", next)
                .and_where(Expr::col("version").eq(version))
                .returning(Query::returning().column("version")),
        )
    } else {
        statement(
            Query::insert()
                .into_table(("private", "identity_membership"))
                .columns([
                    "organisation_id",
                    "user_id",
                    "status",
                    "invitation_id",
                    "link_request_id",
                    "invited_by",
                    "class_id",
                    "version",
                ])
                .values_panic([
                    uuid(org),
                    uuid(user),
                    Expr::Constant("pending".into()),
                    optional_uuid(invite),
                    optional_uuid(link),
                    uuid(actor),
                    optional_uuid(class_id),
                    Expr::Constant(1.into()),
                ])
                .returning(Query::returning().column("version")),
        )
    };
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn join_academy(
    db: &mut PgConnection,
    org: &str,
    user: &str,
    link: &str,
    actor: &str,
    joined: String,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "identity_membership"))
            .columns([
                "organisation_id",
                "user_id",
                "status",
                "link_request_id",
                "invited_by",
                "joined_at",
            ])
            .values_panic([
                uuid(org),
                uuid(user),
                Expr::Constant("active".into()),
                uuid(link),
                uuid(actor),
                Expr::val(joined).cast_as("text").cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
