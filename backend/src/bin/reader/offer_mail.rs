//! Only a publication authenticated by the current command can publish an
//! offer. Install after the publication boundary and the native recipient
//! policy. Do not expose addresses, learner profiles or subscription data.
use super::commands::Commands;
use std::io::{self, Write};

const SOURCE: &str = r#"current_user='authenticated' and current_setting('request.method',true)='POST'
 and exists(select from private.reader_installation where edition='internal')
 and exists(select from private.notification_published_jobs b
 where b.job_id=nullif(current_setting('luminovia.published_job',true),'')::uuid)"#;

// The once-only receipt must have been inserted by this very transaction.
// A successful command may run within a savepoint with a child xid.
const PUBLICATION: &str = r#"exists(select from private.course_offer_mail_publications b
 where b.job_id=nullif(current_setting('luminovia.published_job',true),'')::uuid and b.portal_notice
 and (b.xmin=pg_current_xact_id()::xid or b.xmin in (
 select transactionid from pg_catalog.pg_locks where pid=pg_backend_pid()
 and locktype='transactionid' and mode='ExclusiveLock' and granted)))"#;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut c = Commands::new(out, Some(login));
    c.install("offer_mail_",SOURCE,&[
 ("job","id,course_run_id,claim_deadline,urgent_reopened_at","public.jobs j",
 "j.id=nullif(current_setting('luminovia.published_job',true),'')::uuid and j.status='published'
 and exists(select from public.course_runs r where r.id=j.course_run_id and r.archived_at is null)","select"),
 ("slots","id,course_session_id,starts_at,ends_at","public.job_sessions",
 "job_id in(select id from private.offer_mail_job)","select"),
 ("plan","id,starts_at,ends_at","public.course_sessions",
 "course_run_id in(select course_run_id from private.offer_mail_job)","select"),
 ("publication","job_id,portal_notice","private.course_offer_mail_publications",
 "portal_notice and job_id in(select id from private.offer_mail_job)","insert(job_id,portal_notice)")
 ])?;
    let gate=format!("({SOURCE}) and ({PUBLICATION}) and current_setting('luminovia.filter_origin',true)='published'
 and current_setting('luminovia.filter_kind',true)='course_offer_published'
 and nullif(current_setting('luminovia.filter_resource',true),'')::uuid=nullif(current_setting('luminovia.published_job',true),'')::uuid
 and current_setting('luminovia.filter_stage',true)='insert'");
    c.install("offer_mail_",&gate,&[
 ("notices","id,user_id,resource_id,kind,created_at","public.notifications n",
 "n.kind='course_offer_published' and n.resource_id=nullif(current_setting('luminovia.published_job',true),'')::uuid
 and n.created_at=transaction_timestamp() and n.user_id in(select user_id from private.np_selected)",
 "select(id),insert(user_id,kind,resource_id)"),
 ("fresh","id,user_id,created_at","public.notifications n",
 "n.kind='course_offer_published' and n.resource_id=nullif(current_setting('luminovia.published_job',true),'')::uuid
 and n.created_at=transaction_timestamp()
 and n.id=any(string_to_array(nullif(current_setting('luminovia.offer_mail_ids',true),''),',')::uuid[])
 and (n.xmin=pg_current_xact_id()::xid or n.xmin in(
 select transactionid from pg_catalog.pg_locks where pid=pg_backend_pid()
 and locktype='transactionid' and mode='ExclusiveLock' and granted))
 and n.user_id in(select user_id from private.np_selected)","select"),
 // Address validation stays inside the visibility predicate. Nothing about
 // an unconfirmed or malformed address is available to the command.
 ("delivery","user_id,email_enabled,version","private.delivery_preferences d",
 r#"exists(select from private.offer_mail_fresh n join auth.users u on u.id=n.user_id
 join private.notification_preferences p on p.user_id=u.id and p.job_updates
 join public.profiles a on a.id=u.id and a.active
 where n.user_id=d.user_id and u.email_confirmed_at is not null and length(u.email)<=254
 and u.email ~ '^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\.[^[:space:]<>@,;]+$'
 and exists(select from public.user_roles r where r.user_id=u.id and r.role in('lecturer','senior_lecturer')))"#,"select"),
 ("outbox","notification_id,occurrence_at","private.notification_email_outbox o",
 "exists(select from private.offer_mail_fresh n join private.offer_mail_delivery d on d.user_id=n.user_id
 where o.notification_id=n.id and o.occurrence_at=n.created_at and (d.email_enabled or d.version=1))",
 "insert(notification_id,occurrence_at)")
 ])
}
