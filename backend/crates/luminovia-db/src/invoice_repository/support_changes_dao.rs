//! Authorisation is provided by scoped views. The caller validates transitions.
use super::{
    activity_dao::{revised_by, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn optional(key: Option<&str>) -> Expr {
    Expr::val(key.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
pub(super) enum Ticket<'a> {
    Reopen(&'a str),
    Status(&'a str),
    Resolve(String),
    Close(String),
    Assign(Option<&'a str>),
    Priority(&'a str),
    Links([Option<&'a str>; 3]),
}
impl Ticket<'_> {
    fn query(self, key: &str) -> WithQuery {
        let view = match &self {
            Self::Assign(_) | Self::Priority(_) | Self::Links(_) => "assist_update_manager",
            _ => "assist_update_status",
        };
        let mut q = Query::update();
        q.table(("private", view))
            .and_where(Expr::col("id").eq(uuid(key)));
        match self {
            Self::Reopen(to) => q
                .value("status", to.to_owned())
                .value("resolved_at", Expr::null())
                .value("closed_at", Expr::null()),
            Self::Status(to) => q.value("status", to.to_owned()),
            Self::Resolve(at) => q.value("status", "resolved").value("resolved_at", time(at)),
            Self::Close(at) => q.value("status", "closed").value("closed_at", time(at)),
            Self::Assign(user) => q.value("assigned_to", optional(user)),
            Self::Priority(value) => q.value("priority", value.to_owned()),
            Self::Links([course, claim, organisation]) => q
                .value("course_run_id", optional(course))
                .value("claim_id", optional(claim))
                .value("organisation_id", optional(organisation)),
        };
        revised_by(q, "support_tickets", view, "id", Expr::val(1))
    }
    pub(super) async fn apply(self, db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
        let (sql, args) = statement(&self.query(key));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}
fn draft_query(key: &str, revision: &str, version: i32, at: String) -> WithQuery {
    revised_by(
        Query::update()
            .table(("private", "assist_edit_notices"))
            .value("draft_revision_id", uuid(revision))
            .value("version", version)
            .value("updated_at", time(at))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "portal_announcements",
        "assist_edit_notices",
        "id",
        Expr::val(1),
    )
}
pub(super) async fn draft(
    db: &mut PgConnection,
    key: &str,
    revision: &str,
    version: i32,
    at: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&draft_query(key, revision, version, at));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn support_change_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 8]> = LazyLock::new(|| {
        [
            wire(Ticket::Reopen("").query("")),
            wire(Ticket::Status("").query("")),
            wire(Ticket::Resolve(String::new()).query("")),
            wire(Ticket::Close(String::new()).query("")),
            wire(Ticket::Assign(None).query("")),
            wire(Ticket::Priority("").query("")),
            wire(Ticket::Links([None; 3]).query("")),
            wire(draft_query("", "", 1, String::new())),
        ]
    });
    static TEXT: LazyLock<[&str; 8]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            ("private.support_tickets", "id", "all", &TEXT[..7]),
            ("private.portal_announcements", "id", "all", &TEXT[7..]),
        ]
    });
    &*HOOKS
}
#[test]
fn optional_ticket_fields_preserve_signatures() {
    let hooks = support_change_hooks();
    assert_eq!(
        wire(Ticket::Links([Some("course"), None, Some("org")]).query("key")),
        hooks[0].3[6]
    );
    assert_eq!(
        wire(Ticket::Assign(Some("actor")).query("key")),
        hooks[0].3[4]
    );
    assert!(hooks[0].3[0].contains(r#""closed_at" = NULL"#));
    assert!(!hooks[0].3[1].contains("closed_at"));
}
