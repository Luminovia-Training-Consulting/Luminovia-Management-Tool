//! Writer-scoped chat effects. Keep stock triggers for unmarked and nested writes.
mod dao;
use crate::commands::{path, setting};
pub(super) use dao::commands;
use dao::effect;
use sea_query::{Expr, ExprTrait, Func};
use std::io::{self, Write};

const MARKER: &str = "Luminovia Rust chat effects v1";

// PostgreSQL forbids subqueries in CREATE TRIGGER ... WHEN (...) predicates;
// use bare auth.uid() rather than crate::commands::uid()'s InitPlan subquery.
fn trigger_uid() -> Expr {
    Func::cust("auth.uid").into()
}

fn new(column: &'static str) -> Expr {
    Expr::col(("new", column))
}

fn matches_setting(column: &'static str, key: &'static str) -> Expr {
    new(column).cast_as("text").eq(setting(key))
}

fn transition() -> Expr {
    new("deleted_at")
        .is_not_null()
        .and(Expr::col(("old", "deleted_at")).is_null())
}

fn send() -> Expr {
    effect()
        .eq("send")
        .and(new("sender_id").eq(trigger_uid()))
        .and(path().is_in(crate::chat_write::SEND_ROUTES))
        .and(matches_setting("client_id", "luminovia.chat_write_request"))
        .and(matches_setting("room_id", "luminovia.chat_write_room"))
}

fn edit() -> Expr {
    effect()
        .eq("edit")
        .and(new("sender_id").eq(trigger_uid()))
        .and(path().is_in(["/rpc/edit_message", "/rpc/edit_message_with_mentions"]))
}

fn delete() -> Expr {
    effect()
        .eq("delete")
        .and(new("deleted_at").is_not_null())
        .and(path().eq("/rpc/delete_message"))
}

fn pin() -> Expr {
    effect()
        .eq("pin")
        .and(path().eq("/rpc/set_chat_topic_message_pin"))
        .and(matches_setting("id", "luminovia.history_pin"))
}

fn write() -> Expr {
    matches_setting("id", "luminovia.chat_write_message")
        .and(setting("luminovia.chat_write").eq("rust-v1"))
}

fn hidden() -> Expr {
    let hide = path()
        .eq("/rpc/hide_chat_message")
        .and(effect().eq("hide"))
        .and(matches_setting(
            "message_id",
            "luminovia.chat_effect_target",
        ));
    let clear = path()
        .eq("/rpc/clear_personal_chat")
        .and(effect().eq("clear"))
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.chat_effect_target"))
                    .arg(""),
            )
            .is_not_null(),
        );
    new("user_id").eq(trigger_uid()).and(hide.or(clear))
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, event, func, condition) in [
        (
            "chat_content_history",
            "AFTER INSERT OR UPDATE",
            "record_chat_content_version",
            write().and(send().or(edit()).or(delete())).or(pin()),
        ),
        (
            "chat_content_revision",
            "BEFORE UPDATE",
            "bump_chat_content_version",
            write().and(edit().or(delete())).or(pin()),
        ),
        (
            "remove_deleted_message_pin",
            "AFTER UPDATE OF deleted_at",
            "remove_deleted_message_pin",
            write().and(delete()).and(transition()),
        ),
        (
            "chat_archive_soft_deleted",
            "AFTER UPDATE OF deleted_at",
            "retract_deleted_chat_archive_message",
            write().and(delete()),
        ),
        (
            "touch_course_chat_activity",
            "AFTER INSERT OR UPDATE OF body, deleted_at, document_id",
            "touch_course_chat_activity",
            write().and(send().or(edit()).or(delete())),
        ),
        (
            "chat_archive_hidden",
            "AFTER INSERT",
            "retract_hidden_chat_archive_message",
            hidden(),
        ),
    ] {
        let (table, target) = if name == "chat_archive_hidden" {
            ("private.chat_hidden_messages", Expr::val(true))
        } else {
            (
                "public.messages",
                matches_setting("id", "luminovia.chat_effect_target"),
            )
        };
        let native = Expr::custom_keyword("SESSION_USER")
            .eq(Expr::val(login.to_owned()).cast_as("name"))
            .and(dao::gate("rust-v1"))
            .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
            .and(target)
            .and(condition);
        // Missing settings must run the stock trigger, never bypass it.
        let fallback = Expr::from(Func::coalesce([native, Expr::val(false)])).not();
        let guard = if name == "chat_archive_soft_deleted" {
            transition().and(fallback)
        } else {
            fallback
        };
        crate::chat_trigger::ChatTrigger {
            table,
            name,
            event,
            func,
            marker: MARKER,
        }
        .install(out, login, &guard)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_effect_triggers_require_a_scoped_top_level_writer() {
        let mut output = Vec::new();
        install(&mut output, "fixture_writer").unwrap();
        let ddl = String::from_utf8(output).unwrap();
        let predicates = ddl
            .lines()
            .filter(|line| line.starts_with(" when ("))
            .collect::<Vec<_>>();
        assert_eq!(predicates.len(), 6);
        for guard in predicates {
            for required in [
                "NOT COALESCE(",
                "SESSION_USER = CAST('fixture_writer' AS name)",
                "CURRENT_USER = 'authenticated'",
                "'request.method', TRUE) = 'POST'",
                "'luminovia.chat_effect_write', TRUE) = 'rust-v1'",
                "pg_catalog.pg_trigger_depth() = 0",
                "'luminovia.chat_effect_target'",
            ] {
                assert!(guard.contains(required), "missing {required} in {guard}");
            }
            assert!(
                !guard.to_ascii_uppercase().contains("(SELECT "),
                "trigger WHEN predicate must not contain a subquery: {guard}"
            );
        }
    }

    #[test]
    fn computed_message_facts_never_grant_reader_only_access() {
        for login in [None, Some("fixture_writer")] {
            let mut output = Vec::new();
            commands(&mut crate::commands::Commands::new(&mut output, login)).unwrap();
            let text = String::from_utf8(output).unwrap();
            assert_eq!(
                text.contains("grant select on private.chat_effect_message to authenticated;"),
                login.is_some()
            );
            let query = text.split_once("with local check option").unwrap().0;
            assert!(query.contains("pg_catalog.pg_current_xact_id()"));
            assert!(query.contains("pg_catalog.pg_backend_pid()"));
            assert!(query.contains("ExclusiveLock"));
            assert!(!query.contains("body"));
            assert_eq!(query.contains("SESSION_USER"), login.is_some());
        }
    }
}
