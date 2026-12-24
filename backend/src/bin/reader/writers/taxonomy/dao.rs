//! SeaQuery builders, pinned v1 lock SQL, and trigger DDL helpers for `taxonomy`.
use crate::commands::{setting, uid};
use crate::trigger_catalogue::signature_hash;
use crate::trigger_verification::role_check;
use sea_query::{
    BinOper, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, extension::postgres::PgExpr,
};
use std::io::{self, Write};

// Pinned v1 lock statements matched byte-for-byte against `current_query() collate "C"`.
pub(super) const OWNER_LOCK: &str = "select r.organisation_id::text,t.owner_organisation_id::text
 from private.taxonomy_changed_runs r join private.taxonomy_run_templates t on t.id=r.template_id
 where r.id=any($1::text[]::uuid[]) order by t.id for share of t";
pub(super) const TOPIC_LOCK: &str =
    "select archived_at is null from private.taxonomy_selected_topics t
 where t.id=any($1::text[]::uuid[]) order by t.id for share";

// Trigger WHEN fragment matching the authenticated writer identity.
pub(super) fn actor_when(login: &str) -> String {
    format!(
        "session_user='{login}'::name and current_user='authenticated'::name
 and current_setting('request.method',true)='POST' and auth.uid() is not null"
    )
}

fn actor_expr(login: &str) -> Expr {
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")))
        .and(setting("request.method").eq("POST"))
        .and(uid().is_not_null())
}

fn current_query_c() -> Expr {
    Expr::from(Func::cust("pg_catalog.current_query"))
        .binary(BinOper::Custom("COLLATE"), Expr::col("C"))
}

/// Emit the taxonomy lock and selection security-barrier views.
pub(super) fn write_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    let [typed_topics, typed_owner] =
        luminovia_backend::invoice_repository::taxonomy_lock_signatures();
    let actor = actor_expr(login);
    let change_lock = Query::select()
        .distinct()
        .expr_as(Expr::val(1), "guard")
        .from(("public", "topics"))
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder);
    let selected_topics = Query::select()
        .columns(["id", "archived_at"])
        .from(("public", "topics"))
        .and_where(actor.clone())
        .and_where(current_query_c().is_in([TOPIC_LOCK, typed_topics.as_str()]))
        .to_string(PostgresQueryBuilder);
    let locks = Query::select()
        .column("transactionid")
        .from(("pg_catalog", "pg_locks"))
        .and_where(Expr::col("locktype").eq("transactionid"))
        .and_where(Expr::col("granted"))
        .and_where(Expr::col("mode").eq("ExclusiveLock"))
        .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
        .take();
    let changed_runs = Query::select()
        .columns(["id", "template_id", "organisation_id"])
        .from_as(("public", "course_runs"), "r")
        .and_where(actor)
        .and_where(current_query_c().is_in([OWNER_LOCK, typed_owner.as_str()]))
        .and_where(Expr::col(("r", "xmin")).in_subquery(locks))
        .to_string(PostgresQueryBuilder);
    let run_templates = Query::select()
        .columns(["id", "owner_organisation_id"])
        .from(("public", "course_templates"))
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("template_id")
                    .from(("private", "taxonomy_changed_runs"))
                    .take(),
            ),
        )
        .to_string(PostgresQueryBuilder);
    // View DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        "create or replace view private.taxonomy_change_lock with(security_barrier=true) as
 {change_lock};
create or replace view private.taxonomy_selected_topics with(security_barrier=true) as
 {selected_topics} with local check option;
create or replace view private.taxonomy_changed_runs with(security_barrier=true) as
 {changed_runs};
create or replace view private.taxonomy_run_templates with(security_barrier=true) as
 {run_templates} with local check option;
revoke all on private.taxonomy_selected_topics,private.taxonomy_change_lock,
 private.taxonomy_changed_runs,private.taxonomy_run_templates from public,anon,authenticated,service_role;
grant update on private.taxonomy_change_lock to authenticated;
grant select,update(id) on private.taxonomy_selected_topics,private.taxonomy_run_templates to authenticated;
grant select on private.taxonomy_changed_runs to authenticated;"
    )
}

pub(super) struct HookDdl<'a> {
    pub login: &'a str,
    pub actor: &'a str,
    pub table: &'a str,
    pub event: &'a str,
    pub name: &'a str,
    pub function: &'a str,
    pub digest: &'a str,
    pub original: &'a str,
    pub guard: &'a str,
    pub allowed: &'a str,
}

/// Verify the installed taxonomy trigger, replace its guard, and seal its comment via `\gexec`.
pub(super) fn write_hook_ddl(out: &mut impl Write, hook: HookDdl<'_>) -> io::Result<()> {
    let HookDdl {
        login,
        actor,
        table,
        event,
        name,
        function,
        digest,
        original,
        guard,
        allowed,
    } = hook;
    let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
    let call = format!("EXECUTE FUNCTION private.{function}()");
    let legacy = if original.is_empty() {
        String::new()
    } else {
        format!(" WHEN {original}")
    };
    let retained = if original.is_empty() {
        String::new()
    } else {
        format!("{original} and ")
    };
    let seal_expr =
        Expr::val(format!("Luminovia Rust {name} {login} v1 ")).concatenate(signature_hash(
            Func::cust("pg_catalog.pg_get_triggerdef")
                .arg(Expr::col(("t", "oid")))
                .into(),
        ));
    let trigger_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let fn_def = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let comment = Func::cust("pg_catalog.obj_description")
        .arg(Expr::col(("t", "oid")))
        .arg("pg_trigger");
    let check = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(table).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Expr::val(format!("private.{function}()")).cast_as("regprocedure")),
        )
        .and_where(signature_hash(fn_def.into()).eq(digest))
        .and_where(
            Expr::from(trigger_def.clone())
                .eq(format!("{shape}{legacy} {call}"))
                .or(Expr::from(
                    Func::cust("pg_catalog.starts_with")
                        .arg(trigger_def)
                        .arg(format!("{shape} WHEN ")),
                )
                .and(Expr::from(comment).eq(seal_expr.clone()))),
        )
        .take();
    let verification = role_check(login, Expr::exists(check));
    let seal_comment = Query::select()
        .expr(
            Func::cust("pg_catalog.format")
                .arg(format!("comment on trigger {name} on {table} is %L"))
                .arg(seal_expr),
        )
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(table).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .to_string(PostgresQueryBuilder);
    // Trigger DDL and psql `\gexec` meta-command cannot be expressed via sea-query.
    writeln!(
        out,
        r#"{verification};
create or replace trigger {name} {event} on {table} for each row
 when ({retained}({actor} and pg_trigger_depth()=0 and ({guard})
 and current_setting('luminovia.taxonomy_statement',true) in ({allowed})
 and current_setting('luminovia.taxonomy_statement',true)=encode(sha256(convert_to(current_query(),'UTF8')),'hex')) is not true)
 {call};
{seal_comment}
 \gexec"#
    )
}
