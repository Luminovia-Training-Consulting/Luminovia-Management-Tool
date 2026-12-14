//! No body, archive ciphertext or foreign archive identifier is exposed.
//! Only the native writer can use these commands and only on its selected row.
use super::commands::Commands;
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("chat_effect_", "current_user='authenticated' and current_setting('request.method',true)='POST'
      and current_setting('luminovia.chat_effect_write',true)=''", &[
      ("message","id,room_id,content_version,exists(select from public.chat_rooms r where r.id=m.room_id and r.kind='participant_course') as course","public.messages m",
       "m.id=nullif(current_setting('luminovia.chat_effect_target',true),'')::uuid
        and (m.xmin=pg_current_xact_id()::xid or m.xmin in(select transactionid from pg_catalog.pg_locks
             where locktype='transactionid' and mode='ExclusiveLock' and granted and pid=pg_backend_pid()))
        and case current_setting('luminovia.chat_effect',true)
         when 'send' then m.id in(select id from private.chat_write_authored_message)
           and m.id in(select id from private.chat_write_message_receipt)
         when 'edit' then m.id in(select id from private.chat_write_edit_row where deleted_at is null)
         when 'delete' then m.id in(select id from private.chat_write_delete_row where deleted_at is not null)
         when 'pin' then m.id in(select id from private.history_pin_target)
         else false end","select"),
      ("history","message_id,version","private.chat_content_versions",
       "(message_id,version) in(select id,content_version from private.chat_effect_message)","insert(message_id,version)"),
      ("activity","room_id,revision","public.course_chat_activity",
       "current_setting('luminovia.chat_effect',true) in ('send','edit','delete')
        and room_id in(select room_id from private.chat_effect_message where course)",
       "select,insert(room_id),update(revision)"),
      ("deleted_entries","message_id","private.chat_archive_messages",
       "current_setting('luminovia.chat_effect',true)='delete' and message_id in(select id from private.chat_effect_message)","delete"),
      ("deleted_pins","message_id","private.chat_topic_message_pins",
       "current_setting('luminovia.chat_effect',true)='delete' and message_id in(select id from private.chat_effect_message)","delete")
    ])?;
    c.install("chat_effect_", "current_user='authenticated' and current_setting('request.method',true)='POST'
       and current_setting('luminovia.chat_effect_write',true)='rust-v1'", &[
      ("hidden_entries","message_id","private.chat_archive_messages e",
       "e.archive_id in(select id from private.chat_archives where owner_id=auth.uid())
        and exists(select from private.messaging_message_keys k where k.id=e.message_id and
        ((current_setting('request.path',true)='/rpc/hide_chat_message' and current_setting('luminovia.chat_effect',true)='hide'
          and k.id=nullif(current_setting('luminovia.chat_effect_target',true),'')::uuid)
         or (current_setting('request.path',true)='/rpc/clear_personal_chat' and current_setting('luminovia.chat_effect',true)='clear'
          and k.room_id=nullif(current_setting('luminovia.chat_effect_target',true),'')::uuid)))",
        "select(message_id),delete")
    ])
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let send="current_setting('luminovia.chat_effect',true)='send' and new.sender_id=auth.uid()
        and current_setting('request.path',true) in ('/rpc/send_message','/rpc/send_message_with_mentions','/rpc/send_chat_reply',
         '/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_message_drafts')
        and new.client_id::text=current_setting('luminovia.chat_write_request',true)
        and new.room_id::text=current_setting('luminovia.chat_write_room',true)";
    let edit = "current_setting('luminovia.chat_effect',true)='edit' and new.sender_id=auth.uid()
        and current_setting('request.path',true) in ('/rpc/edit_message','/rpc/edit_message_with_mentions')";
    let delete =
        "current_setting('luminovia.chat_effect',true)='delete' and new.deleted_at is not null
        and current_setting('request.path',true)='/rpc/delete_message'";
    let pin = "current_setting('luminovia.chat_effect',true)='pin'
        and current_setting('request.path',true)='/rpc/set_chat_topic_message_pin'
        and new.id::text=current_setting('luminovia.history_pin',true)";
    let update = format!("({edit}) or ({delete})");
    let change = format!("({send}) or ({update})");
    let writes = "new.id::text=current_setting('luminovia.chat_write_message',true)
          and current_setting('luminovia.chat_write',true)='rust-v1'";
    let transition = "((new.deleted_at IS NOT NULL) AND (old.deleted_at IS NULL))";
    let hidden="new.user_id=auth.uid() and (
       (current_setting('request.path',true)='/rpc/hide_chat_message' and current_setting('luminovia.chat_effect',true)='hide'
        and new.message_id::text=current_setting('luminovia.chat_effect_target',true))
       or (current_setting('request.path',true)='/rpc/clear_personal_chat' and current_setting('luminovia.chat_effect',true)='clear'
        and nullif(current_setting('luminovia.chat_effect_target',true),'') is not null))";
    for (name, event, func, condition) in [
        (
            "chat_content_history",
            "AFTER INSERT OR UPDATE",
            "record_chat_content_version",
            format!("({writes} and ({change})) or ({pin})"),
        ),
        (
            "chat_content_revision",
            "BEFORE UPDATE",
            "bump_chat_content_version",
            format!("({writes} and ({update})) or ({pin})"),
        ),
        (
            "remove_deleted_message_pin",
            "AFTER UPDATE OF deleted_at",
            "remove_deleted_message_pin",
            format!("{writes} and ({delete}) and {transition}"),
        ),
        (
            "chat_archive_soft_deleted",
            "AFTER UPDATE OF deleted_at",
            "retract_deleted_chat_archive_message",
            format!("{writes} and ({delete})"),
        ),
        (
            "touch_course_chat_activity",
            "AFTER INSERT OR UPDATE OF body, deleted_at, document_id",
            "touch_course_chat_activity",
            format!("{writes} and ({change})"),
        ),
        (
            "chat_archive_hidden",
            "AFTER INSERT",
            "retract_hidden_chat_archive_message",
            hidden.to_owned(),
        ),
    ] {
        let (table, target) = if name == "chat_archive_hidden" {
            ("private.chat_hidden_messages", "true")
        } else {
            (
                "public.messages",
                "new.id::text=current_setting('luminovia.chat_effect_target',true)",
            )
        };
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let (stock, guard) = if name == "chat_archive_soft_deleted" {
            (
                format!(" WHEN ({transition})"),
                format!("{transition} and "),
            )
        } else {
            (String::new(), String::new())
        };
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape}{stock} EXECUTE FUNCTION private.{func}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust chat effects v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ({guard}not coalesce(session_user='{login}'::name and current_user='authenticated'
   and current_setting('request.method',true)='POST' and pg_trigger_depth()=0
   and current_setting('luminovia.chat_effect_write',true)='rust-v1'
   and {target} and ({condition}),false))
 execute function private.{func}();
comment on trigger {name} on {table} is 'Luminovia Rust chat effects v1';"#
        )?;
    }
    Ok(())
}
