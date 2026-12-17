//! Additional deletion preview/confirmation views for the isolated reviewer.
//! No grants to the ordinary API login, and no new grants on source tables.
use super::super::{access, audience, chat};
use std::io::{self, Write};

pub(crate) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    super::validate(login)?;
    writeln!(
        out,
        r#"
select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and has_table_privilege(r.oid,'private.deletion_plans','SELECT')) then '{login}' else '' end)::regrole;
create or replace view private.deletion_review_actor with(security_barrier=true) as
 select p.id,nullif(current_setting('luminovia.review_id',true),'')::uuid target,
 current_setting('luminovia.review_kind',true) kind,
 exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=p.id and u.role in ('admin','owner') and r.permission='users.manage') as admin
 from public.profiles p where p.active and p.id=auth.uid() and session_user='{login}'::name and current_user=session_user
 and current_setting('request.path',true) in ('/rpc/deletion_preview','/rpc/deletion_confirm')
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('admin','owner','management','lecturer','senior_lecturer','client'))
 and exists(select from private.installation_identity where singleton and edition='internal');
revoke all on private.deletion_review_actor from public,anon,authenticated,service_role;

create or replace view private.deletion_block_label with(security_barrier=true) as
 select b.title::text from public.building_blocks b join private.deletion_review_actor a on a.target=b.id
 where a.admin and a.kind='building_block';
revoke all on private.deletion_block_label from public,anon,authenticated,service_role;
grant select on private.deletion_block_label to "{login}";
"#
    )?;
    // Mirror internal room visibility with the same joins as the reader.
    // The original reader's session_user gate stays untouched. Only the
    // requested room and two ownership flags are exposed on this connection.
    writeln!(
        out,
        r#"create or replace view private.deletion_visible_room with(security_barrier=true) as
 with dashboard_reader as (select true as authorized from private.deletion_review_actor),
 reader_identity as (select id,true as operational from private.deletion_review_actor)"#
    )?;
    for v in access::MEMBERSHIPS
        .iter()
        .chain(audience::PROJECTIONS)
        .chain(chat::PROJECTIONS)
    {
        if matches!(
            v.name,
            "reader_roles"
                | "reader_grants"
                | "dashboard_memberships"
                | "reader_lms_clients"
                | "reader_company_blocks"
                | "reader_blocked_jobs"
                | "reader_unblocked_jobs"
                | "reader_chat_runs"
                | "reader_chat_teachers"
                | "reader_chat_peers"
                | "reader_chat_history"
                | "reader_chat_contacts"
                | "reader_task_rooms"
        ) {
            let rows = v
                .rows()
                .replace("private.reader_", "reader_")
                .replace("private.dashboard_", "dashboard_");
            writeln!(out, ", {} as ({rows})", v.name)?;
        }
    }
    writeln!(
        out,
        r#"
 select r.id,r.kind,r.owner_id is not distinct from a.id owned,m.sender_id is not distinct from a.id authored
 from private.deletion_review_actor a left join public.messages m on a.kind='message' and m.id=a.target
 join public.chat_rooms r on r.id=case when a.kind='chat_room' then a.target else m.room_id end
 join reader_task_rooms s on s.id=r.id where a.kind in ('chat_room','message');
revoke all on private.deletion_visible_room from public,anon,authenticated,service_role;
grant select on private.deletion_visible_room to "{login}";"#
    )?;
    for (schema, name, fields) in [
        (
            "public",
            "wiki_pages",
            "x.id,x.current_version,x.published_version",
        ),
        ("public", "wiki_revisions", "x.id,x.page_id,x.version"),
        ("public", "forum_threads", "x.id,x.accepted_post_id"),
        ("public", "forum_posts", "x.id,x.thread_id"),
        ("public", "forum_subscriptions", "x.thread_id"),
        ("public", "forum_reports", "x.id,x.post_id"),
        ("public", "forum_post_revisions", "x.id,x.post_id"),
        ("private", "saved_job_views", "x.id"),
    ] {
        let gate = if name == "saved_job_views" {
            "a.kind='saved_job_view' and x.id=a.target and x.user_id=a.id"
        } else if name.starts_with("wiki_") {
            "a.admin and a.kind='wiki_page'"
        } else {
            "a.admin and a.kind in ('forum_thread','forum_post')"
        };
        writeln!(
            out,
            r#"
create or replace view private.deletion_keys_{name} with(security_barrier=true) as
 select {fields},md5(to_jsonb(x)::text) review_hash from {schema}.{name} x
 where exists(select from private.deletion_review_actor a where {gate});
revoke all on private.deletion_keys_{name} from public,anon,authenticated,service_role;
grant select on private.deletion_keys_{name} to "{login}";"#
        )?;
    }
    // Same non-updatable relation-lock gates used by the base installer.
    writeln!(
        out,
        r#"
with roots as (select unnest(array['public.forum_threads','public.forum_posts','public.forum_subscriptions',
 'public.forum_reports','public.forum_post_revisions','public.wiki_pages','public.wiki_revisions','private.saved_job_views']::regclass[])::oid id),
 targets as (select id from roots union select k.conrelid from pg_constraint k join roots r on r.id=k.confrelid
 where k.contype='f' and k.connamespace in ('public'::regnamespace,'private'::regnamespace))
select format('create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false',id,id::regclass),
 format('revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role',id),
 format('grant update on private.deletion_lock_%s to %I',id,'{login}')
 from targets order by id
 \gexec"#
    )
}
