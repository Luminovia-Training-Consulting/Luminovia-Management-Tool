//! Archive rows can be reached through a selected room or independently
//! through a selected message. Both paths require visible parent rows.
use super::{Result, group, parent_keys};
use sea_query::{Expr, ExprTrait, Query};

const DRAFT: &str = "x.first_message_id in (select message.id from public.messages message where ";
const MESSAGE: &str = "x.message_id in (select m.id from public.messages m where ";
const ROOM: &str = "x.room_id in (select r.id from public.chat_rooms r where ";
const ARCHIVE: &str = "x.archive_id in (select a.id from private.chat_archives a where a.room_id in (select r.id from public.chat_rooms r where ";

pub(in crate::invoice_repository::deletion_review) fn messages(rule: &str) -> (String, String) {
    (
        format!("{DRAFT}{})", rule.replace("x.", "message.")),
        format!("{MESSAGE}{})", rule.replace("x.", "m.")),
    )
}

pub(in crate::invoice_repository::deletion_review) fn rooms(rule: &str) -> (String, String) {
    let rule = rule.replace("x.", "r.");
    (format!("{ROOM}{rule})"), format!("{ARCHIVE}{rule}))"))
}

fn arm(part: &str) -> Result<Option<Expr>> {
    let (column, table, alias, rule) = if let Some(value) = part.strip_prefix(DRAFT) {
        ("first_message_id", "messages", "message.", value)
    } else if let Some(value) = part.strip_prefix(MESSAGE) {
        ("message_id", "messages", "m.", value)
    } else if let Some(value) = part.strip_prefix(ROOM) {
        ("room_id", "chat_rooms", "r.", value)
    } else if let Some(value) = part.strip_prefix(ARCHIVE).and_then(|s| s.strip_suffix(')')) {
        ("archive_id", "chat_rooms", "r.", value)
    } else {
        return Ok(None);
    };
    let Some(inner) = rule.strip_suffix(')') else {
        return Ok(None);
    };
    let Some(keys) = parent_keys(inner, alias)? else {
        return Ok(None);
    };
    let visible = Query::select()
        .column(("x", "id"))
        .from_as(("public", table), "x")
        .and_where(keys)
        .take();
    let ids = if column == "archive_id" {
        Query::select()
            .column("id")
            .from(("private", "chat_archives"))
            .and_where(Expr::col("room_id").in_subquery(visible))
            .take()
    } else {
        visible
    };
    Ok(Some(Expr::col(("x", column)).in_subquery(ids)))
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    if !input.contains("from public.messages ") && !input.contains("from public.chat_rooms ") {
        return Ok(None);
    }
    group(input, arm)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_archive_digests_and_aliases() {
        let id = "00000000-0000-4000-8000-000000000033";
        let parent = format!("(x.id='{id}'::uuid)");
        let (draft, message) = messages(&parent);
        let (room, archive) = rooms(&parent);
        assert_eq!(
            draft,
            format!(
                "x.first_message_id in (select message.id from public.messages message where (message.id='{id}'::uuid))"
            )
        );
        assert_eq!(
            room,
            format!(
                "x.room_id in (select r.id from public.chat_rooms r where (r.id='{id}'::uuid))"
            )
        );
        assert_eq!(
            archive,
            format!(
                "x.archive_id in (select a.id from private.chat_archives a where a.room_id in (select r.id from public.chat_rooms r where (r.id='{id}'::uuid)))"
            )
        );
        assert_eq!(
            message,
            format!(
                "x.message_id in (select m.id from public.messages m where (m.id='{id}'::uuid))"
            )
        );
        let frozen = format!("(x.id = any(array['{id}']::uuid[]))");
        assert!(lower(&messages(&frozen).0).unwrap().is_some());
        for rule in [
            draft.replace("message.id=", "x.id="),
            message.replace("m.id=", "y.id="),
            format!("{archive} or x.active"),
            format!("{room} and x.active"),
        ] {
            assert!(lower(&rule).unwrap().is_none(), "{rule}");
        }
    }
}
