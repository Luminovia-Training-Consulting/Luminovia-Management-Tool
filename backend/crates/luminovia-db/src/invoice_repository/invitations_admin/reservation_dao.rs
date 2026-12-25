//! Durable account reservations and their atomic activity receipts.
//! All command fingerprints are built by the same functions as runtime writes.
use super::{CONFLICT, PgConnection, Request, Result, Target};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{state_write_for, wire},
    builder::{statement, text, uuid},
    period,
};
use sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query, WithQuery};
use std::sync::LazyLock;
pub(super) enum Quota {
    Creation,
    Dispatch,
    Recent,
}
pub(super) async fn reached(db: &mut PgConnection, scope: Quota) -> Result<bool> {
    let (table, seconds, limit) = match scope {
        Quota::Creation => ("invite_creation", 3600, 30u64),
        Quota::Dispatch => ("invite_dispatch", 900, 5),
        Quota::Recent => ("invite_recent", 900, 5),
    };
    let cutoff = period::deadline(jiff::Timestamp::now(), -seconds)?;
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", table))
            .and_where(
                Expr::col("created_at")
                    .gt(Expr::val(cutoff).cast_as("text").cast_as("timestamptz")),
            )
            .limit(1)
            .offset(limit - 1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
fn optional(id: Option<&str>) -> Expr {
    Expr::val(id.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
pub(super) async fn insert(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "invite_reservation"))
            .columns([
                "actor_id",
                "idempotency_key",
                "email",
                "display_name",
                "requested_role",
                "organisation_id",
                "retry_of",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(&req.key),
                req.email.clone().into(),
                t.name.clone().into(),
                t.role.clone().into(),
                optional(t.org.as_deref()),
                optional(req.source.as_deref()),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
fn receipt(mut insert: InsertStatement, action: &'static str) -> WithQuery {
    insert.returning(Query::returning().column("id"));
    state_write_for(
        insert,
        action,
        Expr::col("id"),
        Some(Query::select().expr(text("id")).take()),
    )
}
fn create_query(req: &Request, t: &Target, org: Option<&str>, class: Option<&str>) -> WithQuery {
    let mut q = Query::insert();
    q.into_table(("private", "invite_creation"))
        .columns([
            "actor_id",
            "request_id",
            "email",
            "display_name",
            "requested_role",
            "organisation_id",
            "participant_organisation_id",
            "participant_class_id",
        ])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            uuid(&req.key),
            req.email.clone().into(),
            t.name.clone().into(),
            t.role.clone().into(),
            optional(t.org.as_deref()),
            optional(org),
            optional(class),
        ]);
    receipt(q, "account.creation.reserved")
}
pub(super) async fn create(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
    org: Option<&str>,
    class: Option<&str>,
) -> Result<String> {
    let (s, a) = statement(&create_query(req, t, org, class));
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
fn dispatch_query(
    req: &Request,
    t: &Target,
    org: &str,
    invitation: Option<&str>,
    class: Option<&str>,
) -> WithQuery {
    let (status, action) = if invitation.is_some() {
        ("pending", "account.invitation.reserved")
    } else {
        ("duplicate", "account.invitation.duplicate")
    };
    let mut q = Query::insert();
    q.into_table(("private", "invite_dispatch"))
        .columns([
            "actor_id",
            "request_id",
            "email",
            "display_name",
            "organisation_id",
            "invitation_id",
            "status",
            "class_id",
            "delivery_class_bound",
        ])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            uuid(&req.key),
            req.email.clone().into(),
            t.name.clone().into(),
            uuid(org),
            optional(invitation),
            Expr::Constant(status.into()),
            optional(class),
            class.is_some().into(),
        ]);
    receipt(q, action)
}
pub(super) async fn dispatch(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
    org: &str,
    invitation: Option<&str>,
    class: Option<&str>,
) -> Result<String> {
    let (s, a) = statement(&dispatch_query(req, t, org, invitation, class));
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
fn academy_query(
    req: &Request,
    t: &Target,
    invite: bool,
    bound: bool,
    course: Option<&str>,
) -> InsertStatement {
    let mode = if invite { "invite" } else { "password" };
    let select = Query::select()
        .columns(["installation_id", "id"])
        .expr(uuid(&req.key))
        .expr(Expr::val(req.email.clone()))
        .expr(Expr::val(t.name.clone()))
        .expr(Expr::val(t.role.clone()))
        .expr(optional(t.org.as_deref()))
        .expr(Expr::Constant(mode.into()))
        .expr(Expr::Constant(false.into()))
        .expr(Expr::val(bound))
        .expr(optional(course))
        .expr(optional(req.source.as_deref()))
        .from(("private", "invite_academy"))
        .and_where(Expr::Constant(true.into()))
        .take();
    let mut q = Query::insert();
    q.into_table(("private", "invite_academy_requests"))
        .columns([
            "installation_id",
            "actor_id",
            "request_id",
            "email",
            "display_name",
            "role",
            "organisation_id",
            "mode",
            "company_invitation",
            "delivery_course_bound",
            "delivery_course_id",
            "retry_of",
        ])
        .select_from_checked(select)
        .on_conflict(OnConflict::new().do_nothing().to_owned());
    q
}
pub(super) async fn academy(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
    invite: bool,
    bound: bool,
    course: Option<&str>,
) -> Result<String> {
    let mut q = academy_query(req, t, invite, bound, course);
    let (s, a) = if invite {
        statement(&receipt(q, "account.invitation.reserved"))
    } else {
        statement(q.returning(Query::returning().expr(text("id"))))
    };
    sqlx::query_scalar_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(CONFLICT)
}
pub fn invitation_state_statements(table: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        let r = Request {
            key: String::new(),
            email: String::new(),
            source: None,
        };
        let t = Target {
            name: String::new(),
            role: String::new(),
            org: None,
        };
        [
            create_query(&r, &t, None, None),
            receipt(
                academy_query(&r, &t, true, false, None),
                "account.invitation.reserved",
            ),
            dispatch_query(&r, &t, "", Some(""), None),
            dispatch_query(&r, &t, "", None, None),
        ]
        .map(wire)
    });
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3]]);
    match table {
        "account_creation_requests" => &LIST[0..1],
        "academy_account_requests" => &LIST[1..2],
        "company_participant_invitation_dispatches" => &LIST[2..4],
        _ => &[],
    }
}
