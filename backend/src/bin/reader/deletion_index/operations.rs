//! Recheck each operation independently of the resource list. Once
//! applied, a removed room or company course may no longer be queryable.
//! Neither selectors nor authorization context leave this view.
pub(super) const ROWS: &str = r#"select o.id,o.status,o.kind,o.target_id,o.created_at
 from private.deletion_operations o cross join private.deletion_index_actor a
 where ((a.route='/rpc/deletion_operations' and o.status<>'completed')
     or (a.route='/rpc/deletion_status' and o.id=nullif(current_setting('luminovia.deletion_status_id',true),'')::uuid))
 and o.actor_id is not null and o.target_id is not null
 and (o.kind not in ('job','course_run') or a.finance or
     (jsonb_typeof(o.scope)='array' and not exists(
      select from jsonb_array_elements(o.scope) e where e->>'table'='public.invoices')))
 and (o.authority<>'company' or o.applied or o.kind not in ('course_run','course_template')
      or exists(select from private.reader_deletion_courses d
       where d.id=o.target_id and d.kind=o.kind and d.organisation_id=o.organisation_id))
 and (o.kind<>'account' or (o.authority='admin' and a.roles and o.target_id<>a.id and
      (a.authority_rank>o.target_rank or (a.authority_rank=3 and o.target_rank=3))))
 and case
  when o.actor_id<>a.id then o.authority in ('admin','company') and a.manager
  when o.authority='admin' then a.manager or o.kind='account'
  when o.authority='owner' then true
  when o.authority='company' then
      o.kind in ('job','course_run','course_template')
      and o.organisation_id in(select organisation_id from private.dashboard_memberships)
      and (o.applied or o.kind<>'job' or not exists(select from public.jobs j where j.id=o.target_id)
       or exists(select from private.reader_job_owners w where w.job_id=o.target_id and w.organisation_id=o.organisation_id))
  when o.authority='scoped' then
    jsonb_typeof(o.authorization_context)='object'
    and (o.authorization_context->>'permission' is null or exists(select from private.reader_grants g
         where g.permission=o.authorization_context->>'permission'))
    and (o.authorization_context->>'read_contracts' is distinct from 'true' or a.read_contracts)
    and (o.authorization_context->>'room_id' is null or (o.kind='chat_room' and o.applied)
       or exists(select from public.chat_members m where m.user_id=a.id and m.removed_at is null
          and m.room_id::text=o.authorization_context->>'room_id'))
    and (o.authorization_context->>'room_kind' is distinct from 'general'
       or exists(select from private.reader_roles where role in ('owner','admin','lecturer','senior_lecturer')))
    and (coalesce(o.authorization_context->>'room_kind','') not in ('topic','lecturer_course')
       or exists(select from private.reader_roles where role in ('owner','admin','management','lecturer','senior_lecturer')))
    and case o.kind
      when 'organisation_contact' then a.companies
      when 'course_run' then a.courses
      when 'contract' then a.contracts
      when 'invoice' then a.finance
      when 'payment' then a.finance
      when 'chat_room' then o.authorization_context->>'room_id'=o.target_id::text
       and (o.applied or (o.authorization_context->>'requires_owner'='false' and a.courses)
         or exists(select from public.chat_rooms r where r.id=o.target_id and r.owner_id=a.id))
      when 'message' then o.authorization_context->>'room_id' is not null
       and (o.authorization_context->>'is_author'='true' or exists(select from public.chat_rooms r
            where r.id::text=o.authorization_context->>'room_id' and r.kind<>'dm' and (r.owner_id=a.id or a.moderate)))
      else false end
  else false end"#;
