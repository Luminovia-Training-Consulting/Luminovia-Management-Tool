//! Optional final step after --deletion-all, in the explicit executor installer
//! transaction. Never install the preview role or its command grants on the
//! executor. Reinstalling the preview views alone closes the execution gates.
use std::io::{self, Write};

use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, QueryBuilder,
    SelectStatement,
};

#[path = "execution/actors.rs"]
mod actors;
#[path = "execution/context.rs"]
mod context;
#[path = "execution/document.rs"]
mod document;

fn invalid() -> io::Error {
    io::Error::other("unexpected deletion projection template")
}

// Read only the fixed SQL emitted by the current binary. Never splice database
// definitions, saved predicates or operator-supplied SQL into these views.
fn section<'a>(sql: &'a str, start: &str, end: &str) -> io::Result<&'a str> {
    let (_, tail) = sql.split_once(start).ok_or_else(invalid)?;
    if tail.contains(start) {
        return Err(invalid());
    }
    Ok(tail.split_once(end).ok_or_else(invalid)?.0)
}

fn actor(sql: &str, name: &str) -> io::Result<String> {
    let prefix = format!("create or replace view private.deletion_{name}_actor ");
    let body = section(sql, &prefix, ";")?;
    if !body.contains("current_user=session_user")
        || !body.contains("('/rpc/deletion_preview','/rpc/deletion_confirm')")
    {
        return Err(invalid());
    }
    Ok(format!("{prefix}{body}"))
}

fn append(base: &str, branches: impl IntoIterator<Item = SelectStatement>) -> String {
    let mut sql = base.to_owned();
    for branch in branches {
        sql.push_str("\n union all ");
        sql.push_str(&branch.to_string(PostgresQueryBuilder));
    }
    sql
}

pub(crate) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    super::validate(reviewer)?;
    super::validate(worker)?;
    if reviewer == worker {
        return Err(invalid());
    }
    let mut remaining = Vec::new();
    let mut other = Vec::new();
    let mut platform = Vec::new();
    super::install_remaining(&mut remaining, reviewer)?;
    super::install_other(&mut other, reviewer)?;
    super::install_platform(&mut platform, reviewer)?;
    let remaining = std::str::from_utf8(&remaining).map_err(|_| invalid())?;
    let other = std::str::from_utf8(&other).map_err(|_| invalid())?;
    let platform = std::str::from_utf8(&platform).map_err(|_| invalid())?;
    let review_actor = append(&actor(remaining, "review")?, actors::review());
    let other_actor = append(&actor(other, "other")?, actors::other(accounts));
    let document_base = "create or replace view private.deletion_document_target ";
    let document_target = append(
        &format!("{document_base}{}", section(other, document_base, ";")?),
        [document::statement()],
    );
    let check = context::check(reviewer, worker);
    let context = context::statement(worker, accounts).to_string(PostgresQueryBuilder);

    writeln!(
        out,
        r#"
{check};
create or replace view private.deletion_execution_context with(security_barrier=true) as {context};
revoke all on private.deletion_execution_context from public,anon,authenticated,service_role,"{worker}","{reviewer}";

{review_actor};
{other_actor};
-- The manifest independently verifies both storage fences for each current
-- version against this exact operation before allowing any object removal.

{document_target};

grant select on private.deletion_visible_room,private.deletion_block_label,
 private.deletion_document_target,private.deletion_keys_saved_job_views,
 private.deletion_keys_wiki_pages,private.deletion_keys_wiki_revisions,
 private.deletion_keys_forum_threads,private.deletion_keys_forum_posts,
 private.deletion_keys_forum_subscriptions,private.deletion_keys_forum_reports,
 private.deletion_keys_forum_post_revisions to "{worker}";
"#
    )?;
    digests(out, platform, reviewer, worker, false, accounts)?;
    digests(out, other, reviewer, worker, true, accounts)
}

