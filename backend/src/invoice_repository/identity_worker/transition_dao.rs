//! Commit state and its audit event together. The reader installer derives
//! permitted statement fingerprints from these same builders.
use super::{PgConnection, Result};
use crate::invoice_repository::{
    activity_dao::wire,
    builder::{statement, text, uuid},
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, OnConflict, Query, SelectStatement,
    SubQueryStatement, WithQuery,
};
use std::sync::LazyLock;
fn recorded(
    write: impl Into<SubQueryStatement>,
    events: SelectStatement,
    result: Expr,
) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let mut journal = Query::insert();
    journal
        .into_table(("private", "identity_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(events)
        .expect("fixed worker event fields");
    let mut logged = CommonTableExpression::new();
    logged.table_name("recorded").query(journal);
    let mut q = WithQuery::new();
    q.cte(changed)
        .cte(logged)
        .query(Query::select().expr(result).from("changed").take());
    q
}
fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn reservation(name: &str) -> WithQuery {
    let source = Query::select()
        .columns(["installation_id", "actor", "request_id", "mail"])
        .expr(Expr::val(name.to_owned()))
        .expr(fixed("participant"))
        .column("org")
        .expr(fixed("invite"))
        .expr(Expr::Constant(true.into()))
        .expr(Expr::Constant(true.into()))
        .column("course")
        .from(("private", "identity_scope"))
        .and_where(Expr::col("op").eq(fixed("reserve")))
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "identity_reserve"))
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
        ])
        .select_from(source)
        .expect("fixed identity reservation fields")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().column("id"));
    let events = Query::select()
        .column(("s", "actor"))
        .expr(fixed("account.invitation.reserved"))
        .column(("c", "id"))
        .from_as("changed", "c")
        .from_as(("private", "identity_scope"), "s")
        .and_where(Expr::col(("s", "op")).eq(fixed("reserve")))
        .take();
    recorded(insert, events, text("id"))
}
pub(super) async fn reserve(db: &mut PgConnection, name: &str) -> Result<Option<String>> {
    let (s, a) = statement(&reservation(name));
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) enum Action<'a> {
    Reject,
    Fail,
    Create(&'a str),
    Claim(bool),
    Delivered(bool),
}
fn transition(action: Action<'_>) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "identity_academy"));
    let event = match action {
        Action::Reject => {
            q.value("status", fixed("failed"))
                .value("delivery_rejected", Expr::Constant(true.into()))
                .and_where(Expr::col("status").eq(fixed("reserved")))
                .and_where(Expr::col("user_id").is_null());
            "account.invitation.failed"
        }
        Action::Fail => {
            q.value("status", fixed("failed")).and_where(
                Expr::col("status")
                    .eq(fixed("reserved"))
                    .or(Expr::col("status").eq(fixed("cleanup"))),
            );
            "account.invitation.failed"
        }
        Action::Create(id) => {
            q.value("status", fixed("created"))
                .value("user_id", uuid(id))
                .and_where(Expr::col("status").eq(fixed("reserved")));
            "account.invitation.sent"
        }
        Action::Claim(deliver) => {
            return dispatch(
                "pending",
                if deliver { "sending" } else { "failed" },
                "account.invitation.failed",
            );
        }
        Action::Delivered(true) => return dispatch("sending", "sent", "account.invitation.sent"),
        Action::Delivered(false) => {
            return dispatch("sending", "failed", "account.invitation.failed");
        }
    };
    q.returning(Query::returning().columns(["id", "actor_id", "mode"]));
    let events = Query::select()
        .column("actor_id")
        .expr(fixed(event))
        .column("id")
        .from("changed")
        .and_where(Expr::col("mode").eq(fixed("invite")))
        .take();
    recorded(q, events, Expr::Constant(1.into()))
}
fn dispatch(from: &'static str, to: &'static str, event: &'static str) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "identity_dispatch"))
        .value("status", fixed(to))
        .and_where(Expr::col("status").eq(fixed(from)))
        .returning(Query::returning().columns(["id", "status"]));
    let mut events = Query::select();
    events
        .column(("o", "actor_id"))
        .expr(fixed(event))
        .column(("c", "id"))
        .from_as("changed", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "identity_dispatch_origin"),
            "o",
            Expr::col(("o", "id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "status")).eq(fixed(if from == "pending" {
            "failed"
        } else {
            to
        })));
    recorded(q, events, Expr::Constant(1.into()))
}
pub(super) async fn apply(db: &mut PgConnection, action: Action<'_>) -> Result<bool> {
    let (s, a) = statement(&transition(action));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub fn identity_transition_signatures(table: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 8]> = LazyLock::new(|| {
        [
            reservation(""),
            transition(Action::Fail),
            transition(Action::Reject),
            transition(Action::Create("")),
            transition(Action::Claim(false)),
            transition(Action::Claim(true)),
            transition(Action::Delivered(false)),
            transition(Action::Delivered(true)),
        ]
        .map(wire)
    });
    static LIST: LazyLock<[&str; 8]> = LazyLock::new(|| {
        [
            &SQL[0], &SQL[1], &SQL[2], &SQL[3], &SQL[4], &SQL[5], &SQL[6], &SQL[7],
        ]
    });
    match table {
        "academy_account_requests" => &LIST[..4],
        "company_participant_invitation_dispatches" => &LIST[4..],
        _ => &[],
    }
}
