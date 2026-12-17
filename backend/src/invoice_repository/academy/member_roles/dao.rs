use super::super::{DENIED, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn lock_organisation(db: &mut PgConnection, enabled: bool) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_role_organisation"))
            .and_where(Expr::val(!enabled).or(Expr::col("archived_at").is_null()))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn lock_member(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_role_member"))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn lock_roles(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_role_role_lock"))
            .order_by("role", sea_query::Order::Asc)
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}
pub(super) async fn delegation_version(db: &mut PgConnection, grant: bool) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_delegation"))
            .and_where(Expr::col("enabled").eq(true).or(Expr::val(grant)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn create_participant_link(
    db: &mut PgConnection,
    actor: &str,
    expires: &str,
    request: &str,
) -> Result<String> {
    let rows = Query::select()
        .column("organisation_id")
        .expr(uuid(actor))
        .expr(uuid(request))
        .column("luminovia_user_id")
        .column("id")
        .expr(Expr::Constant("accepted".into()))
        .expr(
            Expr::val(expires.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .from(("private", "academy_role_target"))
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "academy_role_participant_link"))
        .columns([
            "organisation_id",
            "requested_by",
            "request_id",
            "luminovia_user_id",
            "target_user_id",
            "status",
            "expires_at",
        ])
        .select_from(rows)
        .map_err(|_| super::super::INVALID)?;
    let (sql, args) = statement(insert.returning(Query::returning().expr(text("id"))));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn participant_version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_participant"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn active_participant_version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "academy_role_participant"))
            .and_where(Expr::col("status").eq(Expr::Constant("active".into())))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn audit(
    db: &mut PgConnection,
    actor: &str,
    member: &str,
    details: String,
) -> Result<()> {
    crate::invoice_repository::journal_dao::academy_role_audit(db, actor, member, &details)
        .await?;
    Ok(())
}
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::{
    CommonTableExpression, JoinType, Keyword, OnConflict, SelectStatement, SubQueryStatement,
    WithQuery,
};
use std::sync::LazyLock;

fn at(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
fn literal(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn signed(
    write: impl Into<SubQueryStatement>,
    table: &'static str,
    action: &'static str,
    key: &'static str,
) -> WithQuery {
    business_write(write, business(table, action, Expr::col(("c", key))), None)
}

fn assignment(grant: bool) -> WithQuery {
    let table = ("private", "academy_role_assignment");
    if !grant {
        return signed(
            Query::delete()
                .from_table(table)
                .returning_col("user_id")
                .take(),
            "user_roles",
            "deleted",
            "user_id",
        );
    }
    let mut insert = Query::insert();
    insert
        .into_table(table)
        .columns(["user_id", "role"])
        .select_from(
            Query::select()
                .columns(["id", "role"])
                .from(("private", "academy_role_target"))
                .take(),
        )
        .expect("two assignment columns")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning_col("user_id");
    signed(insert, "user_roles", "created", "user_id")
}
fn new_client() -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "academy_role_client"))
        .columns(["user_id", "organisation_id"])
        .select_from(
            Query::select()
                .columns(["id", "organisation_id"])
                .from(("private", "academy_role_target"))
                .take(),
        )
        .expect("two membership keys")
        .returning_col("organisation_id");
    signed(
        write,
        "client_organisation_memberships",
        "created",
        "organisation_id",
    )
}
fn restore_client() -> WithQuery {
    // Count an already active membership as matched, but emit an event
    // only if removed_at was set before the statement.
    let write = Query::update()
        .table(("private", "academy_role_client"))
        .value("removed_at", Expr::Keyword(Keyword::Null))
        .returning(Query::returning().columns(["user_id", "organisation_id"]))
        .take();
    let mut events = business(
        "client_organisation_memberships",
        "updated",
        Expr::col(("c", "organisation_id")),
    );
    events
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_role_client"),
            "previous",
            Expr::col(("previous", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("previous", "organisation_id")).equals(("c", "organisation_id"))),
        )
        .and_where(Expr::col(("previous", "removed_at")).is_not_null());
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}
fn remove_client(now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "academy_role_client"))
        .value("removed_at", at(now))
        .and_where(Expr::col("removed_at").is_null())
        .returning_col("organisation_id")
        .take();
    signed(
        write,
        "client_organisation_memberships",
        "updated",
        "organisation_id",
    )
}
fn new_delegation(actor: &str) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "academy_role_delegation"))
        .columns(["user_id", "enabled", "version", "updated_by"])
        .select_from(
            Query::select()
                .column("id")
                .expr(Expr::Constant(true.into()))
                .expr(Expr::Constant(1.into()))
                .expr(uuid(actor))
                .from(("private", "academy_role_target"))
                .take(),
        )
        .expect("four delegation columns")
        .returning_col("user_id");
    signed(
        write,
        "academy_management_delegations",
        "created",
        "user_id",
    )
}
fn delegation(actor: &str, grant: bool, next: i32, prior: i32, now: &str) -> WithQuery {
    let mut write = Query::update();
    write
        .table(("private", "academy_role_delegation"))
        .value("enabled", Expr::Constant(grant.into()))
        .value("version", next)
        .value("updated_by", uuid(actor))
        .value("updated_at", at(now))
        .and_where(Expr::col("version").eq(prior))
        .returning_col("user_id");
    if !grant {
        write.and_where(Expr::col("enabled"));
    }
    signed(
        write,
        "academy_management_delegations",
        "updated",
        "user_id",
    )
}
fn new_participant(link: &str, actor: &str, now: &str) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "academy_role_participant"))
        .columns([
            "organisation_id",
            "user_id",
            "status",
            "link_request_id",
            "invited_by",
            "joined_at",
        ])
        .select_from(
            Query::select()
                .columns(["organisation_id", "id"])
                .expr(literal("active"))
                .expr(uuid(link))
                .expr(uuid(actor))
                .expr(at(now))
                .from(("private", "academy_role_target"))
                .take(),
        )
        .expect("six participant columns")
        .returning_col("organisation_id");
    signed(
        write,
        "company_participant_memberships",
        "created",
        "organisation_id",
    )
}
fn participant(link: &str, actor: &str, next: i32, prior: i32, now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "academy_role_participant"))
        .value("status", literal("active"))
        .value("invitation_id", Expr::Keyword(Keyword::Null))
        .value("link_request_id", uuid(link))
        .value("invited_by", uuid(actor))
        .value("joined_at", at(now))
        .value("removed_at", Expr::Keyword(Keyword::Null))
        .value("version", next)
        .and_where(Expr::col("version").eq(prior))
        .returning_col("organisation_id")
        .take();
    signed(
        write,
        "company_participant_memberships",
        "updated",
        "organisation_id",
    )
}
fn participant_events(mut q: WithQuery, rows: SelectStatement) -> WithQuery {
    let mut insert = Query::insert();
    insert
        .into_table(("private", "command_participant_events"))
        .columns(["organisation_id", "kind", "occurred_at"])
        .select_from(rows)
        .expect("three participant event columns");
    let mut cte = CommonTableExpression::new();
    cte.table_name("participant_event").query(insert);
    q.cte(cte);
    q
}
fn remove_participant(next: i32, prior: i32, now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "academy_role_participant"))
        .value("status", literal("removed"))
        .value("removed_at", at(now))
        .value("version", next)
        .and_where(Expr::col("status").eq(literal("active")))
        .and_where(Expr::col("version").eq(prior))
        .returning(Query::returning().columns([
            "organisation_id",
            "user_id",
            "status",
            "removed_at",
        ]))
        .take();
    let events = Query::select()
        .column(("c", "organisation_id"))
        .expr(literal("association_removed"))
        .column(("c", "removed_at"))
        .from_as("changed", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_role_participant"),
            "previous",
            Expr::col(("previous", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("previous", "organisation_id")).equals(("c", "organisation_id"))),
        )
        .and_where(Expr::col(("previous", "status")).eq(literal("active")))
        .and_where(Expr::col(("c", "status")).eq(literal("removed")))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::Constant(1.into()))
                .from(("private", "command_participant_internal"))
                .take(),
        ))
        .take();
    participant_events(
        signed(
            write,
            "company_participant_memberships",
            "updated",
            "organisation_id",
        ),
        events,
    )
}
fn remove_enrolments(now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "academy_role_enrolments"))
        .value("status", literal("removed"))
        .value("updated_at", at(now))
        .and_where(Expr::col("status").eq(literal("enrolled")))
        .returning(Query::returning().columns(["course_run_id", "user_id"]))
        .take();
    let events = Query::select()
        .column(("a", "organisation_id"))
        .expr(literal("course_enrolment_changed"))
        .expr(at(now))
        .from_as("changed", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "command_participant_courses"),
            "a",
            Expr::col(("a", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("a", "course_run_id")).equals(("c", "course_run_id"))),
        )
        .take();
    participant_events(
        signed(write, "course_enrolments", "updated", "course_run_id"),
        events,
    )
}

