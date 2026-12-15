//! Every ciphertext is tied to a visible message and its real room. A
//! hidden or deleted reply parent contributes no identifier or body.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "history_room",
        r#"select r.id,r.kind,
 coalesce(r.owner_id=auth.uid(),false) owned,
 exists(select from private.reader_grants where permission='chat.moderate') moderator
 from private.reader_chat_scope s join public.chat_rooms r on r.id=s.id
 where s.id=nullif(current_setting('luminovia.history_room',true),'')::uuid
 and current_setting('request.path',true) in ('/rpc/chat_history_context','/rpc/chat_history_page',
 '/rpc/chat_messages','/rpc/chat_messages_with_mentions','/rpc/chat_reply_previews','/rpc/chat_topic_pinned_messages')"#,
    ),
    Projection::new(
        "history_messages",
        r#"select m.id,m.room_id,m.sender_id,p.display_name sender_name,
 case when m.deleted_at is null then m.body end ciphertext,m.document_id,m.created_at,m.edited_at,m.deleted_at,m.content_version
 from private.history_room r join public.messages m on m.room_id=r.id join public.profiles p on p.id=m.sender_id
 where not exists(select from private.chat_hidden_messages h where h.user_id=auth.uid() and h.message_id=m.id)"#,
    ),
    Projection::new(
        "history_reaction_facts",
        r#"select m.id,x.emoji,x.user_id=auth.uid() mine
 from private.history_messages m join public.message_reactions x on x.message_id=m.id and x.removed_at is null"#,
    ),
    Projection::new(
        "history_mentions",
        r#"select m.id,v.user_id,p.display_name
 from private.history_messages m join private.chat_mention_versions v on v.message_id=m.id and v.version=m.content_version
 join private.messaging_members p on p.room_id=m.room_id and p.user_id=v.user_id and p.active
 join private.history_room r on r.id=m.room_id
 where m.deleted_at is null and (r.kind not in ('general','topic','lecturer_course')
 or p.general_staff or (r.kind in ('topic','lecturer_course') and p.management))"#,
    ),
    Projection::new(
        "history_parents",
        r#"select child.id child_id,parent.id,parent.room_id,parent.sender_name,parent.ciphertext
 from private.history_messages child join private.chat_message_replies e on e.message_id=child.id
 left join private.history_messages parent on parent.id=e.reply_to_id and parent.room_id=child.room_id and parent.deleted_at is null
 where child.deleted_at is null and current_setting('request.path',true) in ('/rpc/chat_reply_previews','/rpc/chat_history_context','/rpc/chat_history_page')"#,
    ),
    Projection::new(
        "history_topic_pins",
        r#"select m.id,m.room_id,m.sender_name,m.ciphertext,m.created_at,p.pinned_at
 from private.history_room r join private.history_messages m on m.room_id=r.id
 join private.chat_topic_message_pins p on p.message_id=m.id
 where r.kind='topic' and m.deleted_at is null and current_setting('request.path',true)='/rpc/chat_topic_pinned_messages'"#,
    ),
    // A personal clear also hides the physical activity time from sorting.
    // The compact list needs a visibility lookup only after such a clear.
    Projection::new(
        "history_room_activity",
        r#"select r.id room_id,r.kind,r.job_id,r.owner_id,
 case when r.kind<>'dm' then r.title::text end title,
 physical.created_at physical_at,case when me.personal_history_cleared then latest.created_at end visible_at,
 me.muted,me.manual_unread_at is not null marked,me.personal_history_cleared,
 latest.id,case when latest.deleted_at is null and current_setting('request.path',true)='/rpc/chat_rooms_with_manual_unread' then latest.body end ciphertext,
 case when r.kind<>'dm' and nullif(r.title,'') is null then j.title end job_title,
 (select p.display_name from public.chat_members peer join public.profiles p on p.id=peer.user_id
 where r.kind='dm' and peer.room_id=r.id and peer.user_id<>auth.uid() and peer.removed_at is null
 order by peer.user_id limit 1) peer_title,
 case when physical.created_at is null and latest.created_at is null then r.created_at end empty_room_created_at
 from private.reader_chat_scope s join public.chat_rooms r on r.id=s.id
 join public.chat_members me on me.room_id=r.id and me.user_id=auth.uid() and me.removed_at is null
 left join public.jobs j on j.id=r.job_id
 left join lateral (select x.created_at from public.messages x where x.room_id=r.id
 and me.personal_history_cleared is not true order by x.created_at desc,x.id desc limit 1) physical on true
 left join lateral (select x.id,x.created_at,x.deleted_at,x.body from public.messages x where x.room_id=r.id
 and (me.personal_history_cleared or current_setting('request.path',true)='/rpc/chat_rooms_with_manual_unread')
 and not exists(select from private.chat_hidden_messages h where h.user_id=auth.uid() and h.message_id=x.id)
 order by x.created_at desc,x.id desc limit 1) latest on true
 where current_setting('request.path',true) in ('/rpc/chat_rooms_with_manual_unread','/rpc/chat_rooms_list')"#,
    ),
    Projection::new(
        "history_unread_facts",
        r#"select x.room_id
 from private.reader_chat_scope s join public.chat_members me on me.room_id=s.id and me.user_id=auth.uid() and me.removed_at is null
 join public.messages x on x.room_id=s.id and x.sender_id<>auth.uid() and x.deleted_at is null
 and (x.created_at,x.id)>(me.last_read_at,me.last_read_message_id)
 where current_setting('request.path',true) in ('/rpc/chat_rooms_with_manual_unread','/rpc/chat_rooms_list')
 and not exists(select from private.chat_hidden_messages h where h.user_id=auth.uid() and h.message_id=x.id)"#,
    ),
    Projection::new(
        "history_pin_target",
        r#"select m.id,m.room_id
 from private.reader_chat_scope s join public.chat_rooms r on r.id=s.id and r.kind='topic'
 join public.messages m on m.room_id=r.id and m.id=nullif(current_setting('luminovia.history_pin',true),'')::uuid
 where current_setting('request.path',true)='/rpc/set_chat_topic_message_pin' and m.deleted_at is null
 and (r.owner_id=auth.uid() or exists(select from private.reader_grants where permission='chat.moderate'))
 and not exists(select from private.chat_hidden_messages h where h.user_id=auth.uid() and h.message_id=m.id)"#,
    ),
    Projection::new(
        "history_pin_facts",
        r#"select true present from private.history_pin_target t
 join public.messages m on m.room_id=t.room_id join private.chat_topic_message_pins x on x.message_id=m.id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("history_write_","current_setting('request.path',true)='/rpc/set_chat_topic_message_pin' and exists(select from private.history_pin_target)",&[
("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
("room","id","public.chat_rooms","id=(select room_id from private.history_pin_target) and kind='topic'","select,update(id)"),
("member","room_id","public.chat_members","room_id=(select room_id from private.history_pin_target) and user_id=auth.uid() and removed_at is null","select,update(room_id)"),
("message","id,pin_generation","public.messages","id=(select id from private.history_pin_target) and deleted_at is null","select,update(pin_generation)"),
("pin","message_id","private.chat_topic_message_pins","message_id=(select id from private.history_pin_target)","select,insert(message_id),delete"),
("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('chat.message_pinned','chat.message_unpinned') and resource_id=(select id from private.history_pin_target)","insert")
])
}

// Invoke only after all serving instances have switched to the new views.
// Fail if any external dependency still needs an obsolete projection.
pub(super) fn retire_aggregates(out: &mut impl std::io::Write) -> std::io::Result<()> {
    writeln!(
        out,
        "drop view if exists private.history_reactions, private.history_rooms,
 private.history_pin_totals, private.chat_write_mention_count, private.chat_write_send_rate,
 private.chat_write_edit_rate, private.forum_summary, private.comment_actor_rate restrict;"
    )
}
