//! Group visibility is separate from pending invitation visibility. Only an
//! active owner who is still a member can supply an actionable invitation.
use super::{
    Projection,
    commands::{Commands, filtered_member, member, path, selected_uuid, setting_uuid, uid},
};
use sea_query::{BinOper, Expr, ExprTrait, Query};

fn actor(column: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(column)
                .from(("private", "topics_actor"))
                .take()
                .into(),
        ),
    )
}

// SeaQuery 1.0 lacks a PostgreSQL variant for this null-safe comparison.
// Keep the operator fixed. Both operands are always builder expressions.
fn different_owner(person: Expr) -> Expr {
    Expr::col("owner_id").binary(BinOper::Custom("IS DISTINCT FROM"), person)
}

#[path = "topics/groups.rs"]
mod groups;
#[path = "topics/identity.rs"]
mod identity;
#[path = "topics/invitations.rs"]
mod invitations;
#[path = "topics/rosters.rs"]
mod rosters;
#[path = "topics/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "reader_chat_topic_staff",
        identity::reader_chat_topic_staff()
    ),
    built_view!("topics_actor", identity::topics_actor()),
    built_view!("topics_rooms", identity::topics_rooms()),
    built_view!(
        "reader_chat_topic_managed",
        identity::reader_chat_topic_managed()
    ),
    built_view!("topics_sent", invitations::topics_sent()),
    built_view!(
        "reader_chat_topic_received",
        invitations::reader_chat_topic_received()
    ),
    built_view!("topics_inbox", invitations::topics_inbox()),
    built_view!("topics_candidates", rosters::topics_candidates()),
    built_view!("topics_existing", rosters::topics_existing()),
    built_view!("topics_courses", rosters::topics_courses()),
    built_view!("topics_roster", rosters::topics_roster()),
    built_view!("topics_grants", rosters::topics_grants()),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)?;
    groups::commands(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_deduplicates_but_membership_sources_preserve_multiplicity() {
        let view = |name| PROJECTIONS.iter().find(|p| p.name == name).unwrap().rows();
        let roster = view("topics_roster");
        assert!(roster.contains(" UNION ") && !roster.contains(" UNION ALL "));
        assert!(view("topics_grants").contains(" UNION ALL "));
    }

    #[test]
    fn owner_guards_cover_both_departure_and_member_administration() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("writer"))).unwrap();
        let text = String::from_utf8(output).unwrap();
        for (view, subject) in [
            ("leave", "auth.uid()"),
            ("members", r#""chat_members"."user_id""#),
        ] {
            let rule = text
                .split_once(&format!("private.topics_write_{view} "))
                .unwrap()
                .1
                .split_once("with local check option")
                .unwrap()
                .0;
            assert!(
                rule.contains(&format!(r#""owner_id" IS DISTINCT FROM {subject}"#)),
                "{rule}"
            );
        }
    }
}
