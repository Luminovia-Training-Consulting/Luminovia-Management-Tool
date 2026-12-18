//! Only a reviewed command on the writer login may take responsibility for
//! the publication. Other logins and unrelated statements retain their hooks.
use super::{commands::Commands, notice_policy, offer_mail};
use crate::commands::{path, setting, setting_uuid};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let rows = published_jobs(login).to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"create or replace view private.notification_published_jobs with (security_barrier=true) as
 {rows};
 revoke all on private.notification_published_jobs from public,anon,authenticated,service_role;
 grant select on private.notification_published_jobs to authenticated;"#
    )?;
    notice_policy::install(out, login)?;
    offer_mail::install(out, login)?;
    let notices = notice_write();
    let permission = setting("luminovia.filter_origin")
        .eq("published")
        .and(setting("request.method").eq("POST"));
    Commands::new(out, Some(login)).install_built(
        "published_",
        permission,
        &[(
            "notices",
            "user_id,kind,resource_id,created_at,read_at",
            "public.notifications",
            notices,
            "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
        )],
    )?;
    guards(out, login)
}

fn published_jobs(login: &str) -> SelectStatement {
    let cancelled = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "status")).eq("cancelled"))
        .take();
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .column(("j", "status"))
        .expr_as(Expr::exists(cancelled), "cancelled")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")))
        .and_where(Expr::custom_keyword("CURRENT_USER").eq("authenticated"))
        .and_where(setting("request.method").eq("POST"))
        .and_where(crate::commands::scalar_field("market_actor", "manager"))
        .and_where(path().is_in([
            "/rpc/create_job",
            "/rpc/create_capacity_job",
            "/rpc/create_commission_job",
            "/rpc/publish_client_request",
            "/rpc/create_course_run_job",
            "/rpc/create_training_offer_from_preset",
            "/rpc/training_offer_creator_draft_action",
            "/rpc/review_training_block",
            "/rpc/manage_job_offer",
            "/rpc/set_job_status",
            "/rpc/platform_json_plan",
        ]))
        .and_where(Expr::col(("j", "id")).eq(setting_uuid("luminovia.published_job")))
        .and_where(crate::commands::current_change("j"))
        .take()
}

fn notice_write() -> Expr {
    Expr::col("kind")
        .is_in(["job_reopened", "job_matching"])
        .and(
            Expr::tuple([
                Expr::col("user_id"),
                Expr::col("kind"),
                Expr::col("resource_id"),
            ])
            .in_subquery(
                Query::select()
                    .columns(["user_id", "kind", "resource_id"])
                    .from(("private", "np_selected"))
                    .take(),
            ),
        )
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);
const MUTATIONS: &str = r#"(starts_with(current_query(),'with changed as (insert into private.create_job_jobs(')
      or starts_with(current_query(),'insert into private.create_job_jobs(')
      or starts_with(current_query(),'update private.create_job_jobs set status=')
      or starts_with(current_query(),'update private.lifecycle_offer set status='))"#;
const MATCH: &str = "e357deacaf39e3ae04551edd68206d316bd349743253a1a646085ca82c582a7e";
const HOOKS: &[Hook] = &[
    (
        "notify_published_job",
        "jobs",
        "INSERT OR UPDATE",
        "notify_matching_job",
        MATCH,
        "",
        MUTATIONS,
    ),
    (
        "notify_changed_job_requirements",
        "job_requirements",
        "INSERT OR DELETE OR UPDATE",
        "notify_matching_job",
        MATCH,
        "",
        "(starts_with(current_query(),'insert into private.create_job_requirements(') or starts_with(current_query(),'with changed as (insert into private.create_job_requirements('))",
    ),
    (
        "notify_course_offer_mail",
        "jobs",
        "INSERT OR UPDATE",
        "queue_course_offer_publication_mail",
        "1e08c0a5bca4dc31da02ef7dfc4b284665a3b8feb3445f51155f1ffc818f3d28",
        "(new.status = 'published'::text)",
        MUTATIONS,
    ),
];

pub(super) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS
        .iter()
        .map(|&(name, table, _, function, digest, _, _)| {
            (
                format!("public.{table}"),
                name.to_owned(),
                function.to_owned(),
                digest.to_owned(),
            )
        })
}

fn guards(out: &mut impl Write, login: &str) -> io::Result<()> {
    for &(name, table, events, function, digest, initial, scope) in HOOKS {
        let scope = super::writers::activity_guard(scope);
        let shape = format!(
            "CREATE CONSTRAINT TRIGGER {name} AFTER {events} ON public.{table} DEFERRABLE INITIALLY DEFERRED FOR EACH ROW"
        );
        let call = format!("EXECUTE FUNCTION private.{function}()");
        let prior = if initial.is_empty() {
            String::new()
        } else {
            format!(" WHEN ({initial})")
        };
        let condition = if initial.is_empty() {
            String::new()
        } else {
            format!("{initial} and ")
        };
        let seal = format!(
            "'Luminovia Rust publication {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{function}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected${shape}{prior} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$) and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
 drop trigger {name} on public.{table};
 {shape} when ({condition}((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('luminovia.publication_source',true)='signed-job-v1'
 and {scope}) is not true)) {call};
 select format('comment on trigger {name} on public.{table} is %L',{seal})
 from pg_trigger t where t.tgrelid='public.{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_scope_keeps_job_transaction_and_notice_tuple_pins() {
        let rows = published_jobs("publication_writer").to_string(PostgresQueryBuilder);
        for fragment in [
            "CURRENT_USER = 'authenticated'",
            "request.method",
            "market_actor",
            "luminovia.published_job",
            "ExclusiveLock",
            "/rpc/create_job",
            "/rpc/platform_json_plan",
        ] {
            assert!(rows.contains(fragment), "missing {fragment}");
        }
        let notices = Query::select()
            .expr(notice_write())
            .take()
            .to_string(PostgresQueryBuilder);
        assert!(notices.contains("job_reopened"));
        assert!(notices.contains("job_matching"));
        assert!(notices.contains("np_selected"));
        assert!(notices.contains("resource_id"));
    }
}
