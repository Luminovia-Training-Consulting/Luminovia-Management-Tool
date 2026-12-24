//! Offline Academy exports use fixed projections. Adding a database column
//! must never silently add new fields to a participant or attendance export.
use sea_query::{Expr, Order, Query, SelectStatement, UnionType};

fn listing(
    relation: (&'static str, &'static str),
    fields: impl IntoIterator<Item = &'static str>,
    keys: impl IntoIterator<Item = &'static str>,
) -> SelectStatement {
    let mut query = Query::select();
    query.columns(fields).from(relation);
    for key in keys {
        query.order_by(key, Order::Asc);
    }
    query
}

pub(super) fn organisations() -> SelectStatement {
    listing(
        ("public", "organisations"),
        [
            "id",
            "name",
            "country",
            "time_zone",
            "created_at",
            "archived_at",
        ],
        ["id"],
    )
}

pub(super) fn courses() -> SelectStatement {
    listing(
        ("public", "course_runs"),
        [
            "id",
            "template_id",
            "organisation_id",
            "time_zone",
            "created_at",
            "delivery_type",
            "venue",
            "published",
            "archived_at",
        ],
        ["id"],
    )
}

pub(super) fn classes() -> SelectStatement {
    listing(
        ("private", "course_classes"),
        ["id", "organisation_id", "name"],
        ["organisation_id", "id"],
    )
}

pub(super) fn class_assignments() -> SelectStatement {
    listing(
        ("private", "course_class_assignments"),
        ["course_id", "organisation_id", "class_id", "version"],
        ["course_id"],
    )
}

pub(super) fn sessions() -> SelectStatement {
    listing(
        ("public", "course_sessions"),
        ["id", "course_run_id", "starts_at", "ends_at"],
        ["course_run_id", "starts_at", "id"],
    )
}

pub(super) fn participant_memberships() -> SelectStatement {
    listing(
        ("private", "company_participant_memberships"),
        [
            "organisation_id",
            "user_id",
            "status",
            "joined_at",
            "removed_at",
            "version",
        ],
        ["organisation_id", "user_id"],
    )
}

pub(super) fn enrolments() -> SelectStatement {
    listing(
        ("public", "course_enrolments"),
        [
            "course_run_id",
            "user_id",
            "status",
            "created_at",
            "updated_at",
        ],
        ["course_run_id", "user_id"],
    )
}

pub(super) fn attendance() -> SelectStatement {
    listing(
        ("private", "course_attendance"),
        [
            "session_id",
            "user_id",
            "state",
            "minutes",
            "register_status",
            "arrival_at",
            "departure_at",
            "version",
            "updated_at",
        ],
        ["session_id", "user_id"],
    )
}

pub(super) fn completion() -> SelectStatement {
    listing(
        ("private", "course_completion_records"),
        [
            "id",
            "run_id",
            "user_id",
            "snapshot",
            "created_at",
            "revoked_at",
        ],
        ["run_id", "user_id", "id"],
    )
}

pub(super) fn attendance_evidence() -> SelectStatement {
    listing(
        ("private", "course_attendance_evidence"),
        [
            "id",
            "session_id",
            "resource_id",
            "version_id",
            "source",
            "attached_at",
        ],
        ["session_id", "id"],
    )
}

pub(super) fn file_links() -> SelectStatement {
    const LINK: [&str; 4] = ["id", "run_id", "version_id", "audience"];
    const TIMES: [&str; 2] = ["created_at", "removed_at"];
    let exams = Query::select()
        .columns(LINK)
        .expr_as(Expr::val("exam"), "category")
        .columns(TIMES)
        .from(("private", "course_exam_documents"))
        .take();
    Query::select()
        .columns(LINK)
        .column("category")
        .columns(TIMES)
        .from(("private", "course_resources"))
        .union(UnionType::All, exams)
        .order_by("run_id", Order::Asc)
        .order_by("id", Order::Asc)
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn history_and_identifiers_are_exported_in_consistent_order() {
        for (statement, keys) in [
            (organisations(), &["id"][..]),
            (courses(), &["id"]),
            (classes(), &["organisation_id", "id"]),
            (class_assignments(), &["course_id"]),
            (sessions(), &["course_run_id", "starts_at", "id"]),
            (participant_memberships(), &["organisation_id", "user_id"]),
            (enrolments(), &["course_run_id", "user_id"]),
            (attendance(), &["session_id", "user_id"]),
            (completion(), &["run_id", "user_id", "id"]),
            (attendance_evidence(), &["session_id", "id"]),
            (file_links(), &["run_id", "id"]),
        ] {
            let text = statement.to_string(PostgresQueryBuilder);
            let order = keys
                .iter()
                .map(|key| format!(r#""{key}" ASC"#))
                .collect::<Vec<_>>()
                .join(", ");
            assert!(text.ends_with(&order), "{text}");
            assert!(!text.contains('*') && !text.contains(" WHERE "), "{text}");
        }
    }

    #[test]
    fn file_categories_keep_both_sources_and_removed_links() {
        let text = file_links().to_string(PostgresQueryBuilder);
        let (resources, exams) = text.split_once(" UNION ALL ").unwrap();
        assert!(resources.contains("course_resources") && resources.contains(r#""category""#));
        assert!(exams.contains("course_exam_documents") && exams.contains("'exam'"));
        assert_eq!(text.matches("removed_at").count(), 2);
    }
}