// Reuse the two reviewed catalogue inventories, including their key exclusions.
// Emit no source-table grants, account commands, lock statements or conditional
// role changes. The worker may see a relation's digest projection only if that
// exact relation appears in this actor's still-pending, confirmed manifest.
fn digests(
    out: &mut impl Write,
    sql: &str,
    reviewer: &str,
    worker: &str,
    document: bool,
    accounts: bool,
) -> io::Result<()> {
    let start = "with roots as (select unnest(array[";
    let cte = section(sql, start, "select format('grant select(%s)")?;
    if cte.contains(';') || !cte.contains("projections as (") {
        return Err(invalid());
    }
    let family = if document { "other_digest" } else { "digest" };
    let eligible = |kind, target| {
        Expr::col(("e", "kind")).eq(kind).and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", target), "t")
                .and_where(Expr::col(("t", "id")).equals(("e", "target")))
                .take(),
        ))
    };
    let gate = if document {
        let documents = eligible("document", "deletion_document_target");
        if accounts {
            documents.or(eligible("account", "deletion_account_target"))
        } else {
            documents
        }
    } else {
        Expr::col(("e", "kind")).is_not_in(["document", "account"])
    };
    let reviewer_gate = section(
        sql,
        "md5(to_jsonb(row_data)::text) review_hash from %s row_data\n where ",
        "',t.id,p.cols,t.id::regclass,",
    )?;
    if !reviewer_gate.starts_with("session_user=%L::name and current_user=session_user and ")
        || reviewer_gate.contains(';')
    {
        return Err(invalid());
    }
    let reviewer_gate = reviewer_gate.replace("''", "'");
    // Placeholders refer to the current inventory row and are quoted by pg_catalog.format.
    let scope = Expr::col(("e", "scope")).binary(
        sea_query::extension::postgres::PgBinOper::Contains,
        Func::cust("pg_catalog.jsonb_build_array").arg(
            Func::cust("pg_catalog.jsonb_build_object")
                .arg("table")
                .arg(Expr::custom_keyword("%L").cast_as("text")),
        ),
    );
    let condition = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_execution_context"), "e")
            .and_where(Expr::col(("e", "applied")).not())
            .and_where(gate)
            .and_where(scope)
            .take(),
    );
    let mut predicate = String::new();
    PostgresQueryBuilder.prepare_expr(&condition, &mut predicate);
    let view = format!(
        "create or replace view private.deletion_{family}_%s with (security_barrier=true) as
 select %s,md5(to_jsonb(row_data)::text) review_hash from %s row_data
 where ({reviewer_gate}) or {predicate}"
    );
    let id = || Expr::col(("t", "id"));
    let privilege = |login: &str, relation: Expr| {
        Expr::from(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(login.to_owned())
                .arg(relation)
                .arg("SELECT"),
        )
    };
    let mut query = Query::select();
    query.expr(Func::cust("pg_catalog.format").arg(view).arg(id()).arg(Expr::col(("p", "cols")))
        .arg(id().cast_as("regclass")).arg(reviewer.to_owned()).arg(id().cast_as("regclass").cast_as("text")))
        .expr(Func::cust("pg_catalog.format").arg(format!("revoke all on private.deletion_{family}_%s from public,anon,authenticated,service_role")).arg(id()))
        .expr(Func::cust("pg_catalog.format").arg(format!("grant select on private.deletion_{family}_%s to %I")).arg(id()).arg(worker.to_owned()))
        .from_as("roots", "t")
        .join_as(JoinType::InnerJoin, "projections", "p", Expr::col(("p", "id")).equals(("t", "id")))
        .and_where(privilege(reviewer, Func::cust("pg_catalog.format").arg(format!("private.deletion_{family}_%s")).arg(id()).into()))
        .and_where(privilege(worker, id()).not());
    // No account-only key or audit projection is part of document removal.
    if document && !accounts {
        query.and_where(id().cast_as("regclass").cast_as("text").is_in([
            "public.documents",
            "public.document_versions",
            "public.profile_avatars",
            "private.document_organisation",
            "private.qualification_evidence",
            "private.qualification_events",
            "private.course_submissions",
            "private.course_exam_results",
            "private.course_resources",
            "private.course_assignment_attempts",
            "private.course_assignment_reviews",
            "public.notifications",
            "private.notification_email_outbox",
            "private.customer_order_receipts",
        ]));
    }
    let body = query
        .order_by(("t", "id"), Order::Asc)
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{start}{cte}
{body}
\gexec"#
    )
}
