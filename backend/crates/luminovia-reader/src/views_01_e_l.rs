//! Grouped read-projection modules (entry_worker, learning_hook).

pub(crate) mod entry_worker {
    //! Offline provisioning for the trusted Edge worker. The API reader, command
    //! login and end users cannot access any of these views.
    use std::io::{self, Write};
    pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
        if login.len() > 63
            || !login.starts_with(|c: char| c.is_ascii_lowercase())
            || !login
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || matches!(
                login,
                "anon"
                    | "postgres"
                    | "supabase_admin"
                    | "authenticated"
                    | "authenticator"
                    | "service_role"
            )
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid entry worker login",
            ));
        }
        writeln!(
            out,
            r#"create or replace view private.entry_worker_scope with (security_barrier=true) as
 select i.edition,current_setting('luminovia.entry_op',true) operation,
 nullif(current_setting('luminovia.entry_target',true),'')::uuid target,
 nullif(current_setting('luminovia.entry_hash',true),'') digest
 from private.installation_identity i
 left join private.installation_verified_licence l using(installation_id)
 left join private.academy_course_access a using(installation_id)
 where session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and i.singleton and i.installation_id=nullif(current_setting('luminovia.entry_installation',true),'')::uuid
 and (i.edition='internal' or (current_setting('luminovia.entry_op',true) in ('reserve_login_attempt','human_login_profile_active')
 and i.edition in ('customer-managed','customer-self-hosted') and a.release_commit=l.terms->>'release_commit'
 and statement_timestamp()>=l.starts_at and (statement_timestamp()<l.expires_at or statement_timestamp()<l.grace_until)));
 revoke all on private.entry_worker_scope from public,anon,authenticated,service_role;
 grant select on private.entry_worker_scope to service_role;
 create or replace view private.entry_worker_active with (security_barrier=true) as
 select p.active,u.email_confirmed_at is not null confirmed,nullif(u.email,'') is not null has_email
 from private.entry_worker_scope s join public.profiles p on p.id=s.target
 left join auth.users u on u.id=p.id where s.operation='human_login_profile_active';
 revoke all on private.entry_worker_active from public,anon,authenticated,service_role;
 grant select on private.entry_worker_active to service_role;"#
        )?;
        views(
            out,
            &[
                (
                    "budget",
                    "identifier_hash,window_start,attempts",
                    "private.login_attempt_budget",
                    "identifier_hash=(select digest from private.entry_worker_scope where operation='reserve_login_attempt')",
                    "select,insert,update(window_start,attempts)",
                ),
                (
                    "creation",
                    "id,actor_id,auth_user_id",
                    "private.account_creation_requests",
                    "id=(select target from private.entry_worker_scope where operation='_record_account_access_mail' and edition='internal') and status='created'",
                    "select",
                ),
                (
                    "activity",
                    "id,actor_id,action,resource_id,created_at",
                    "private.administration_activity",
                    "action in ('account.access_mail_requested','account.access_mail_failed') and exists(select from private.entry_worker_creation c where c.actor_id=administration_activity.actor_id and c.auth_user_id=administration_activity.resource_id)",
                    "insert",
                ),
            ],
        )?;
        writeln!(
            out,
            r"select to_regclass('private.website_enquiries') is not null as entry_website_relation \gset
\if :entry_website_relation"
        )?;
        views(
            out,
            &[
                (
                    "recent",
                    "received_at",
                    "private.website_enquiries",
                    "sender_hash=(select digest from private.entry_worker_scope where operation='receive_website_enquiry' and edition='internal')",
                    "select",
                ),
                (
                    "enquiry",
                    "id,sender_hash,submission_id,payload",
                    "private.website_enquiries",
                    "exists(select from private.entry_worker_scope s where s.operation='receive_website_enquiry' and s.edition='internal' and s.target=website_enquiries.submission_id and s.digest=website_enquiries.sender_hash)",
                    "select,insert(sender_hash,submission_id,payload)",
                ),
                (
                    "events",
                    "enquiry_id,action",
                    "private.website_enquiry_events",
                    "action='received' and enquiry_id in(select id from private.entry_worker_enquiry)",
                    "insert",
                ),
                (
                    "recipients",
                    "id",
                    "public.profiles",
                    "active and exists(select from private.entry_worker_scope where operation='receive_website_enquiry' and edition='internal') and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=profiles.id and r.permission='organisations.manage')",
                    "select",
                ),
                (
                    "notice",
                    "user_id,kind,resource_id",
                    "public.notifications",
                    "kind='website_enquiry' and user_id in(select id from private.entry_worker_recipients) and resource_id in(select id from private.entry_worker_enquiry)",
                    "insert",
                ),
            ],
        )?;
        crate::admin_activity::enquiry(out, login)?;
        writeln!(out, r"\endif")
    }
    type View = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    );
    fn views(out: &mut impl Write, definitions: &[View]) -> io::Result<()> {
        for (suffix, fields, table, restriction, permissions) in definitions {
            writeln!(
            out,
            "create or replace view private.entry_worker_{suffix} with (security_barrier=true) as
 select {fields} from {table} where {restriction} with local check option;
 revoke all on private.entry_worker_{suffix} from public,anon,authenticated,service_role;
 grant {permissions} on private.entry_worker_{suffix} to service_role;"
        )?;
        }
        Ok(())
    }
}

pub(crate) mod learning_hook {
    //! Refuse unknown LMS hooks before replacing a guard. PostgreSQL
    //! canonicalizes trigger definitions, so compare against probes on the same table.
    use crate::{trigger_catalogue::signature_hash, trigger_verification::role_check};
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin};

    pub(crate) struct LearningHook<'a> {
        pub table: &'static str,
        pub name: &'static str,
        pub routine: &'static str,
        pub definition: &'static str,
        pub privileged: bool,
        pub original: &'a str,
    }
    impl LearningHook<'_> {
        pub(crate) fn verify<const N: usize>(
            &self,
            login: &str,
            probes: [&'static str; N],
        ) -> String {
            let Self {
                table,
                name,
                routine,
                definition: digest,
                privileged,
                original,
            } = *self;
            let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("p", "oid")));
            let config = Expr::val(r#"{"search_path=\"\""}"#).cast_as("text[]");
            let check =
                crate::trigger_verification::verified_probe(table, name, routine, original, probes)
                    .join_as(
                        InnerJoin,
                        ("pg_catalog", "pg_proc"),
                        "p",
                        Expr::col(("p", "oid")).equals(("t", "tgfoid")),
                    )
                    .join_as(
                        InnerJoin,
                        ("pg_catalog", "pg_language"),
                        "l",
                        Expr::col(("l", "oid")).equals(("p", "prolang")),
                    )
                    .and_where(Expr::col(("l", "lanname")).eq("plpgsql"))
                    .and_where(Expr::col(("p", "prokind")).eq("f"))
                    .and_where(Expr::col(("p", "provolatile")).eq("v"))
                    .and_where(Expr::col(("p", "proparallel")).eq("u"))
                    .and_where(Expr::col(("p", "proretset")).not())
                    .and_where(Expr::col(("p", "proisstrict")).not())
                    .and_where(
                        Expr::col(("p", "prorettype")).eq(Expr::val("trigger").cast_as("regtype")),
                    )
                    .and_where(Expr::col(("p", "prosecdef")).eq(privileged))
                    .and_where(Expr::col(("p", "proconfig")).eq(config))
                    .and_where(signature_hash(source.into()).eq(digest))
                    .take();
            role_check(login, Expr::exists(check))
        }
    }
}
