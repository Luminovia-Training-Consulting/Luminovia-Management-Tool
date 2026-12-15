//! Personal, room-bound archives. Visibility always requires the original
//! message to remain accessible, including current retention and hiding.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "archives_room",
        r#"select r.id,r.kind,a.id as actor,i.installation_id,
 current_setting('request.path',true) as path,coalesce(r.retention_hours,d.hours) as hours,
 case when r.kind<>'dm' then r.title::text end title,
 (select m.display_name from private.messaging_members m
 where r.kind='dm' and m.room_id=r.id and not m.own and exists(select from private.messaging_contacts p where p.id=m.user_id)
 order by m.joined_at,m.user_id limit 1) peer_title,
 case when r.kind<>'dm' and nullif(r.title,'') is null then j.title end job_title
 from private.reader_identity a cross join private.installation_identity i cross join private.chat_retention_default d
 join public.chat_rooms r on r.id=nullif(current_setting('luminovia.archive_room',true),'')::uuid
 left join public.jobs j on j.id=r.job_id
 where i.singleton and i.edition='internal'
 and (current_setting('request.path',true) in ('/rpc/export_chat_history','/rpc/export_chat_archive','/rpc/import_chat_archive',
 '/rpc/list_chat_archives','/rpc/read_chat_archive','/rpc/delete_chat_archive')
 or (current_setting('request.path',true)='/rpc/import_chat_message_drafts' and a.operational
 and exists(select from private.reader_roles where role in ('owner','admin','management','client'))))
 and ((a.operational and exists(select from private.reader_task_rooms x where x.id=r.id))
 or (a.participant and r.kind='participant_course' and exists(select from private.reader_chat_peers p where p.room_id=r.id and p.user_id=a.id)))
 and (r.kind<>'participant_course' or not exists(select from public.course_runs run
 join private.course_chat_protection_settings s on s.organisation_id is null or s.organisation_id=run.organisation_id
 where run.id=r.course_run_id and s.enabled))"#,
    ),
    Projection::new(
        "archives_live",
        r#"select m.id,
 case when a.path in ('/rpc/export_chat_history','/rpc/export_chat_archive','/rpc/import_chat_archive') then m.body end as body,
 m.created_at,m.edited_at,m.document_id,p.display_name,
 not exists(select from private.deletion_operations op where (op.kind='message' and op.target_id=m.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id=m.sender_id)
 or (op.kind='chat_room' and op.target_id=m.room_id) or (op.kind='document' and op.target_id=m.document_id)))) as unfenced
 from private.archives_room a join public.messages m on m.room_id=a.id
 join public.profiles p on p.id=m.sender_id
 where m.deleted_at is null
 and a.hours=nullif(current_setting('luminovia.archive_hours',true),'')::int
 and m.created_at>nullif(current_setting('luminovia.archive_since',true),'')::timestamptz
 -- Absolute reader privilege ceiling even for a malformed application cutoff.
 and (a.hours<=0 or m.created_at>now()-make_interval(hours=>a.hours::int))
 and not exists(select from private.chat_hidden_messages h where h.message_id=m.id and h.user_id=a.actor)
 and a.path in ('/rpc/export_chat_history','/rpc/export_chat_archive','/rpc/import_chat_archive','/rpc/read_chat_archive','/rpc/list_chat_archives')"#,
    ),
    Projection::new(
        "archives_attachments",
        r#"select m.id,v.original_name,v.mime_type,v.size_bytes from private.archives_live m
 join private.filing_visible d on d.id=m.document_id and d.scope='room' and d.room_id=(select id from private.archives_room)
 join public.document_versions v on v.id=d.current_version_id and v.document_id=d.id and v.status='clean'
 where d.status='clean' and current_setting('request.path',true) in ('/rpc/export_chat_archive','/rpc/read_chat_archive')"#,
    ),
    Projection::new(
        "archives_reactions",
        r#"select r.message_id,r.emoji from private.archives_live m
 join public.message_reactions r on r.message_id=m.id and r.removed_at is null where current_setting('request.path',true)='/rpc/export_chat_archive'"#,
    ),
    Projection::new(
        "archives_replies",
        r#"select x.message_id,x.reply_to_id from private.archives_live m
 join private.chat_message_replies x on x.message_id=m.id join private.archives_live p on p.id=x.reply_to_id
 where current_setting('request.path',true)='/rpc/export_chat_archive'"#,
    ),
    Projection::new(
        "archives_owned",
        r#"select s.id,s.source,s.source_exported_at,s.imported_at,s.fingerprint,s.request_id
 from private.archives_room a join private.chat_archives s on s.owner_id=a.actor and s.room_id=a.id
 where a.path in ('/rpc/import_chat_archive','/rpc/read_chat_archive','/rpc/list_chat_archives')"#,
    ),
    Projection::new(
        "archives_quota",
        r#"select s.byte_count,s.room_id=a.id as same_room,s.request_id from private.archives_room a
 join private.chat_archives s on s.owner_id=a.actor where a.path='/rpc/import_chat_archive'"#,
    ),
    Projection::new(
        "archives_entries",
        r#"select e.archive_id,e.message_id,e.position,
 case when current_setting('request.path',true)='/rpc/read_chat_archive' then e.ciphertext end as ciphertext
 from private.archives_owned s join private.chat_archive_messages e on e.archive_id=s.id
 join private.archives_live m on m.id=e.message_id"#,
    ),
    Projection::new(
        "archives_versions",
        r#"select version from private.chat_encryption_keys where exists(select from private.archives_room where path='/rpc/import_chat_archive')"#,
    ),
    Projection::new(
        "archives_draft_receipts",
        r#"select d.request_id,d.request_fingerprint from private.archives_room a
 join private.chat_message_draft_imports d on d.actor_id=a.actor where a.path='/rpc/import_chat_message_drafts'"#,
    ),
    Projection::new(
        "archives_client_ids",
        r#"select m.client_id from private.archives_room a join public.messages m on m.sender_id=a.actor
 where a.path='/rpc/import_chat_message_drafts' and m.client_id is not null"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("archives_lock_","exists(select from private.archives_room where path in ('/rpc/import_chat_archive','/rpc/import_chat_message_drafts'))",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("role","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("room","id","public.chat_rooms","id=(select id from private.archives_room)","select,update(id)"),
 ("member","room_id,user_id","public.chat_members","room_id=(select id from private.archives_room) and user_id=auth.uid() and removed_at is null","select,update(user_id)"),
 ("message","id","public.messages","id in(select id from private.archives_live where unfenced)","select,update(id)")
 ])?;
    c.install("archives_write_","exists(select from private.archives_room where path='/rpc/import_chat_archive')",&[
 ("archive","id,owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at","private.chat_archives",
 "owner_id=auth.uid() and room_id=(select id from private.archives_room)","select,insert(owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at)"),
 ("entry","archive_id,position,message_id,ciphertext","private.chat_archive_messages",
 "archive_id in(select id from private.archives_owned) and message_id in(select id from private.archives_live where unfenced)","insert")
 ])?;
    c.install(
        "archives_write_",
        "exists(select from private.archives_room where path='/rpc/import_chat_message_drafts')",
        &[(
            "draft",
            "actor_id,request_id,first_message_id,request_fingerprint",
            "private.chat_message_draft_imports",
            "actor_id=auth.uid()",
            "insert",
        )],
    )?;
    c.install(
        "archives_write_",
        "exists(select from private.archives_room where path='/rpc/delete_chat_archive')",
        &[(
            "remove",
            "id",
            "private.chat_archives",
            "owner_id=auth.uid() and room_id=(select id from private.archives_room)",
            "select,delete",
        )],
    )?;
    c.install("archives_write_","exists(select from private.archives_room)",&[
 ("audit","actor_id,action,resource_id,details","public.audit_events",
 "actor_id=auth.uid() and ((action='chat.archive.imported' and current_setting('request.path',true)='/rpc/import_chat_archive') or (action='chat.archive.removed' and current_setting('request.path',true)='/rpc/delete_chat_archive'))","insert")
 ])
}
