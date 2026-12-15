use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "mail_retry_notice",
        r#"select n.id,n.user_id,n.kind,d.id outbox_id,n.created_at=d.occurrence_at same_occurrence,
 d.academy_release_commit
 from private.notification_email_outbox d join public.notifications n on n.id=d.notification_id
 where current_setting('request.path',true)='/rpc/retry_course_mail_delivery'
 and d.id=nullif(current_setting('luminovia.mail_delivery',true),'')::uuid
 and exists(select from private.oversight_actor where mail and writable)
 and n.kind in ('session_reminder','course_preparation_updated','course_question','course_answer',
 'course_resource_shared','course_quiz_published','course_attendance_updated','course_schedule_changed',
 'academy_course_enrolled','course_completion_issued','course_completion_revoked')"#,
    ),
    Projection::new(
        "mail_retry_recipient",
        r#"select p.email_enabled opted,
 coalesce(p.version=1,false) and exists(select from public.user_roles r where r.user_id=n.user_id
 and r.role in('owner','admin','management','lecturer','senior_lecturer','client')) implicit,
 f.reminders,f.events,f.job_updates,f.chat,
 exists(select from private.reader_installation i cross join private.oversight_transport t
 where i.installed_release=n.academy_release_commit and t.smtp_enabled and t.smtp_configured) release_current,
 case when n.academy_release_commit is null
 and current_setting('luminovia.retry_category',true) in ('chat','courses','events','reminders')
 then f.delivery_channels #> array['email',current_setting('luminovia.retry_category',true)] end email_choice,
 p.version::int preference_version
 from private.mail_retry_notice n join public.profiles u on u.id=n.user_id and u.active
 join auth.users a on a.id=u.id and a.email_confirmed_at is not null
 join private.delivery_preferences p on p.user_id=u.id left join private.notification_preferences f on f.user_id=u.id"#,
    ),
];
const SAVE: &str = "current_setting('request.path',true)='/rpc/save_mail_configuration' and exists(select from private.oversight_actor where mail and writable)";
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("mail_admin_","current_setting('request.path',true) in('/rpc/save_mail_configuration','/rpc/retry_course_mail_delivery') and exists(select from private.oversight_actor where mail and writable)",&[
 ("installation","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)")
 ])?;
    c.install("mail_retry_","current_setting('request.path',true)='/rpc/retry_course_mail_delivery' and exists(select from private.oversight_actor where mail and writable)",&[
 ("item","id,state,attempts,available_at,lease_token,lease_until,last_outcome,error_code,finished_at,academy_authorized_at","private.notification_email_outbox","id in(select outbox_id from private.mail_retry_notice)","select(id,state,attempts,error_code,finished_at),update(state,attempts,available_at,lease_token,lease_until,last_outcome,error_code,finished_at,academy_authorized_at)"),
 ("history","outbox_id,failed_at,actor_id,request_id,attempt_count,error_code","private.course_mail_delivery_retries","outbox_id in(select outbox_id from private.mail_retry_notice)","select(outbox_id,failed_at,actor_id,request_id)"),
 ("record","outbox_id,failed_at,actor_id,request_id,attempt_count,error_code","private.course_mail_delivery_retries","actor_id=auth.uid() and outbox_id in(select outbox_id from private.mail_retry_notice)","insert"),
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and action='mail.course_delivery_requeued' and resource_id in(select outbox_id from private.mail_retry_notice)","insert")
 ])
}

// Opt in separately from the normal reader installation. The existing
// NOINHERIT command login can create a secret, never read or rewrite one.
// No other Vault capability may be unlocked by adding USAGE.
pub(super) fn writer(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 select (case when (not exists(
 select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and r.rolname not in('anon','authenticated','service_role','authenticator')
 and not(r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and pg_has_role(r.oid,'authenticated','SET')
 and not exists(select from pg_auth_members m where m.member=r.oid and
 (m.roleid<>'authenticated'::regrole or m.admin_option or m.inherit_option))
 and not exists(select from pg_proc p where p.pronamespace='vault'::regnamespace
 and p.oid<>'vault.create_secret(text,text,text,uuid)'::regprocedure
 and has_function_privilege(r.oid,p.oid,'EXECUTE'))
 and not exists(select from pg_class c where c.relnamespace='vault'::regnamespace
 and c.relkind in ('r','v','m','p') and (has_any_column_privilege(r.oid,c.oid,'SELECT,INSERT,UPDATE,REFERENCES')
 or has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE,TRIGGER')))
 and not has_schema_privilege(r.oid,'vault','CREATE'))) then '' else '{login}' end)::regrole;
 grant usage on schema vault to "{login}";
 grant execute on function vault.create_secret(text,text,text,uuid) to "{login}";"#
    )?;
    let mut c = Commands::new(out, Some(login));
    c.install("mail_save_",SAVE,&[
 ("settings","version,smtp_enabled,smtp_host,smtp_port,smtp_security,smtp_sender_email,smtp_sender_name,imap_enabled,imap_host,imap_port,imap_security,updated_by,updated_at","private.mail_transport_settings","singleton","select,update"),
 ("audit","actor_id,settings_version,action,details","private.mail_configuration_audit","actor_id=auth.uid() and action='saved'","insert"),
 ("smtp","version,smtp_secret_id","private.mail_transport_settings","singleton and (smtp_secret_id is not distinct from (select prior.smtp_secret_id from private.mail_transport_settings prior where prior.singleton) or smtp_secret_id in(select id from vault.secrets where xmin=pg_current_xact_id()::xid and description='Luminovia SMTP transport credentials'))","select(version),update(smtp_secret_id)"),
 ("imap","version,imap_secret_id","private.mail_transport_settings","singleton and (select edition='internal' from private.oversight_actor) and (imap_secret_id is not distinct from (select prior.imap_secret_id from private.mail_transport_settings prior where prior.singleton) or imap_secret_id in(select id from vault.secrets where xmin=pg_current_xact_id()::xid and description='Luminovia IMAP transport credentials'))","select(version),update(imap_secret_id)"),
 ("old_smtp","id","vault.secrets","id=(select smtp_secret_id from private.mail_transport_settings where singleton) and description='Luminovia SMTP transport credentials'","delete"),
 ("old_imap","id","vault.secrets","(select edition='internal' from private.oversight_actor) and id=(select imap_secret_id from private.mail_transport_settings where singleton) and description='Luminovia IMAP transport credentials'","delete")
 ])?;
    writeln!(out, "commit;")
}
