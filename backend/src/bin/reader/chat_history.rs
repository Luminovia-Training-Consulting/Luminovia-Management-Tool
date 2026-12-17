//! Every ciphertext is tied to a visible message and its real room. A
//! hidden or deleted reply parent contributes no identifier or body.
use super::{Projection, commands::Commands};

#[path = "chat_history/activity.rs"]
mod activity;
#[path = "chat_history/extras.rs"]
mod extras;
#[path = "chat_history/messages.rs"]
mod messages;
#[path = "chat_history/pins.rs"]
mod pins;
#[path = "chat_history/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("history_room", messages::history_room()),
    built_view!("history_messages", messages::history_messages()),
    built_view!("history_reaction_facts", messages::history_reaction_facts()),
    built_view!("history_mentions", extras::history_mentions()),
    built_view!("history_parents", extras::history_parents()),
    built_view!("history_topic_pins", extras::history_topic_pins()),
    // A personal clear also hides the physical activity time from sorting.
    // The compact list needs a visibility lookup only after such a clear.
    built_view!("history_room_activity", activity::history_room_activity()),
    built_view!("history_unread_facts", pins::history_unread_facts()),
    built_view!("history_pin_target", pins::history_pin_target()),
    built_view!("history_pin_facts", pins::history_pin_facts()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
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
