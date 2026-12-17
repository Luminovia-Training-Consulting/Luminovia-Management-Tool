//! Personal, room-bound archives. Visibility always requires the original
//! message to remain accessible, including current retention and hiding.
use super::{Projection, commands::Commands};

fn room_id() -> sea_query::Expr {
    let source = sea_query::Query::select()
        .column("id")
        .from(("private", "archives_room"))
        .take();
    sea_query::Expr::SubQuery(None, Box::new(source.into()))
}

#[path = "archives/live.rs"]
mod live;
#[path = "archives/messages.rs"]
mod messages;
#[path = "archives/records.rs"]
mod records;
#[path = "archives/room.rs"]
mod room;
#[path = "archives/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("archives_room", room::archives_room()),
    built_view!("archives_live", live::archives_live()),
    built_view!("archives_attachments", messages::archives_attachments()),
    built_view!("archives_reactions", messages::archives_reactions()),
    built_view!("archives_replies", messages::archives_replies()),
    built_view!("archives_owned", records::archives_owned()),
    built_view!("archives_quota", records::archives_quota()),
    built_view!("archives_entries", records::archives_entries()),
    built_view!("archives_versions", records::archives_versions()),
    built_view!(
        "archives_draft_receipts",
        records::archives_draft_receipts()
    ),
    built_view!("archives_client_ids", records::archives_client_ids()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
