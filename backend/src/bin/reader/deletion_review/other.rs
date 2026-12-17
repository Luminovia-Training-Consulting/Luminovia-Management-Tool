//! Offline supplement for the isolated signed deletion reviewer. Neither
//! ordinary API logins nor workers receive these additional privileges.
pub(crate) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    super::validate(login)?;
    let check = super::reviewer_check(login);
    let other_actor = super::preview::other_actor(login).to_string(sea_query::PostgresQueryBuilder);
    let account_target =
        super::preview::account_target().to_string(sea_query::PostgresQueryBuilder);
    let account_audit = super::preview::account_audit().to_string(sea_query::PostgresQueryBuilder);
    let account_fence = super::preview::account_fence().to_string(sea_query::PostgresQueryBuilder);
    let document_target =
        super::preview::document_target().to_string(sea_query::PostgresQueryBuilder);
    writeln!(
        out,
        r#"
{check};
create or replace view private.deletion_other_actor with(security_barrier=true) as
 {other_actor};
revoke all on private.deletion_other_actor from public,anon,authenticated,service_role;
create or replace view private.deletion_account_target with(security_barrier=true) as
 {account_target};
create or replace view private.deletion_account_audit with(security_barrier=true) as
 {account_audit};
create or replace view private.deletion_account_fence with(security_barrier=true) as
 {account_fence} with local check option;
create or replace view private.deletion_document_target with(security_barrier=true) as
 {document_target};
revoke all on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target
 from public,anon,authenticated,service_role;
grant select on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target to "{login}";
grant update(active) on private.deletion_account_fence to "{login}";
grant insert(target_rank) on private.deletion_operations to "{login}";
select format('create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from public.audit_events where false','public.audit_events'::regclass::oid),
 format('revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role','public.audit_events'::regclass::oid),
 format('grant update on private.deletion_lock_%s to %I','public.audit_events'::regclass::oid,'{login}')
 \gexec

-- Account dependencies include private preferences, requests and credentials.
-- Only the reviewed key columns and row hashes cross this connection.
"#
    )?;
    super::digest::Family::Other.preview(out, login)
}
