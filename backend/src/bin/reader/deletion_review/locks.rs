//! Installer-only relation locks. The lock view is non-updatable and returns
//! no rows. Only the base and handover inventories grant source-table reads.
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement, UnionType, WithClause,
};
use std::io::{self, Write};
#[path = "lock_relations.rs"]
mod relations;
pub(crate) fn role(login: &str) -> String {
    crate::trigger_verification::role_check(
        login,
        Expr::exists(crate::worker_login::removal(login)),
    )
}
pub(super) enum Scope {
    All,
    Other,
    Handover,
}
fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn reg(name: &'static str) -> Expr {
    Expr::val(name).cast_as("regclass")
}
fn roots(names: &[&str]) -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::from(
                Func::cust("pg_catalog.unnest").arg(
                    Expr::val(names.iter().copied().map(String::from).collect::<Vec<_>>())
                        .cast_as("regclass[]"),
                ),
            )
            .cast_as("oid"),
            "id",
        )
        .take()
}
fn targets(scope: Scope) -> SelectStatement {
    let mut children = Query::select();
    children
        .column(("k", "conrelid"))
        .from_as(("pg_catalog", "pg_constraint"), "k")
        .join_as(
            JoinType::InnerJoin,
            "roots",
            "r",
            c("r", "id").equals(("k", "confrelid")),
        )
        .and_where(c("k", "contype").eq("f"))
        .and_where(
            c("k", "connamespace")
                .is_in(["public", "private"].map(|v| Expr::val(v).cast_as("regnamespace"))),
        );
    if matches!(scope, Scope::Other) {
        children.and_where(
            c("k", "conrelid")
                .eq(reg("public.audit_events"))
                .and(c("k", "conname").eq("audit_events_actor_id_fkey"))
                .not(),
        );
    }
    let mut ids = match scope {
        Scope::Handover => roots(&[
            "private.company_dispatch_settings",
            "private.course_workspace_settings",
        ]),
        _ => Query::select().column("id").from("roots").take(),
    };
    ids.union(UnionType::Distinct, children).take()
}
pub(super) fn catalogue(names: &[&str], scope: Scope) -> WithClause {
    let mut clause = WithClause::new();
    for (name, query) in [("roots", roots(names)), ("targets", targets(scope))] {
        let mut cte = CommonTableExpression::new();
        cte.table_name(name).query(query);
        clause.cte(cte);
    }
    clause
}

pub(super) fn append(query: &mut SelectStatement, id: Expr, login: &str) {
    let relation = id.clone().cast_as("regclass");
    let ddl=Func::cust("pg_catalog.format")
        .arg("create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false")
        .arg(id.clone()).arg(relation);
    let restrict = Func::cust("pg_catalog.format")
        .arg("revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role")
        .arg(id.clone());
    let grant = Func::cust("pg_catalog.format")
        .arg("grant update on private.deletion_lock_%s to %I")
        .arg(id)
        .arg(login);
    query.expr(ddl).expr(restrict).expr(grant);
}

enum Access {
    Read,
    LockOnly,
}
fn emit(out: &mut impl Write, login: &str, clause: WithClause, access: Access) -> io::Result<()> {
    let mut query = Query::select();
    let id = Expr::col("id");
    if matches!(access, Access::Read) {
        query.expr(
            Func::cust("pg_catalog.format")
                .arg("grant select on %s to %I")
                .arg(id.clone().cast_as("regclass"))
                .arg(login),
        );
    }
    append(&mut query, id, login);
    query
        .from("targets")
        .order_by("id", Order::Asc)
        .with_cte(clause);
    writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
}
pub(super) fn base(out: &mut impl Write, login: &str) -> io::Result<()> {
    emit(
        out,
        login,
        catalogue(relations::BASE, Scope::All),
        Access::Read,
    )
}
pub(crate) fn handover(out: &mut impl Write, login: &str) -> io::Result<()> {
    emit(
        out,
        login,
        catalogue(&["public.organisation_contacts"], Scope::Handover),
        Access::Read,
    )
}
pub(super) fn remaining(out: &mut impl Write, login: &str) -> io::Result<()> {
    emit(
        out,
        login,
        catalogue(
            &[
                "public.forum_threads",
                "public.forum_posts",
                "public.forum_subscriptions",
                "public.forum_reports",
                "public.forum_post_revisions",
                "public.wiki_pages",
                "public.wiki_revisions",
                "private.saved_job_views",
            ],
            Scope::All,
        ),
        Access::LockOnly,
    )
}
pub(super) fn audit(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut query = Query::select();
    append(&mut query, reg("public.audit_events").cast_as("oid"), login);
    writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
}

#[test]
fn lock_only_scopes_never_grant_source_reads() {
    for mode in [remaining as fn(&mut Vec<u8>, &str) -> io::Result<()>, audit] {
        let mut sql = Vec::new();
        mode(&mut sql, "review_login").unwrap();
        let text = String::from_utf8(sql).unwrap();
        assert!(!text.contains("grant select"));
        assert!(text.contains("select distinct 1 as guard"));
    }
}
