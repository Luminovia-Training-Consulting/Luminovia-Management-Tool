//! Dedicated chat writer scopes. The online handler receives ciphertext for
//! one requested message, never conversation bodies selected by another actor.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

// Keep receipt lookup, rate limiting, insertion and trigger selection aligned.
pub(super) const SEND_ROUTES: [&str; 6] = [
    "/rpc/send_message",
    "/rpc/send_message_with_mentions",
    "/rpc/send_chat_reply",
    "/rpc/send_course_chat_message",
    "/rpc/send_course_chat_attachment",
    "/rpc/import_chat_message_drafts",
];
const MENTION_ROUTES: [&str; 3] = [
    "/rpc/send_message_with_mentions",
    "/rpc/send_chat_reply",
    "/rpc/edit_message_with_mentions",
];
const CIPHERTEXT: &str = "^chat-v[1-9][0-9]*:[0-9a-f]+:[0-9a-f]{64}$";

#[path = "chat_write/content.rs"]
mod content;
#[path = "chat_write/edit.rs"]
mod edit;
#[path = "chat_write/members.rs"]
mod members;
#[path = "chat_write/scope.rs"]
mod scope;
#[path = "chat_write/send.rs"]
mod send;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("chat_write_room_scope", scope::chat_write_room_scope()),
    built_view!(
        "chat_write_qualifying_members",
        members::chat_write_qualifying_members()
    ),
    built_view!(
        "chat_write_mention_facts",
        members::chat_write_mention_facts()
    ),
    built_view!(
        "chat_write_notification_targets",
        members::chat_write_notification_targets()
    ),
    built_view!(
        "chat_write_message_receipt",
        members::chat_write_message_receipt()
    ),
    built_view!(
        "chat_write_authored_message",
        members::chat_write_authored_message()
    ),
    built_view!("chat_write_send_times", content::chat_write_send_times()),
    built_view!("chat_write_edit_times", content::chat_write_edit_times()),
    built_view!(
        "chat_write_attached_document",
        content::chat_write_attached_document()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl io::Write>) -> io::Result<()> {
    send::commands(c)?;
    edit::commands(c)
}

// Only the already encrypted Rust writes bypass these hooks. Content history,
// moderation, deletion fences and older writer connections keep their triggers.
pub(super) fn hooks(out: &mut impl Write, login: &str) -> io::Result<()> {
    use crate::commands::{distinct, path, setting};
    use sea_query::{Expr, ExprTrait, Func};

    // Missing route or version pins must always use the stock encryption hook.
    let guard = Expr::custom_keyword("SESSION_USER")
        .ne(Expr::val(login.to_owned()).cast_as("name"))
        .or(distinct(
            setting("luminovia.chat_write"),
            Expr::val("rust-v1"),
        ))
        .or(
            Expr::from(Func::coalesce([path(), Expr::val("")])).is_not_in([
                "/rpc/send_message",
                "/rpc/edit_message",
                "/rpc/send_message_with_mentions",
                "/rpc/send_chat_reply",
                "/rpc/edit_message_with_mentions",
                "/rpc/delete_message",
                "/rpc/send_course_chat_message",
                "/rpc/send_course_chat_attachment",
                "/rpc/import_chat_message_drafts",
            ]),
        );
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
        crate::chat_trigger::ChatTrigger {
            table,
            name,
            event,
            func,
            marker: "Luminovia Rust chat ciphertext v1",
        }
        .install(out, login, &guard)?;
    }
    Ok(())
}

#[test]
fn ciphertext_hooks_cover_all_native_sends_and_fail_closed_when_unmarked() {
    let mut buffer = Vec::new();
    hooks(&mut buffer, "fixture_writer").unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let conditions = ddl
        .lines()
        .filter(|line| line.starts_with(" when ("))
        .collect::<Vec<_>>();
    assert_eq!(conditions.len(), 2);
    for condition in conditions {
        for route in SEND_ROUTES {
            assert!(condition.contains(route), "{route}");
        }
        assert!(condition.contains("IS DISTINCT FROM 'rust-v1'"));
        assert!(condition.contains("SESSION_USER"));
        assert!(condition.contains("COALESCE("));
    }
}
