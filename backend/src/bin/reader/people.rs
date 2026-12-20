//! Staff directory and rating projections.
use super::{Projection, commands::Commands};
use crate::commands::{member, path, uid};
use sea_query::{Expr, ExprTrait};
use std::io::{self, Write};

#[path = "people/queries.rs"]
mod queries;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("people_staff", queries::people_staff()),
    built_view!("people_readiness", queries::people_readiness()),
    built_view!("people_contacts", queries::people_contacts()),
    built_view!("people_topics", queries::people_topics()),
    built_view!("people_scores", queries::people_scores()),
    built_view!("people_rating_actor", queries::people_rating_actor()),
    built_view!("people_rateable", queries::people_rateable()),
    built_view!("people_received", queries::people_received()),
    built_view!("people_authored", queries::people_authored()),
    built_view!("people_company", queries::people_company()),
    built_view!(
        "people_instructor_scores",
        queries::people_instructor_scores()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "people_write_",
        path().eq("/rpc/save_person_rating"),
        &[(
            "ratings",
            "author_id,person_id,stars,comment,updated_at",
            "private.person_ratings",
            Expr::col("author_id")
                .eq(uid())
                .and(member("person_id", "people_rateable", "id")),
            "select,insert(author_id,person_id,stars,comment),update(stars,comment,updated_at)",
        )],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn people_projections_preserve_scope_and_columns() {
        let sql = queries::people_rateable().to_string(PostgresQueryBuilder);
        assert!(sql.contains("reader_chat_history"));
        assert!(sql.contains("reader_task_rooms"));
        assert!(sql.contains("removed_at"));
        let sql = queries::people_instructor_scores().to_string(PostgresQueryBuilder);
        assert!(sql.contains("statement_timestamp"));
        assert!(sql.contains("evaluation_lecturers"));
    }

    #[test]
    fn readiness_requires_directory_management_and_visible_teachers() {
        let sql = queries::people_readiness().to_string(PostgresQueryBuilder);
        for term in [
            "people_staff",
            "/rpc/people_directory",
            "users.manage",
            "contracts.read",
            "management",
            "senior_lecturer",
            "account_password_setup",
            "invitation_requests",
            "created_at",
            "email_confirmed_at",
            "confirmed_after_invite",
            "lecturer_takeover_exemptions",
            "document_versions",
            "contracts",
        ] {
            assert!(sql.contains(term), "{sql}");
        }
        assert!(!sql.contains("person_contact"));
    }

    #[test]
    fn rating_write_keeps_actor_and_rateable_pins() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("people_writer"));
        commands(&mut c).unwrap();
        drop(c);
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("/rpc/save_person_rating"));
        assert!(sql.contains("people_rateable"));
        assert!(sql.contains(r#""author_id" = auth.uid()"#));
        assert!(sql.contains("insert(author_id,person_id,stars,comment)"));
        assert!(sql.contains("update(stars,comment,updated_at)"));
    }
}
