//! Preserve the digest notation of room-owned message links. A reply is
//! covered if either endpoint belongs to the reviewed room.
use super::super::{Result, key_filter::Key, uuid};
use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query};

#[derive(Clone, Copy)]
pub(in crate::invoice_repository::deletion_review) enum Link {
    Message,
    ReplyRequest,
    Reply,
}

const PREFIX: &str = " in(select id from public.messages where room_id='";
const END: &str = "'::uuid)";

impl Link {
    fn column(self) -> &'static str {
        match self {
            Self::ReplyRequest => "reply_id",
            Self::Message | Self::Reply => "message_id",
        }
    }

    pub(in crate::invoice_repository::deletion_review) fn fingerprint(self, id: &str) -> String {
        let mut rule = format!("x.{}{PREFIX}{id}{END}", self.column());
        if matches!(self, Self::Reply) {
            rule.push_str(" or x.reply_to_id");
            rule.push_str(PREFIX);
            rule.push_str(id);
            rule.push_str(END);
        }
        rule
    }

    fn condition(self, alias: &'static str, room: &str) -> Expr {
        let belongs = |column: &'static str| {
            Expr::col((alias, column)).in_subquery(
                Query::select()
                    .column("id")
                    .from(("public", "messages"))
                    .and_where(Expr::col("room_id").eq(builder::uuid(room)))
                    .take(),
            )
        };
        let first = belongs(self.column());
        if matches!(self, Self::Reply) {
            first.or(belongs("reply_to_id"))
        } else {
            first
        }
    }
}

fn endpoint(input: &str) -> Option<(&str, &str)> {
    let (column, value) = input.split_once(PREFIX)?;
    let id = value.strip_suffix(END)?;
    (id.len() == 36).then_some((column, id))
}

pub(in crate::invoice_repository::deletion_review) fn direct_reply(id: &str) -> String {
    format!("{} or {}", Key::Message.one(id), Key::ReplyTo.one(id))
}

pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let Some((alias, body)) = super::outer_column(input) else {
        return Ok(None);
    };
    if alias == "x"
        && let Some(id) = body.strip_prefix("message_id='").and_then(|s| s.get(..36))
            && direct_reply(id).strip_prefix("x.") == Some(body) {
                let key = builder::uuid(&uuid(id)?);
                return Ok(Some(
                    Expr::col(("x", "message_id"))
                        .eq(key.clone())
                        .or(Expr::col(("x", "reply_to_id")).eq(key)),
                ));
            }
    let (first, second) = match body.split_once(" or ") {
        Some((first, rest)) => (first, Some(rest)),
        None => (body, None),
    };
    let Some((column, id)) = endpoint(first) else {
        return Ok(None);
    };
    let link = match (column, second) {
        ("reply_id", None) => Link::ReplyRequest,
        ("message_id", None) => Link::Message,
        ("message_id", Some(other)) => {
            let other = other.strip_prefix(alias).and_then(|s| s.strip_prefix('.'));
            if other.and_then(endpoint) != Some(("reply_to_id", id)) {
                return Ok(None);
            }
            Link::Reply
        }
        _ => return Ok(None),
    };
    Ok(Some(link.condition(alias, &uuid(id)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replies_never_absorb_unrelated_guards_or_other_rooms() {
        let id = "00000000-0000-4000-8000-000000000033";
        let rule = Link::Reply.fingerprint(id);
        let parent = format!("(({rule}))").replace("x.", "y.");
        let (sql, args) =
            builder::statement(Query::select().expr(lower(&parent).unwrap().unwrap()));
        assert_eq!(args.0.0.len(), 2);
        assert!(sql.0.contains(r#""y"."message_id""#) && sql.0.contains(r#""y"."reply_to_id""#));
        assert!(!sql.0.contains(id));
        for mixed in [
            rule.replacen(id, "00000000-0000-4000-8000-000000000034", 1),
            rule.replacen("x.", "y.", 1),
            format!("{rule} and x.active"),
            format!("({rule}"),
            format!("{rule} or {rule}"),
            rule.replace("public.", "private."),
            rule.replace("reply_to_id", "reply_id"),
        ] {
            assert!(lower(&mixed).unwrap().is_none(), "{mixed}");
        }
    }
}
