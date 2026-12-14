//! Only message-derived tasks require these joins. No message bodies,
//! conversation lists or peer identities are granted to the service.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_chat_runs",
        r#"select r.id,r.organisation_id from public.course_runs r
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join private.company_premium_settings p on p.organisation_id=o.id and p.enabled and p.activation
 cross join private.installation_identity i left join private.platform_lms_settings s using(singleton)
 where r.archived_at is null and (i.edition<>'internal' or s.enabled)"#,
    ),
    Projection::new(
        "reader_chat_teachers",
        r#"select r.id,c.lecturer_id as user_id from private.reader_chat_runs r
 join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 where exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id and b.lecturer_id=p.id and b.blocked)"#,
    ),
    Projection::new(
        "reader_chat_peers",
        r#"select room.id as room_id,m.user_id from public.chat_rooms room
 join public.chat_members m on m.room_id=room.id and m.removed_at is null
 join public.profiles p on p.id=m.user_id and p.active
 join private.reader_chat_runs r on r.id=room.course_run_id
 where room.kind='participant_course' and (
 exists(select from private.reader_chat_teachers t where t.id=r.id and t.user_id=p.id)
 or (exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships c where c.organisation_id=r.organisation_id
 and c.user_id=p.id and c.status='active')
 and exists(select from public.course_enrolments e where e.course_run_id=r.id and e.user_id=p.id and e.status in ('enrolled','completed'))))"#,
    ),
    Projection::new(
        "reader_chat_history",
        r#"select c.lecturer_id,m.user_id as client_id
 from public.job_claims c join public.jobs j on j.id=c.job_id
 left join public.course_runs r on r.id=j.course_run_id
 left join private.client_course_requests q on q.job_id=j.id
 left join private.job_commission_offers o on o.job_id=j.id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 join public.organisations org on org.id=coalesce(r.organisation_id,q.organisation_id,o.organisation_id,l.organisation_id)
 and org.archived_at is null
 join public.client_organisation_memberships m on m.organisation_id=org.id and m.removed_at is null
 join public.profiles client on client.id=m.user_id and client.active
 join public.profiles teacher on teacher.id=c.lecturer_id and teacher.active
 where c.status in ('confirmed','cancelled') and (auth.uid()=m.user_id or auth.uid()=c.lecturer_id)
 and (r.organisation_id is null or r.organisation_id=org.id)
 and (q.organisation_id is null or q.organisation_id=org.id)
 and (o.organisation_id is null or o.organisation_id=org.id)
 and (l.organisation_id is null or l.organisation_id=org.id)
 and exists(select from public.user_roles where user_id=m.user_id and role='client')
 and exists(select from public.user_roles where user_id=c.lecturer_id and role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "reader_chat_contacts",
        r#"select m.room_id from public.chat_members m join public.profiles p on p.id=m.user_id and p.active
 where m.user_id<>auth.uid() and m.removed_at is null and
 case when exists(select from private.reader_roles where role='client') then
    not exists(select from public.user_roles where user_id=m.user_id and role='client')
    and exists(select from private.reader_chat_history h where h.client_id=auth.uid() and h.lecturer_id=m.user_id)
 when exists(select from public.user_roles where user_id=m.user_id and role='client') then
    exists(select from private.reader_chat_history h where h.client_id=m.user_id and h.lecturer_id=auth.uid())
 else (exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer'))
    and exists(select from public.user_roles where user_id=m.user_id and role in ('admin','owner','management','senior_lecturer','lecturer')))
    or exists(select from private.reader_chat_peers a join private.reader_chat_peers b using(room_id)
       where a.user_id=auth.uid() and b.user_id=m.user_id)
 end"#,
    ),
    Projection::new(
        "reader_task_rooms",
        r#"select r.id from public.chat_rooms r join public.chat_members m on m.room_id=r.id
 where m.user_id=(select auth.uid()) and m.removed_at is null and (select operational from private.reader_identity)
 and case when r.kind='participant_course' then exists(select from private.reader_chat_runs c where c.id=r.course_run_id
    and (exists(select from private.reader_grants where permission='courses.manage')
    or exists(select from private.reader_lms_clients x where x.organisation_id=c.organisation_id)
    or exists(select from private.reader_chat_teachers t where t.id=c.id and t.user_id=m.user_id)))
 else r.job_id is null or exists(select from private.reader_grants where permission='jobs.manage')
    or exists(select from private.reader_unblocked_jobs j where j.id=r.job_id) end
 and (r.kind<>'general' or exists(select from private.reader_roles where role in ('owner','admin','lecturer','senior_lecturer')))
 and (r.kind not in ('topic','lecturer_course') or exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer')))
 and (r.kind<>'dm' or exists(select from private.reader_chat_contacts dm where dm.room_id=r.id))"#,
    ),
];

// Secrets are available only on a separate read-only connection. No login
// serving an authenticated transaction is granted access to this view.
pub(super) fn keys(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 do $keyrole$
 begin
 if not exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls or r.rolinherit)
 and not exists(select from pg_auth_members m where r.oid in(m.member,m.roleid))
 and not has_table_privilege(r.oid,'vault.decrypted_secrets','SELECT'))
 then raise exception 'Separate restricted content login required';end if;
 end;$keyrole$;
 drop view if exists private.chat_backend_keys;
 create view private.chat_backend_keys with (security_barrier=true) as
 select k.version,k.active,v.decrypted_secret::jsonb->>'encryption_key' encryption,
 v.decrypted_secret::jsonb->>'authentication_key' authentication,
 v.decrypted_secret::jsonb->>'request_hmac_key' retry
 from private.chat_encryption_keys k join vault.decrypted_secrets v on v.id=k.secret_id
 where current_user=session_user and session_user='{login}';
 revoke all on private.chat_backend_keys from public,anon,authenticated,service_role;
 grant usage on schema private to "{login}";
 grant select on private.chat_backend_keys to "{login}";
 commit;"#
    )
}
pub(super) const SEARCH: &[Projection] = &[Projection::new(
    "chat_search_rows",
    r#"select m.id,m.room_id,m.body,m.created_at,room.course_run_id,a.operational
 from private.reader_identity a join public.chat_members cm on cm.user_id=a.id and cm.removed_at is null
 join public.chat_rooms room on room.id=cm.room_id join public.messages m on m.room_id=room.id
 where current_setting('request.path',true)='/rpc/unified_search'
 and exists(select from private.reader_installation where edition='internal')
 and ((a.operational and exists(select from private.reader_task_rooms scope where scope.id=m.room_id))
 or (a.participant and room.kind='participant_course' and exists(select from private.reader_chat_peers p where p.room_id=m.room_id and p.user_id=a.id)))
 and m.deleted_at is null and not exists(select from private.chat_hidden_messages h where h.message_id=m.id and h.user_id=a.id)"#,
)];
