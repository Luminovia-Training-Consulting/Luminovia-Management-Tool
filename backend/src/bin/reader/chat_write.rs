//! Dedicated chat writer scopes. The online handler receives ciphertext for
//! one requested message, never conversation bodies selected by another actor.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "chat_write_room_scope",
        r#"with requested as (
 select a.id actor_id,op.path,
 nullif(current_setting('luminovia.chat_write_request',true),'')::uuid request_id,
 nullif(current_setting('luminovia.chat_write_message',true),'')::uuid message_id,
 nullif(current_setting('luminovia.chat_write_parent',true),'')::uuid parent_id,
 nullif(current_setting('luminovia.chat_write_document',true),'')::uuid document_id,
 coalesce(nullif(current_setting('luminovia.chat_write_mentions',true),'')::uuid[],'{}'::uuid[]) targets,
 case when op.path in ('/rpc/edit_message','/rpc/edit_message_with_mentions','/rpc/delete_message') then m.room_id
      else nullif(current_setting('luminovia.chat_write_room',true),'')::uuid end room_id
 from private.reader_identity a
 cross join lateral (select current_setting('request.path',true) path) op
 left join public.messages m on op.path in ('/rpc/edit_message','/rpc/edit_message_with_mentions','/rpc/delete_message')
 and m.id=nullif(current_setting('luminovia.chat_write_message',true),'')::uuid
 where a.operational or a.participant
 )
 select a.*,r.kind,r.owner_id,c.organisation_id,
 exists(select from private.reader_grants where permission='chat.moderate') moderator
 from requested a join public.chat_rooms r on r.id=a.room_id
 left join public.course_runs c on r.kind='participant_course' and c.id=r.course_run_id
 where ((a.path in ('/rpc/send_message','/rpc/edit_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply','/rpc/edit_message_with_mentions','/rpc/delete_message')
    or (a.path='/rpc/import_chat_message_drafts' and r.kind<>'participant_course'))
    and exists(select from private.reader_chat_scope s where s.id=r.id))
 or (a.path in ('/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts')
     and exists(select from private.course_chat_write_scope s where s.room_id=r.id))"#,
    ),
    Projection::new(
        "chat_write_qualifying_members",
        r#"select m.user_id,m.muted,(m.user_id=any(s.targets)) targeted,
 (s.kind not in ('general','topic','lecturer_course')
  or (s.kind='general' and exists(select from public.user_roles u where u.user_id=m.user_id
      and u.role in ('owner','admin','lecturer','senior_lecturer')))
  or (s.kind in ('topic','lecturer_course') and exists(select from public.user_roles u where u.user_id=m.user_id
      and u.role in ('owner','admin','management','lecturer','senior_lecturer')))) mentionable
 from private.chat_write_room_scope s join public.chat_members m on m.room_id=s.room_id and m.removed_at is null
 join public.profiles p on p.id=m.user_id and p.active where m.user_id<>s.actor_id"#,
    ),
    Projection::new(
        "chat_write_mention_facts",
        r#"select m.user_id is not null eligible from private.chat_write_room_scope s
 left join private.chat_write_qualifying_members m on m.targeted and m.mentionable
 where s.path in
 ('/rpc/send_message_with_mentions','/rpc/send_chat_reply','/rpc/edit_message_with_mentions')"#,
    ),
    Projection::new(
        "chat_write_notification_targets",
        r#"select m.user_id,m.muted,m.targeted and m.mentionable explicit_mention
 from private.chat_write_qualifying_members m"#,
    ),
    Projection::new(
        "chat_write_message_receipt",
        r#"select m.id,m.room_id,m.request_hash,m.content_version
 from private.chat_write_room_scope s join public.messages m on m.sender_id=s.actor_id and m.client_id=s.request_id
 where s.path in ('/rpc/send_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply','/rpc/send_course_chat_message',
 '/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts')"#,
    ),
    Projection::new(
        "chat_write_authored_message",
        r#"select m.id,m.content_version from private.chat_write_room_scope s join public.messages m
 on m.id=s.message_id and m.room_id=s.room_id and m.sender_id=s.actor_id and m.deleted_at is null
 where s.path<>'/rpc/delete_message'"#,
    ),
    Projection::new(
        "chat_write_send_times",
        r#"select m.created_at,
 exists(select from private.course_chat_protection_settings p
    where p.enabled and s.organisation_id is not null and (p.organisation_id is null or p.organisation_id=s.organisation_id)) protected,
 run.id is not null same_company
 from private.chat_write_room_scope s
 left join lateral (select msg.created_at,msg.room_id from public.messages msg
 where msg.sender_id=s.actor_id order by msg.created_at desc limit 30) m on true
 left join public.chat_rooms r on r.id=m.room_id and r.kind='participant_course'
 left join public.course_runs run on run.id=r.course_run_id and run.organisation_id=s.organisation_id
 where s.path in ('/rpc/send_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply',
 '/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts')"#,
    ),
    Projection::new(
        "chat_write_edit_times",
        r#"select r.created_at from private.chat_write_room_scope s
 left join lateral (select req.created_at from private.chat_mention_requests req
 where req.actor_id=s.actor_id order by req.created_at desc limit 30) r on true
 where s.path='/rpc/edit_message_with_mentions'
 union all
 select r.created_at from private.chat_write_room_scope s
 left join lateral (select rev.created_at from public.chat_message_revisions rev
 where rev.actor_id=s.actor_id and rev.action='edited' order by rev.created_at desc limit 30) r on true
 where s.path='/rpc/edit_message'"#,
    ),
    Projection::new(
        "chat_write_attached_document",
        r#"select d.id from private.chat_write_room_scope s
 join public.documents d on d.id=s.document_id and d.owner_id=s.actor_id
   and d.scope='room' and d.room_id=s.room_id and d.status='clean' and d.deleted_at is null
 join public.document_versions v on v.id=d.current_version_id and v.document_id=d.id and v.status='clean'
 where s.path in ('/rpc/send_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply','/rpc/send_course_chat_attachment')
 and not exists(select from private.learning_file_fences f where f.id=d.id)"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl io::Write>) -> io::Result<()> {
    c.install(
       "chat_write_lock_",
       "exists(select from private.chat_write_room_scope)",
       &[
          ("profiles","id","public.profiles","id=auth.uid() or id in(select user_id from private.chat_write_qualifying_members where targeted)","select,update(id)"),
          ("roles","user_id,role","public.user_roles",
           "user_id=auth.uid() or user_id in(select user_id from private.chat_write_qualifying_members where targeted)","select,update(role)"),
          ("room","id","public.chat_rooms","id in(select room_id from private.chat_write_room_scope)","select,update(id)"),
          ("members","room_id,user_id,removed_at","public.chat_members",
           "room_id in(select room_id from private.chat_write_room_scope)
            and (user_id=auth.uid() or user_id in(select user_id from private.chat_write_qualifying_members where targeted))",
           "select,update(user_id)"),
          ("parent","id","public.messages",
           "deleted_at is null and exists(select from private.chat_write_room_scope s where s.path='/rpc/send_chat_reply'
             and messages.id=s.parent_id and messages.room_id=s.room_id
             and not exists(select from private.chat_hidden_messages h where h.user_id=s.actor_id and h.message_id=messages.id))",
           "select,update(id)"),
       ],
    )?;
    c.install(
       "chat_write_",
       "exists(select from private.chat_write_room_scope where path in ('/rpc/send_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply',
        '/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts'))",
       &[
          ("send_row","id,room_id,sender_id,client_id,request_hash,body,document_id","public.messages",
           "(id,room_id,sender_id,client_id) in(select message_id,room_id,actor_id,request_id from private.chat_write_room_scope)
            and body ~ '^chat-v[1-9][0-9]*:[0-9a-f]+:[0-9a-f]{64}$' and request_hash ~ '^chat-hmac-v[1-9][0-9]*:[0-9a-f]{64}$'
            and (document_id is null or document_id in(select id from private.chat_write_attached_document))","insert"),
       ],
    )?;
    c.install(
       "chat_write_",
       "exists(select from private.chat_write_room_scope)",
       &[
          ("edit_row","id,room_id,sender_id,body,edited_at,content_version,document_id,deleted_at,created_at","public.messages",
           "(id,room_id,sender_id) in(select message_id,room_id,actor_id from private.chat_write_room_scope where path in ('/rpc/edit_message','/rpc/edit_message_with_mentions'))",
           "select,update(body,edited_at,content_version)"),
          ("delete_row","id,room_id,body,document_id,deleted_at,content_version","public.messages",
           "exists(select from private.chat_write_room_scope s where s.path='/rpc/delete_message' and messages.id=s.message_id
             and messages.room_id=s.room_id and (messages.sender_id=s.actor_id or (s.kind<>'dm' and (s.owner_id=s.actor_id or s.moderator))))",
           "select,update(body,document_id,deleted_at,content_version)"),
          ("deleted_reactions","message_id,removed_at","public.message_reactions",
           "message_id in(select id from private.chat_write_delete_row where deleted_at is not null)","select,update(removed_at)"),
          ("revisions","id,message_id,actor_id,action,previous_body","public.chat_message_revisions",
           "actor_id=auth.uid() and previous_body ~ '^chat-v[1-9][0-9]*:[0-9a-f]+:[0-9a-f]{64}$' and (
             (action='edited' and message_id in(select id from private.chat_write_edit_row where deleted_at is null))
             or (action='deleted' and message_id in(select id from private.chat_write_delete_row where deleted_at is null)))","insert"),
          ("notices","user_id,kind,resource_id,read_at,created_at,id","public.notifications",
           "kind='chat_message' and resource_id in(select id from private.chat_write_authored_message)
            and user_id in(select user_id from private.chat_write_notification_targets where not muted or explicit_mention)",
           "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
          ("mention_versions","message_id,version,user_id","private.chat_mention_versions",
           "message_id in(select id from private.chat_write_authored_message)
            and user_id in(select user_id from private.chat_write_qualifying_members where targeted and mentionable)",
           "select,insert"),
          ("mention_receipt","actor_id,request_id,payload,result","private.chat_mention_requests",
           "(actor_id,request_id) in(select actor_id,request_id from private.chat_write_room_scope where path in
             ('/rpc/send_message_with_mentions','/rpc/send_chat_reply','/rpc/edit_message_with_mentions'))",
           "select,insert(actor_id,request_id,payload,result)"),
          ("reply_receipt","actor_id,request_id,payload,reply_id","private.chat_reply_requests",
           "(actor_id,request_id) in(select actor_id,request_id from private.chat_write_room_scope where path='/rpc/send_chat_reply')",
           "select,insert(actor_id,request_id,payload,reply_id)"),
          ("reply_links","message_id,reply_to_id","private.chat_message_replies",
           "message_id in(select id from private.chat_write_authored_message)
            and reply_to_id in(select id from private.chat_write_lock_parent)","insert"),
       ],
    )
}

// Only the already encrypted Rust writes bypass these hooks. Content history,
// moderation, deletion fences and older writer connections keep their triggers.
pub(super) fn hooks(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (table, event, name, func) in [
        (
            "public.messages",
            "BEFORE INSERT OR UPDATE OF body, room_id, deleted_at",
            "protect_chat_message_body",
            "protect_chat_message_body",
        ),
        (
            "public.chat_message_revisions",
            "BEFORE INSERT OR UPDATE OF previous_body, message_id",
            "protect_chat_revision_body",
            "protect_chat_revision_body",
        ),
    ] {
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust chat ciphertext v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.chat_write',true) is distinct from 'rust-v1'
       or coalesce(current_setting('request.path',true),'') not in ('/rpc/send_message','/rpc/edit_message','/rpc/send_message_with_mentions',
        '/rpc/send_chat_reply','/rpc/edit_message_with_mentions','/rpc/delete_message',
        '/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts'))
 execute function private.{func}();
comment on trigger {name} on {table} is 'Luminovia Rust chat ciphertext v1';"#
        )?;
    }
    Ok(())
}
