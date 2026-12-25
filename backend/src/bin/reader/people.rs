//! Staff directory and rating projections.
use super::{Projection, commands::Commands};
use crate::commands::{member, path, uid};
use sea_query::{Expr, ExprTrait};
use std::io::{self, Write};

mod queries {
    use crate::commands::{path, scalar_field, setting_uuid, uid};
    use crate::reader_scope::{any_role, grant, role};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn person_role(role: &'static str, person: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).eq(person))
                .and_where(Expr::col(("u", "role")).eq(role))
                .take(),
        )
    }

    fn reader_history(client: Expr, lecturer: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_chat_history"), "h")
                .and_where(Expr::col(("h", "client_id")).eq(client))
                .and_where(Expr::col(("h", "lecturer_id")).eq(lecturer))
                .take(),
        )
    }

    pub(super) fn people_staff() -> SelectStatement {
        let privileged_role = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "lecturer",
                "senior_lecturer",
                "admin",
                "owner",
                "management",
            ]))
            .take();
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "luminovia_user_id"),
                ("p", "display_name"),
                ("p", "bio_de"),
                ("p", "bio_en"),
                ("p", "time_zone"),
                ("d", "country"),
                ("d", "languages"),
                ("d", "labels"),
            ])
            .from_as(("private", "profile_people"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "profile_details"),
                "d",
                Expr::col(("d", "user_id")).equals(("p", "id")),
            )
            .and_where(scalar_field("reader_identity", "operational"))
            .and_where(path().is_in(["/rpc/people_directory", "/rpc/person_contact"]))
            .and_where(Expr::exists(privileged_role))
            .take()
    }

    pub(super) fn people_contacts() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .expr_as(
                Expr::case(Expr::col(("v", "email_visible")), Expr::col(("u", "email"))),
                "email",
            )
            .expr_as(
                Expr::case(Expr::col(("v", "phone_visible")), Expr::col(("p", "phone"))),
                "phone",
            )
            .from_as(("private", "people_staff"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "staff_contact_visibility"),
                "v",
                Expr::col(("v", "user_id")).equals(("s", "id")),
            )
            .and_where(path().eq("/rpc/person_contact"))
            .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.people_user")))
            .and_where(any_role(&[
                "lecturer",
                "senior_lecturer",
                "admin",
                "owner",
                "management",
            ]))
            .take()
    }

    pub(super) fn people_topics() -> SelectStatement {
        let client = role("client");
        let topic_visibility = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "dashboard_memberships"))
                .take(),
        )
        .and(
            Expr::col(("v", "topics_visible"))
                .is_null()
                .or(Expr::col(("v", "topics_visible"))),
        );
        let access = Expr::col(("s", "id"))
            .eq(uid())
            .or(Expr::case(client, topic_visibility).finally(grant("qualifications.verify")));
        Query::select()
            .expr_as(Expr::col(("s", "id")), "user_id")
            .columns([
                ("t", "id"),
                ("t", "label_de"),
                ("t", "label_en"),
                ("t", "kind"),
                ("l", "verified"),
                ("l", "valid_until"),
            ])
            .from_as(("private", "people_staff"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "lecturer_topics"),
                "l",
                Expr::col(("l", "user_id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("l", "topic_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "staff_contact_visibility"),
                "v",
                Expr::col(("v", "user_id")).equals(("s", "id")),
            )
            .and_where(path().eq("/rpc/people_directory"))
            .and_where(access)
            .take()
    }

    pub(super) fn people_scores() -> SelectStatement {
        let client_access = Expr::case(Expr::col("client"), Expr::col("member"))
            .finally(Expr::col("staff").or(Expr::col("participant")));
        Query::select()
            .columns([
                ("profile_reviews", "lecturer_id"),
                ("profile_reviews", "rating"),
            ])
            .from(("private", "profile_reviews"))
            .and_where(path().eq("/rpc/people_directory"))
            .and_where(Expr::col("premium"))
            .and_where(Expr::col("own_profile").or(client_access))
            .and_where(Expr::col("status").eq("completed"))
            .and_where(Expr::col("deleted_at").is_null())
            .take()
    }

    pub(super) fn people_rating_actor() -> SelectStatement {
        Query::select()
            .columns([("i", "id"), ("i", "operational"), ("i", "participant")])
            .expr_as(setting_uuid("luminovia.people_user"), "target")
            .from_as(("private", "reader_identity"), "i")
            .and_where(Expr::col(("i", "operational")).or(Expr::col(("i", "participant"))))
            .and_where(scalar_field("reader_installation", "edition").eq("internal"))
            .and_where(path().is_in(["/rpc/person_rating", "/rpc/save_person_rating"]))
            .take()
    }

    pub(super) fn people_rateable() -> SelectStatement {
        let profile_person = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "profile_people"), "x")
            .and_where(Expr::col(("x", "id")).equals(("p", "id")))
            .take();
        let chat_peer = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_peers"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_peers"),
                "n",
                Expr::col(("n", "room_id")).equals(("m", "room_id")),
            )
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("n", "user_id")).equals(("p", "id")))
            .take();
        let operational_rateable = Expr::exists(profile_person).or(Expr::case(
            role("client"),
            person_role("client", Expr::col(("p", "id")))
                .not()
                .and(reader_history(
                    Expr::col(("a", "id")),
                    Expr::col(("p", "id")),
                )),
        )
        .case(
            person_role("client", Expr::col(("p", "id"))),
            reader_history(Expr::col(("p", "id")), Expr::col(("a", "id"))),
        )
        .finally(Expr::exists(chat_peer)));
        let target_peers = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_peers"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("n", "room_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "user_id")).equals(("a", "id")))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .and_where(Expr::col(("n", "user_id")).equals(("p", "id")))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_task_rooms"), "t")
                        .and_where(Expr::col(("t", "id")).equals(("r", "id")))
                        .take(),
                )
                .and(Expr::col(("a", "operational")))
                .or(Expr::col(("a", "participant")).and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_chat_peers"), "own")
                        .and_where(Expr::col(("own", "user_id")).equals(("a", "id")))
                        .and_where(Expr::col(("own", "room_id")).equals(("r", "id")))
                        .take(),
                ))),
            )
            .take();
        Query::select()
            .column(("p", "id"))
            .from_as(("private", "people_rating_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("p", "active")))
                    .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id")))),
            )
            .and_where(
                Expr::col(("a", "operational"))
                    .and(operational_rateable)
                    .or(Expr::exists(target_peers)),
            )
            .take()
    }

    pub(super) fn people_received() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "stars"),
                ("r", "comment"),
                ("r", "updated_at"),
            ])
            .from_as(("private", "person_ratings"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "people_rating_actor"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("r", "person_id"))
                    .and(Expr::col(("a", "target")).equals(("a", "id"))),
            )
            .and_where(path().eq("/rpc/person_rating"))
            .order_by(("r", "updated_at"), sea_query::Order::Desc)
            .order_by(("r", "id"), sea_query::Order::Desc)
            .limit(30)
            .take()
    }

    pub(super) fn people_authored() -> SelectStatement {
        Query::select()
            .columns([("r", "stars"), ("r", "comment")])
            .from_as(("private", "person_ratings"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "people_rateable"),
                "p",
                Expr::col(("p", "id")).equals(("r", "person_id")),
            )
            .and_where(Expr::col(("r", "author_id")).eq(uid()))
            .take()
    }

    pub(super) fn people_company() -> SelectStatement {
        let operations = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "d")
            .and_where(Expr::col(("d", "kind")).eq("organisation"))
            .and_where(Expr::col(("d", "target_id")).equals(("c", "id")))
            .take();
        Query::select()
            .column(("c", "id"))
            .from_as(("private", "learning_clients"), "c")
            .and_where(path().eq("/rpc/course_instructor_rating_overview"))
            .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.people_company")))
            .and_where(Expr::exists(operations).not())
            .take()
    }

    pub(super) fn people_instructor_scores() -> SelectStatement {
        let current_sessions = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_sessions"), "s")
                .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
                .and_where(
                    Expr::col(("s", "ends_at")).gte(Func::cust("pg_catalog.statement_timestamp")),
                )
                .take(),
        );
        let completed_sessions = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_sessions"), "s")
                .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("s", "ends_at")).is_not_null())
                .take(),
        );
        let teachers = Query::select()
            .columns([("t", "run_id"), ("t", "id"), ("t", "display_name")])
            .distinct()
            .from_as(("private", "people_company"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "evaluation_courses"),
                "r",
                Expr::col(("r", "organisation_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("r", "manager")).or(Expr::col(("r", "client")))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "evaluation_lecturers"),
                "t",
                Expr::col(("t", "run_id")).equals(("r", "id")),
            )
            .and_where(completed_sessions)
            .and_where(current_sessions.not())
            .take();
        Query::select()
            .columns([("a", "id"), ("a", "display_name"), ("e", "score")])
            .from_subquery(teachers, "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_evaluations"),
                "e",
                Expr::col(("e", "run_id"))
                    .equals(("a", "run_id"))
                    .and(Expr::col(("e", "subject_id")).equals(("a", "id")))
                    .and(Expr::col(("e", "subject_kind")).eq("lecturer"))
                    .and(Expr::col(("e", "rater_role")).is_in(["learner", "company"])),
            )
            .take()
    }

    /// Never expose account or agreement facts to a public profile or contact read.
    pub(super) fn people_readiness() -> SelectStatement {
        let (exempt, cv) = crate::allocation::lecturer_requirements();
        // An existing account may already be verified when invited. Compare
        // against the latest sent request without returning any timestamps.
        let confirmed_after_invite = Expr::from(
            Query::select()
                .expr(Expr::col(("u", "email_confirmed_at")).is_not_null().and(
                    Expr::col(("u", "email_confirmed_at")).gte(Expr::col(("i", "created_at"))),
                ))
                .from_as(("public", "invitation_requests"), "i")
                .and_where(Expr::col(("i", "auth_user_id")).equals(("p", "id")))
                .and_where(Expr::col(("i", "status")).eq("sent"))
                .order_by(("i", "created_at"), sea_query::Order::Desc)
                .limit(1)
                .take(),
        );
        let pending = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "account_password_setup"), "pw")
                .and_where(Expr::col(("pw", "user_id")).equals(("p", "id")))
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("p", "id")), "user_id")
            .expr_as(confirmed_after_invite, "confirmed_after_invite")
            .expr_as(
                Expr::col(("u", "email_confirmed_at")).is_not_null(),
                "confirmed",
            )
            .expr_as(pending, "pending")
            .expr_as(exempt, "exempt")
            .expr_as(cv, "cv")
            .expr_as(person_role("admin", Expr::col(("p", "id"))), "admin")
            .columns([
                ("c", "id"),
                ("c", "parent_contract_id"),
                ("c", "version"),
                ("c", "status"),
                ("c", "effective_from"),
                ("c", "expires_at"),
                ("c", "revoked_at"),
            ])
            .from_as(("private", "people_staff"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "contracts"),
                "c",
                Expr::col(("c", "user_id")).equals(("p", "id")),
            )
            .and_where(path().eq("/rpc/people_directory"))
            .and_where(any_role(&["admin", "owner", "management"]))
            .and_where(grant("users.manage"))
            .and_where(grant("contracts.read"))
            .and_where(
                person_role("lecturer", Expr::col(("p", "id")))
                    .or(person_role("senior_lecturer", Expr::col(("p", "id")))),
            )
            .take()
    }
}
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
        assert!(sql.contains(r#""author_id" = (SELECT auth.uid())"#));
        assert!(sql.contains("insert(author_id,person_id,stars,comment)"));
        assert!(sql.contains("update(stars,comment,updated_at)"));
    }
}
