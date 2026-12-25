//! Queries run against actor-scoped participant projections. A single cursor
//! applies to the combined timeline, including records sharing a timestamp.
use super::{Cursor, LIMIT};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Keyword, Order, Query, SelectStatement, UnionType};
use sqlx::{Error, PgConnection, postgres::PgRow};
fn time(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
fn page(q: &mut SelectStatement, at: &'static str, key: &'static str, c: &Cursor) {
    if let (Some(t), Some(id)) = (&c.at, &c.key) {
        q.and_where(
            Expr::tuple([Expr::col(at), Expr::col(key)]).lt(Expr::tuple([time(t), uuid(id)])),
        );
    }
    q.order_by(("e", at), Order::Desc)
        .order_by(("e", key), Order::Desc)
        .limit((c.limit + 1) as u64);
}
pub(super) async fn standard(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("org")
            .from(("private", "participant_access"))
            .and_where(Expr::col("standard")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn employees(db: &mut PgConnection, c: &Cursor) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    q.expr_as(text("user_id"), "user_id")
        .column("display_name")
        .expr_as(text("email"), "email")
        .column("active")
        .expr_as(text("created_at"), "created_at")
        .column("senior")
        .from_as(("private", "participant_employee"), "e");
    page(&mut q, "created_at", "user_id", c);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}
fn history_query(c: &Cursor) -> SelectStatement {
    let event = |source: &'static str,
                 table: &'static str,
                 kind: Option<&'static str>,
                 at: &'static str| {
        Query::select()
            .column("id")
            .expr_as(
                kind.map(|k| Expr::col(k).cast_as("text"))
                    .unwrap_or_else(|| Expr::Keyword(Keyword::Null).cast_as("text")),
                "kind",
            )
            .expr_as(Expr::col(at), "occurred_at")
            .expr_as(Expr::Constant(source.into()), "source")
            .from(("private", table))
            .take()
    };
    let mut all = event("mail", "participant_dispatches", None, "created_at");
    all.union(
        UnionType::All,
        event("link", "participant_requests", None, "created_at"),
    )
    .union(
        UnionType::All,
        event(
            "audit",
            "participant_receipts",
            Some("action"),
            "created_at",
        ),
    )
    .union(
        UnionType::All,
        event(
            "activity",
            "participant_events",
            Some("kind"),
            "occurred_at",
        ),
    );
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .column("kind")
        .expr_as(text("occurred_at"), "occurred_at")
        .column("source")
        .from_subquery(all, "e");
    page(&mut q, "occurred_at", "id", c);
    q
}
pub(super) async fn history(db: &mut PgConnection, c: &Cursor) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(&history_query(c));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn invitations(
    db: &mut PgConnection,
    cutoff: &str,
    now: &str,
) -> Result<Vec<PgRow>, Error> {
    let mut all = Query::select();
    all.columns(["id", "name", "version", "created_at"])
        .expr_as(
            Expr::Keyword(Keyword::Null).cast_as("timestamptz"),
            "expires_at",
        )
        .from(("private", "participant_mail"))
        .and_where(Expr::col("created_at").gt(time(cutoff)))
        .union(
            UnionType::All,
            Query::select()
                .columns(["id", "name", "version", "created_at", "expires_at"])
                .from(("private", "participant_link"))
                .and_where(Expr::col("expires_at").gt(time(now)))
                .take(),
        );
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "version"])
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("expires_at"), "expires_at")
            .from_subquery(all, "i")
            .order_by(("i", "created_at"), Order::Asc)
            .order_by(("i", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn courses(db: &mut PgConnection, overview: bool) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["title", "time_zone"])
        .expr_as(text("status"), "status")
        .columns(["published", "offered"])
        .from(("private", "participant_courses"))
        .limit(LIMIT as u64);
    if overview {
        q.and_where(Expr::col("status").is_not_null());
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn lock_reference(db: &mut PgConnection) -> Result<bool, Error> {
    for (view, column) in [
        ("participant_edit_platform", "enabled"),
        ("participant_edit_company", "id"),
    ] {
        let (sql, args) = statement(
            Query::select()
                .column(column)
                .from(("private", view))
                .lock_shared(),
        );
        if sqlx::query_with(sql, args)
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) async fn invite(
    db: &mut PgConnection,
    org: &str,
    request: &str,
    code: String,
    target: Option<&str>,
    status: &str,
    expires: &str,
) -> Result<String, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "participant_invite_link"))
            .columns([
                "organisation_id",
                "requested_by",
                "request_id",
                "luminovia_user_id",
                "target_user_id",
                "status",
                "expires_at",
            ])
            .values_panic([
                uuid(org),
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(code),
                Expr::val(target.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                Expr::val(status.to_owned()),
                time(expires),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn accept_link(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "participant_change_link"))
            .value("status", Expr::Constant("accepted".into()))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into()))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
#[test]
fn timeline_pages_the_union_once() {
    let cursor = Cursor {
        at: Some("time-marker".into()),
        key: Some("key-marker".into()),
        limit: 20,
    };
    let (sql, _) = statement(&history_query(&cursor));
    assert_eq!(sql.0.matches("UNION ALL").count(), 3);
    assert_eq!(sql.0.matches("LIMIT").count(), 1);
    assert!(!sql.0.contains("marker"));
}

use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::{SubQueryStatement, WithQuery};
use std::sync::LazyLock;
fn signed(write: impl Into<SubQueryStatement>, action: &'static str) -> WithQuery {
    business_write(
        write,
        business(
            "company_participant_memberships",
            action,
            Expr::col(("c", "organisation_id")),
        ),
        None,
    )
}
fn membership_insert(org: &str, user: &str, link: &str) -> WithQuery {
    signed(
        Query::insert()
            .into_table(("private", "participant_invite_membership"))
            .columns([
                "organisation_id",
                "user_id",
                "status",
                "link_request_id",
                "invited_by",
                "version",
            ])
            .values_panic([
                uuid(org),
                uuid(user),
                Expr::Constant("pending".into()),
                uuid(link),
                crate::invoice_repository::builder::auth_uid(),
                Expr::Constant(1.into()),
            ])
            .returning_col("organisation_id")
            .take(),
        "created",
    )
}
pub(super) async fn add_member(
    db: &mut PgConnection,
    org: &str,
    user: &str,
    link: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(&membership_insert(org, user, link));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) enum Membership<'a> {
    Reactivate(&'a str),
    Accept(&'a str),
    Reference {
        reference: Option<&'a str>,
        actor: &'a str,
    },
}
fn change_query(action: Membership<'_>, next: i32, prior: i32) -> WithQuery {
    let mut write = Query::update();
    match action {
        Membership::Reactivate(link) => {
            write
                .table(("private", "participant_invite_membership"))
                .value("status", Expr::Constant("pending".into()))
                .value("invitation_id", Expr::Keyword(Keyword::Null))
                .value("link_request_id", uuid(link))
                .value("invited_by", crate::invoice_repository::builder::auth_uid())
                .value("joined_at", Expr::Keyword(Keyword::Null))
                .value("removed_at", Expr::Keyword(Keyword::Null))
                .and_where(Expr::col("status").eq(Expr::Constant("removed".into())));
        }
        Membership::Accept(at) => {
            write
                .table(("private", "participant_change_membership"))
                .value("status", Expr::Constant("active".into()))
                .value("joined_at", time(at))
                .value("removed_at", Expr::Keyword(Keyword::Null));
        }
        Membership::Reference { reference, actor } => {
            write
                .table(("private", "participant_edit_membership"))
                .value("company_reference", reference.map(str::to_owned))
                .value("company_reference_written_by", uuid(actor))
                .value("company_reference_written_version", next);
        }
    }
    write
        .value("version", next)
        .and_where(Expr::col("version").eq(prior))
        .returning_col("organisation_id");
    signed(write, "updated")
}
pub(super) async fn change(
    db: &mut PgConnection,
    action: Membership<'_>,
    next: i32,
    prior: i32,
) -> Result<bool, Error> {
    let (sql, args) = statement(&change_query(action, next, prior));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn participant_membership_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            wire(membership_insert("", "", "")),
            wire(change_query(Membership::Reactivate(""), 1, 0)),
            wire(change_query(Membership::Accept(""), 1, 0)),
            wire(change_query(
                Membership::Reference {
                    reference: None,
                    actor: "",
                },
                1,
                0,
            )),
        ]
    });
    static TEXT: LazyLock<[&str; 4]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 1]> = LazyLock::new(|| {
        [(
            "private.company_participant_memberships",
            "organisation_id",
            "all",
            &*TEXT,
        )]
    });
    &*HOOKS
}
#[test]
fn signed_membership_updates_bind_reference_and_revision() {
    let signed = participant_membership_hooks()[0].3;
    assert_eq!(
        wire(change_query(
            Membership::Reference {
                reference: Some("O'Brien"),
                actor: "actor"
            },
            43,
            42
        )),
        signed[3]
    );
    assert_eq!(
        wire(change_query(Membership::Accept("time"), 25, 24)),
        signed[2]
    );
    assert_ne!(signed[1], signed[2]);
}
