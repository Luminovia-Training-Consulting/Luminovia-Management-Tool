//! Company-scoped identities and decisions. A roster manager can see active
//! candidates. Keep membership, blocks and booking history separately scoped.
use super::{
    Projection,
    commands::{Commands, uid},
    exchange::staff_jobs,
    reader_scope::{grant, lecturer},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("roster_scope", scope()),
    built_view!("roster_people", people()),
    built_view!("roster_members", members()),
    built_view!("roster_jobs", jobs()),
    built_view!("roster_claims", claims()),
    built_view!("roster_sessions", sessions()),
    built_view!("roster_blocks", blocks()),
];

fn scope() -> SelectStatement {
    let privilege = Query::select()
        .expr_as(grant("organisations.manage"), "manager")
        .take();
    let client = Expr::col(("m", "organisation_id")).is_not_null();
    Query::select()
        .columns([("org", "id"), ("priv", "manager")])
        .expr_as(client.clone(), "client")
        .columns([("i", "edition"), ("i", "expires_at")])
        .from_as(("public", "organisations"), "org")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_subquery(InnerJoin, privilege, "priv", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("org", "id")),
        )
        .and_where(Expr::col(("org", "archived_at")).is_null())
        .and_where(Expr::col(("priv", "manager")).or(client).or(staff_jobs()))
        .take()
}

fn scoped(table: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", table), "l")
        .join_as(
            InnerJoin,
            ("private", "roster_scope"),
            "s",
            Expr::col(("s", "id")).equals(("l", "organisation_id")),
        )
        .take()
}

fn owned_jobs(mut q: SelectStatement, job: (&'static str, &'static str)) -> SelectStatement {
    q.join_as(
        InnerJoin,
        ("private", "reader_job_owners"),
        "o",
        Expr::col(("o", "job_id")).equals(job),
    )
    .join_as(
        InnerJoin,
        ("private", "dashboard_memberships"),
        "m",
        Expr::col(("m", "organisation_id")).equals(("o", "organisation_id")),
    )
    .take()
}

fn people() -> SelectStatement {
    let manager = Query::select()
        .expr(Expr::val(1))
        .from(("private", "roster_scope"))
        .and_where(Expr::col("manager"))
        .take();
    let related = |table| {
        scoped(table)
            .expr(Expr::val(1))
            .and_where(Expr::col(("l", "lecturer_id")).equals(("p", "id")))
            .take()
    };
    let blocked = related("company_lecturer_blocks")
        .and_where(Expr::col(("s", "client")))
        .take();
    let history = owned_jobs(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .take(),
        ("c", "job_id"),
    )
    .and_where(Expr::col(("c", "lecturer_id")).equals(("p", "id")))
    .take();
    Query::select()
        .columns([("p", "id"), ("p", "display_name"), ("p", "active")])
        .expr_as(lecturer(("p", "id")), "teacher")
        .from_as(("public", "profiles"), "p")
        .and_where(
            Expr::exists(manager)
                .or(Expr::exists(related("company_lecturers")))
                .or(Expr::exists(blocked))
                .or(Expr::exists(history)),
        )
        .take()
}
fn members() -> SelectStatement {
    scoped("company_lecturers")
        .columns([("l", "organisation_id"), ("l", "lecturer_id")])
        .and_where(Expr::col(("s", "edition")).eq("internal"))
        .take()
}
fn jobs() -> SelectStatement {
    owned_jobs(
        Query::select()
            .columns([("j", "id"), ("o", "organisation_id")])
            .from_as(("public", "jobs"), "j")
            .take(),
        ("j", "id"),
    )
}
fn claims() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "organisation_id"),
            ("c", "id"),
            ("c", "lecturer_id"),
            ("c", "job_id"),
            ("c", "status"),
            ("c", "created_at"),
            ("p", "display_name"),
            ("d", "decision"),
            ("d", "decided_at"),
            ("d", "rejection_released_at"),
        ])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("private", "roster_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "company_lecturer_decisions"),
            "d",
            Expr::col(("d", "claim_id")).equals(("c", "id")),
        )
        .take()
}
fn sessions() -> SelectStatement {
    Query::select()
        .columns([("a", "claim_id"), ("a", "starts_at")])
        .from_as(("public", "assignment_sessions"), "a")
        .join_as(
            InnerJoin,
            ("private", "roster_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "claim_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("a", "released_at")).is_null())
        .take()
}
fn can_manage() -> Expr {
    Expr::col(("s", "manager")).or(Expr::col(("s", "client")))
}
fn blocks() -> SelectStatement {
    scoped("company_lecturer_blocks")
        .columns(["organisation_id", "lecturer_id", "version", "blocked"].map(|k| ("l", k)))
        .and_where(can_manage())
        .take()
}
fn company(key: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "roster_scope"), "s")
        .and_where(Expr::col(("s", "id")).equals(key))
        .take()
}
fn audit() -> Expr {
    let membership = Expr::col("action")
        .is_in(["company.lecturer_added", "company.lecturer_removed"])
        .and(Expr::exists(
            company("resource_id").and_where(can_manage()).take(),
        ));
    let block = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "roster_blocks"), "b")
        .and_where(Expr::col(("b", "lecturer_id")).equals("resource_id"))
        .and_where(
            Expr::col(("b", "organisation_id"))
                .cast_as("text")
                .eq(Expr::col("details").binary(PgBinOper::CastJsonField, "organisation_id")),
        )
        .take();
    let restriction = Expr::col("action")
        .is_in(["company.lecturer_blocked", "company.lecturer_unblocked"])
        .and(Expr::exists(block));
    Expr::col("actor_id")
        .eq(uid())
        .and(membership.or(restriction))
}
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let scope = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "roster_scope"), "s")
            .and_where(can_manage())
            .take(),
    );
    let internal = || {
        company("organisation_id")
            .and_where(Expr::col(("s", "edition")).eq("internal"))
            .take()
    };
    let remove = Expr::exists(internal().and_where(can_manage()).take());
    let eligible = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "roster_people"), "p")
        .and_where(Expr::col(("p", "id")).equals("lecturer_id"))
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "teacher")))
        .take();
    let add = Expr::exists(internal().and_where(Expr::col(("s", "manager"))).take())
        .and(Expr::exists(eligible));
    let restriction = Expr::exists(company("organisation_id").and_where(can_manage()).take());
    access.install_built(
        "roster_",
        scope,
        &[
            (
                "remove",
                "organisation_id,lecturer_id",
                "private.company_lecturers",
                remove,
                "select,delete",
            ),
            (
                "add",
                "organisation_id,lecturer_id",
                "private.company_lecturers",
                add,
                "insert",
            ),
            (
                "restriction",
                "organisation_id,lecturer_id,blocked,version",
                "private.company_lecturer_blocks",
                restriction,
                "select,insert,update(blocked,version)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(),
                "insert",
            ),
        ],
    )
}

#[test]
fn roster_includes_both_teaching_roles_and_scopes_history() {
    let sql = people().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "'lecturer'",
        "'senior_lecturer'",
        "dashboard_memberships",
        "reader_job_owners",
        "company_lecturer_blocks",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}

#[test]
fn single_privilege_row_uses_a_join_that_accepts_an_on_clause() {
    // SeaQuery's subquery join emits ON TRUE even for CROSS JOIN.
    let sql = scope().to_string(sea_query::PostgresQueryBuilder);
    assert!(!sql.contains("CROSS JOIN (SELECT"), "{sql}");
    assert!(sql.contains("organisations.manage"));
}