async fn execute(db: &mut PgConnection, command: WithQuery) -> Result<u64> {
    let (sql, args) = statement(&command);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn grant_assignment(db: &mut PgConnection) -> Result<()> {
    execute(db, assignment(true)).await?;
    Ok(())
}
pub(super) async fn revoke_assignment(db: &mut PgConnection) -> Result<()> {
    execute(db, assignment(false)).await?;
    Ok(())
}
pub(super) async fn grant_client(db: &mut PgConnection) -> Result<()> {
    if execute(db, restore_client()).await? == 0 {
        execute(db, new_client()).await?;
    }
    Ok(())
}
pub(super) async fn revoke_client(db: &mut PgConnection, now: String) -> Result<()> {
    execute(db, remove_client(&now)).await?;
    Ok(())
}
pub(super) async fn create_delegation(db: &mut PgConnection, actor: &str) -> Result<bool> {
    Ok(execute(db, new_delegation(actor)).await? == 1)
}
pub(super) async fn update_delegation(
    db: &mut PgConnection,
    actor: &str,
    grant: bool,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    Ok(execute(db, delegation(actor, grant, next, prior, &now)).await? == 1)
}
pub(super) async fn create_participant(
    db: &mut PgConnection,
    link: &str,
    actor: &str,
    now: String,
) -> Result<bool> {
    Ok(execute(db, new_participant(link, actor, &now)).await? == 1)
}
pub(super) async fn update_participant(
    db: &mut PgConnection,
    link: &str,
    actor: &str,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    Ok(execute(db, participant(link, actor, next, prior, &now)).await? == 1)
}
pub(super) async fn revoke_participant(
    db: &mut PgConnection,
    next: i32,
    prior: i32,
    now: String,
) -> Result<bool> {
    Ok(execute(db, remove_participant(next, prior, &now)).await? == 1)
}
pub(super) async fn revoke_enrolments(db: &mut PgConnection, now: String) -> Result<()> {
    execute(db, remove_enrolments(&now)).await?;
    Ok(())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static ASSIGN: LazyLock<[String; 2]> =
    LazyLock::new(|| [wire(assignment(true)), wire(assignment(false))]);
static PARTICIPANTS: LazyLock<[String; 3]> = LazyLock::new(|| {
    [
        wire(new_participant("", "", "")),
        wire(participant("", "", 1, 0, "")),
        wire(remove_participant(1, 0, "")),
    ]
});
static ENROL: LazyLock<String> = LazyLock::new(|| wire(remove_enrolments("")));
/// Installer-only signatures for nested role, participant and capacity gates.
pub fn academy_assignment_signatures() -> [&'static str; 2] {
    [&ASSIGN[0], &ASSIGN[1]]
}
pub fn academy_removal_signature() -> &'static str {
    &PARTICIPANTS[2]
}
pub fn academy_enrolment_signature() -> &'static str {
    &ENROL
}
pub fn academy_role_hooks() -> &'static [Hook] {
    static CLIENT: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            wire(new_client()),
            wire(restore_client()),
            wire(remove_client("")),
        ]
    });
    static DELEGATION: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            wire(new_delegation("")),
            wire(delegation("", true, 1, 0, "")),
            wire(delegation("", false, 1, 0, "")),
        ]
    });
    static A: LazyLock<[&str; 2]> = LazyLock::new(academy_assignment_signatures);
    static P: LazyLock<[&str; 3]> = LazyLock::new(|| PARTICIPANTS.each_ref().map(String::as_str));
    static C: LazyLock<[&str; 3]> = LazyLock::new(|| CLIENT.each_ref().map(String::as_str));
    static D: LazyLock<[&str; 3]> = LazyLock::new(|| DELEGATION.each_ref().map(String::as_str));
    static E: LazyLock<[&str; 1]> = LazyLock::new(|| [academy_enrolment_signature()]);
    static HOOKS: LazyLock<[Hook; 5]> = LazyLock::new(|| {
        [
            ("public.user_roles", "user_id", "all", &*A),
            (
                "public.client_organisation_memberships",
                "organisation_id",
                "all",
                &*C,
            ),
            (
                "private.academy_management_delegations",
                "user_id",
                "all",
                &*D,
            ),
            (
                "private.company_participant_memberships",
                "organisation_id",
                "all",
                &*P,
            ),
            ("public.course_enrolments", "course_run_id", "all", &*E),
        ]
    });
    &*HOOKS
}
#[test]
fn signatures_bind_runtime_values_and_preserve_distinct_actions() {
    let hooks = academy_role_hooks();
    let unique = hooks
        .iter()
        .flat_map(|h| h.3.iter())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique.len(), 12);
    assert_eq!(
        wire(remove_participant(19, 18, "2026-01-01")),
        academy_removal_signature()
    );
    assert_eq!(
        wire(remove_enrolments("2026-02-01")),
        academy_enrolment_signature()
    );
    assert_eq!(wire(delegation("actor", true, 8, 7, "time")), hooks[2].3[1]);
    assert_eq!(
        wire(participant("link", "actor", 8, 7, "time")),
        hooks[3].3[1]
    );
}
