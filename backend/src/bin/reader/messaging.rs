//! General chat is internal and operational only. Course chat uses its own
//! routes for Academy and participant identities.
use super::Projection;
use sea_query::{Expr, Query};

fn operational() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take()
                .into(),
        ),
    )
}

#[path = "messaging/courses.rs"]
mod courses;
#[path = "messaging/people.rs"]
mod people;
#[path = "messaging/scope.rs"]
mod scope;
#[path = "messaging/write_rooms.rs"]
mod write_rooms;
#[path = "messaging/write_state.rs"]
mod write_state;

pub(super) fn contact_permission(contact: Expr) -> Expr {
    people::contact_permission(contact)
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_chat_scope", scope::reader_chat_scope()),
    built_view!("messaging_courses", courses::messaging_courses()),
    built_view!("messaging_companies", courses::messaging_companies()),
    built_view!("messaging_message_keys", scope::messaging_message_keys()),
    built_view!("messaging_rooms", scope::messaging_rooms()),
    built_view!("messaging_members", people::messaging_members()),
    built_view!("messaging_contacts", people::messaging_contacts()),
    built_view!("messaging_retention", scope::messaging_retention()),
    built_view!("messaging_positions", scope::messaging_positions()),
    built_view!("messaging_pin_ranks", scope::messaging_pin_ranks()),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write_rooms::commands(c)?;
    write_state::commands(c)
}

#[test]
fn personal_chat_state_requires_current_membership_and_account() {
    let mut output = Vec::new();
    commands(&mut crate::commands::Commands::new(
        &mut output,
        Some("writer"),
    ))
    .unwrap();
    let ddl = String::from_utf8(output).unwrap();
    let rule = |name: &str| {
        ddl.split_once(&format!("private.messaging_write_{name} "))
            .unwrap()
            .1
            .split_once("with local check option")
            .unwrap()
            .0
    };
    for name in [
        "generation",
        "clear",
        "archives",
        "pins",
        "markers",
        "positions",
    ] {
        let condition = rule(name);
        for guard in [
            r#""user_id" = auth.uid()"#,
            r#""removed_at" IS NULL"#,
            r#""private"."reader_chat_scope""#,
        ] {
            assert!(condition.contains(guard), "{name} missing {guard}");
        }
    }
    assert!(rule("reaction").contains(r#""deleted_at" IS NULL"#));
    for pin in [
        "luminovia.chat_effect_write",
        "luminovia.chat_effect_target",
        "luminovia.chat_effect'",
    ] {
        assert!(rule("hidden").contains(pin), "missing {pin}");
    }
}
