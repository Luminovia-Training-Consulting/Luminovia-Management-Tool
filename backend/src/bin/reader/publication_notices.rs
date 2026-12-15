//! Only a reviewed command on the writer login may take responsibility for
//! the publication. Other logins and unrelated statements retain their hooks.
use super::{commands::Commands, notice_policy, offer_mail};
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.notification_published_jobs with (security_barrier=true) as
 select j.id job_id,j.status,
 exists(select from public.job_claims c where c.job_id=j.id and c.status='cancelled') cancelled
 from public.jobs j
 where session_user='{login}'::name and current_user='authenticated' and current_setting('request.method',true)='POST'
 and (select manager from private.market_actor)
 and current_setting('request.path',true) in (
  '/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job','/rpc/publish_client_request',
  '/rpc/create_course_run_job','/rpc/create_training_offer_from_preset','/rpc/training_offer_creator_draft_action',
  '/rpc/review_training_block','/rpc/manage_job_offer','/rpc/set_job_status','/rpc/platform_json_plan')
 and j.id=nullif(current_setting('luminovia.published_job',true),'')::uuid
 and (j.xmin=pg_current_xact_id()::xid or j.xmin in (
 select transactionid from pg_locks where pid=pg_backend_pid() and locktype='transactionid' and mode='ExclusiveLock' and granted));
 revoke all on private.notification_published_jobs from public,anon,authenticated,service_role;
 grant select on private.notification_published_jobs to authenticated;"#
    )?;
    notice_policy::install(out, login)?;
    offer_mail::install(out, login)?;
    Commands::new(out,Some(login)).install("published_",
     "current_setting('luminovia.filter_origin',true)='published' and current_setting('request.method',true)='POST'",
     &[("notices","user_id,kind,resource_id,created_at,read_at","public.notifications",
        "kind in ('job_reopened','job_matching') and (user_id,kind,resource_id) in(select user_id,kind,resource_id from private.np_selected)",
        "select,insert(user_id,kind,resource_id),update(read_at,created_at)")])?;
    guards(out, login)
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
