//! Personal data is bound to the current account or a visible profile.
//! Only the account owner receives email. Staff profile details require users.manage.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

mod account {
    use crate::{
        commands::{path, setting_uuid},
        reader_scope::{grant, lecturer},
    };
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    pub(super) fn profiles_account() -> SelectStatement {
        Query::select()
            .column(("a", "operational"))
            .expr_as(
                Func::cust("pg_catalog.to_jsonb").arg(Expr::col("p")),
                "profile",
            )
            .expr_as(c("u", "email").cast_as("text"), "email")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                c("p", "id").equals(("a", "id")),
            )
            .join_as(
                LeftJoin,
                ("auth", "users"),
                "u",
                c("u", "id").equals(("p", "id")),
            )
            .and_where(c("a", "operational").or(c("a", "guest")))
            .and_where(super::internal())
            .and_where(path().is_in(["/rpc/account_me", "/rpc/save_account_profile"]))
            .take()
    }

    pub(super) fn profiles_actor() -> SelectStatement {
        let client = Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take();
        Query::select()
            .column(("a", "id"))
            .expr_as(path(), "path")
            .expr_as(setting_uuid("luminovia.profile_user"), "target")
            .expr_as(Expr::exists(client), "client")
            .expr_as(grant("reviews.manage"), "moderator")
            .from_as(("private", "reader_identity"), "a")
            .and_where(c("a", "operational"))
            .and_where(super::internal())
            .take()
    }

    pub(super) fn profiles_welcome() -> SelectStatement {
        Query::select()
            .columns([("w", "step"), ("w", "status"), ("w", "version")])
            .from_as(("private", "profiles_actor"), "a")
            .join_as(
                LeftJoin,
                ("private", "welcome_progress"),
                "w",
                c("w", "user_id").equals(("a", "id")),
            )
            .and_where(
                c("a", "path").is_in(["/rpc/get_welcome_progress", "/rpc/save_welcome_progress"]),
            )
            .take()
    }

    pub(super) fn profiles_target() -> SelectStatement {
        let owner = c("a", "path")
            .eq("/rpc/own_profile_details")
            .and(c("p", "id").equals(("a", "id")));
        let requested = c("a", "path")
            .is_in(["/rpc/person_profile", "/rpc/profile_courses"])
            .and(c("p", "id").equals(("a", "target")));
        Query::select()
            .columns([
                ("p", "id"),
                ("a", "moderator"),
                ("a", "path"),
                ("a", "client"),
            ])
            .expr_as(lecturer(("p", "id")), "lecturer")
            .from_as(("private", "profiles_actor"), "a")
            .join_as(
                InnerJoin,
                ("private", "profile_people"),
                "p",
                owner.or(requested),
            )
            .take()
    }

    pub(super) fn profiles_details() -> SelectStatement {
        let blocked = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(c("b", "organisation_id").equals(("m", "organisation_id")))
                .and_where(c("b", "lecturer_id").equals(("jc", "lecturer_id")))
                .and_where(c("b", "blocked"))
                .take(),
        );
        let archived_run = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_runs"), "r")
                .and_where(c("r", "id").equals(("j", "course_run_id")))
                .and_where(c("r", "archived_at").is_not_null())
                .take(),
        );
        let active_booking = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "jc")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    c("j", "id")
                        .equals(("jc", "job_id"))
                        .and(c("j", "status").ne("archived")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "reader_job_owners"),
                    "o",
                    c("o", "job_id").equals(("j", "id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "dashboard_memberships"),
                    "m",
                    c("m", "organisation_id").equals(("o", "organisation_id")),
                )
                .and_where(c("jc", "lecturer_id").equals(("t", "id")))
                .and_where(c("jc", "status").eq("confirmed"))
                .and_where(archived_run.not())
                .and_where(blocked.not())
                .take(),
        );
        let cv_authorized = c("t", "path")
            .eq("/rpc/person_profile")
            .and(c("t", "lecturer"))
            .and(grant("users.manage").or(c("t", "client").and(active_booking)));
        let clean_current_version = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "document_versions"), "v")
                .and_where(c("v", "id").equals(("doc", "current_version_id")))
                .and_where(c("v", "document_id").equals(("doc", "id")))
                .and_where(c("v", "status").eq("clean"))
                .take(),
        );
        let fenced = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "learning_file_fences"), "f")
                .and_where(c("f", "id").equals(("doc", "id")))
                .take(),
        );
        let support = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "support_attachments"), "sa")
                .and_where(c("sa", "document_id").equals(("doc", "id")))
                .take(),
        );
        let latest_cv = Query::select()
            .expr_as(c("doc", "id"), "cv_id")
            .expr_as(c("doc", "current_version_id"), "cv_version_id")
            .expr_as(c("doc", "original_name"), "cv_name")
            .from_as(("public", "documents"), "doc")
            .and_where(cv_authorized)
            .and_where(c("doc", "owner_id").equals(("t", "id")))
            .and_where(c("doc", "scope").eq("personal"))
            .and_where(c("doc", "kind").eq("cv"))
            .and_where(c("doc", "status").eq("clean"))
            .and_where(c("doc", "deleted_at").is_null())
            .and_where(c("doc", "current_version_id").is_not_null())
            .and_where(clean_current_version)
            .and_where(fenced.not())
            .and_where(support.not())
            .order_by(("doc", "created_at"), sea_query::Order::Desc)
            .order_by(("doc", "id"), sea_query::Order::Desc)
            .limit(1)
            .take();
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "lecturer"),
                ("t", "moderator"),
                ("p", "luminovia_user_id"),
                ("p", "display_name"),
                ("p", "bio_de"),
                ("p", "bio_en"),
                ("p", "time_zone"),
                ("d", "country"),
                ("d", "teaching_experience"),
                ("d", "languages"),
                ("d", "labels"),
                ("cv", "cv_id"),
                ("cv", "cv_version_id"),
                ("cv", "cv_name"),
            ])
            .from_as(("private", "profiles_target"), "t")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                c("p", "id").equals(("t", "id")).and(c("p", "active")),
            )
            .join_as(
                LeftJoin,
                ("public", "profile_details"),
                "d",
                c("d", "user_id").equals(("p", "id")),
            )
            .join_lateral(LeftJoin, latest_cv, "cv", Expr::val(true))
            .and_where(c("t", "path").is_in(["/rpc/person_profile", "/rpc/own_profile_details"]))
            .take()
    }

    #[test]
    fn email_is_scoped_to_the_reader_account() {
        let account = profiles_account().to_string(sea_query::PostgresQueryBuilder);
        assert!(account.contains(r#""p"."id" = "a"."id""#));
        assert!(account.contains(r#""u"."id" = "p"."id""#));
        assert!(account.contains(r#"AS "email""#));
        assert!(account.contains("/rpc/account_me") && account.contains("reader_installation"));
        let details = profiles_details().to_string(sea_query::PostgresQueryBuilder);
        assert!(!details.contains("email"));
        for guard in [
            "cv_id",
            "cv_version_id",
            "cv_name",
            "users.manage",
            "dashboard_memberships",
            "reader_job_owners",
            "company_lecturer_blocks",
            "job_claims",
            "learning_file_fences",
            "support_attachments",
        ] {
            assert!(details.contains(guard), "missing {guard} in {details}");
        }
        let certs = profiles_certificates().to_string(sea_query::PostgresQueryBuilder);
        for guard in [
            "certificate",
            "users.manage",
            "dashboard_memberships",
            "company_lecturer_blocks",
            "learning_file_fences",
            "support_attachments",
        ] {
            assert!(certs.contains(guard), "missing {guard} in {certs}");
        }
        let managed = profiles_managed_target().to_string(sea_query::PostgresQueryBuilder);
        for guard in [
            "/rpc/managed_profile_details",
            "/rpc/save_managed_profile_details",
            "users.manage",
            "profile_details",
            "owner",
            "management",
        ] {
            assert!(managed.contains(guard), "missing {guard} in {managed}");
        }
    }

    fn target_has_role(roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "ur")
                .and_where(c("ur", "user_id").equals(("p", "id")))
                .and_where(c("ur", "role").is_in(roles.iter().copied()))
                .take(),
        )
    }

    fn actor_has_role(role: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq(role))
                .take(),
        )
    }

    pub(super) fn profiles_certificates() -> SelectStatement {
        let blocked = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(c("b", "organisation_id").equals(("m", "organisation_id")))
                .and_where(c("b", "lecturer_id").equals(("jc", "lecturer_id")))
                .and_where(c("b", "blocked"))
                .take(),
        );
        let archived_run = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_runs"), "r")
                .and_where(c("r", "id").equals(("j", "course_run_id")))
                .and_where(c("r", "archived_at").is_not_null())
                .take(),
        );
        let active_booking = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "jc")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    c("j", "id")
                        .equals(("jc", "job_id"))
                        .and(c("j", "status").ne("archived")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "reader_job_owners"),
                    "o",
                    c("o", "job_id").equals(("j", "id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "dashboard_memberships"),
                    "m",
                    c("m", "organisation_id").equals(("o", "organisation_id")),
                )
                .and_where(c("jc", "lecturer_id").equals(("t", "id")))
                .and_where(c("jc", "status").eq("confirmed"))
                .and_where(archived_run.not())
                .and_where(blocked.not())
                .take(),
        );
        let clean_current_version = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "document_versions"), "v")
                .and_where(c("v", "id").equals(("doc", "current_version_id")))
                .and_where(c("v", "document_id").equals(("doc", "id")))
                .and_where(c("v", "status").eq("clean"))
                .take(),
        );
        let fenced = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "learning_file_fences"), "f")
                .and_where(c("f", "id").equals(("doc", "id")))
                .take(),
        );
        let support = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "support_attachments"), "sa")
                .and_where(c("sa", "document_id").equals(("doc", "id")))
                .take(),
        );
        Query::select()
            .columns([
                ("doc", "id"),
                ("doc", "current_version_id"),
                ("doc", "original_name"),
                ("doc", "status"),
                ("doc", "created_at"),
            ])
            .from_as(("private", "profiles_target"), "t")
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "doc",
                c("doc", "owner_id").equals(("t", "id")),
            )
            .and_where(c("t", "path").eq("/rpc/person_profile"))
            .and_where(c("t", "lecturer"))
            .and_where(grant("users.manage").or(c("t", "client").and(active_booking)))
            .and_where(c("doc", "scope").eq("personal"))
            .and_where(c("doc", "kind").eq("certificate"))
            .and_where(c("doc", "status").eq("clean"))
            .and_where(c("doc", "deleted_at").is_null())
            .and_where(c("doc", "current_version_id").is_not_null())
            .and_where(clean_current_version)
            .and_where(fenced.not())
            .and_where(support.not())
            .order_by(("doc", "created_at"), sea_query::Order::Desc)
            .order_by(("doc", "id"), sea_query::Order::Desc)
            .take()
    }

    pub(super) fn profiles_managed_target() -> SelectStatement {
        let hierarchy = actor_has_role("owner")
            .or(actor_has_role("admin").and(target_has_role(&["owner"]).not()))
            .or(actor_has_role("management")
                .and(target_has_role(&["owner", "admin", "management"]).not()));
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "display_name"),
                ("p", "bio_de"),
                ("p", "bio_en"),
                ("p", "phone"),
                ("p", "time_zone"),
                ("p", "locale"),
                ("d", "country"),
                ("d", "teaching_experience"),
                ("d", "languages"),
                ("d", "labels"),
            ])
            .from_as(("private", "profiles_actor"), "a")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                c("p", "id")
                    .equals(("a", "target"))
                    .and(c("p", "id").ne(c("a", "id"))),
            )
            .join_as(
                LeftJoin,
                ("public", "profile_details"),
                "d",
                c("d", "user_id").equals(("p", "id")),
            )
            .and_where(c("a", "path").is_in([
                "/rpc/managed_profile_details",
                "/rpc/save_managed_profile_details",
            ]))
            .and_where(grant("users.manage"))
            .and_where(hierarchy)
            .take()
    }
}
mod delivery {
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    fn lecturer_route() -> Expr {
        c("p", "lecturer")
            .and(c("p", "path").is_in(["/rpc/person_profile", "/rpc/own_profile_details"]))
    }

    pub(super) fn profiles_delivery() -> SelectStatement {
        let now = || Func::cust("pg_catalog.now");
        let existing = Query::select()
            .expr(1)
            .from_as(("private", "delivery_records"), "r")
            .and_where(c("r", "session_id").equals(("t", "session_id")))
            .take();
        let timesheets = Query::select()
            .columns([("t", "starts_at"), ("t", "ends_at"), ("t", "break_minutes")])
            .from_as(("private", "teaching_timesheets"), "t")
            .join_as(
                InnerJoin,
                ("private", "profiles_target"),
                "p",
                c("p", "id").equals(("t", "lecturer_id")),
            )
            .and_where(lecturer_route())
            .and_where(c("t", "state").eq("approved"))
            .and_where(c("t", "ends_at").lte(now()))
            .and_where(Expr::exists(existing).not())
            .take();
        Query::select()
            .expr_as(c("s", "actual_start"), "starts_at")
            .expr_as(c("s", "actual_end"), "ends_at")
            .column(("t", "break_minutes"))
            .from_as(("private", "profiles_target"), "p")
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "a",
                c("p", "id").equals(("a", "lecturer_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "delivery_records"),
                "r",
                c("r", "session_id")
                    .equals(("a", "id"))
                    .and(c("r", "status").eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("private", "delivery_submissions"),
                "s",
                c("s", "id")
                    .equals(("r", "latest_submission_id"))
                    .and(c("s", "session_id").equals(("a", "id")))
                    .and(c("s", "lecturer_id").equals(("a", "lecturer_id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "teaching_timesheets"),
                "t",
                c("t", "session_id")
                    .equals(("a", "id"))
                    .and(c("t", "lecturer_id").equals(("a", "lecturer_id")))
                    .and(c("t", "state").eq("approved"))
                    .and(c("t", "starts_at").equals(("s", "actual_start")))
                    .and(c("t", "ends_at").equals(("s", "actual_end"))),
            )
            .and_where(lecturer_route())
            .and_where(c("s", "actual_end").lte(now()))
            .union(UnionType::All, timesheets)
            .take()
    }

    #[test]
    fn delivery_preserves_the_timesheet_fallback_and_exact_submission() {
        let sql = profiles_delivery().to_string(sea_query::PostgresQueryBuilder);
        assert_eq!(sql.matches("UNION ALL").count(), 1);
        assert_eq!(sql.matches("pg_catalog.now()").count(), 2);
        assert!(sql.contains(r#""s"."id" = "r"."latest_submission_id""#));
        assert!(sql.contains(r#""r"."session_id" = "t"."session_id""#));
    }
}
mod directory {
    //! Typed session directory projections.
    use crate::{commands::path, reader_scope::grant};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn directory_roles() -> SelectStatement {
        Query::select()
            .columns([("u", "user_id"), ("u", "role")])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("a", "id")),
            )
            .and_where(path().is_in(["/rpc/session_directory", "/rpc/portal_bootstrap"]))
            .and_where(
                Expr::col(("a", "operational"))
                    .or(Expr::col(("a", "guest")))
                    .or(Expr::col(("a", "participant"))),
            )
            .take()
    }

    pub(super) fn directory_people() -> SelectStatement {
        let self_visible = Expr::col(("p", "id")).equals(("a", "id")).and(
            Expr::col(("a", "operational"))
                .or(Expr::col(("a", "guest")))
                .or(Expr::col(("a", "participant"))),
        );
        let staff_visible = Expr::col(("a", "operational")).and(grant("users.manage"));
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "luminovia_user_id"),
                ("p", "display_name"),
                ("p", "bio_de"),
                ("p", "bio_en"),
                ("p", "phone"),
                ("p", "time_zone"),
                ("p", "locale"),
                ("p", "active"),
            ])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("public", "profiles"),
                "p",
                Expr::val(true),
            )
            .and_where(path().eq("/rpc/session_directory"))
            .and_where(self_visible.or(staff_visible))
            .take()
    }

    pub(super) fn directory_skills() -> SelectStatement {
        Query::select()
            .columns([
                ("t", "user_id"),
                ("t", "topic_id"),
                ("t", "verified"),
                ("t", "valid_until"),
            ])
            .from_as(("public", "lecturer_topics"), "t")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_identity"),
                "a",
                Expr::val(true),
            )
            .and_where(path().eq("/rpc/session_directory"))
            .and_where(Expr::col(("a", "operational")))
            .and_where(
                Expr::col(("t", "user_id"))
                    .equals(("a", "id"))
                    .or(grant("qualifications.verify")),
            )
            .take()
    }

    pub(super) fn directory_topics() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "label_de",
                "label_en",
                "kind",
                "parent_id",
                "aliases",
                "archived_at",
                "version",
                "description_de",
                "description_en",
            ])
            .from(("public", "topics"))
            .and_where(path().eq("/rpc/session_directory"))
            .and_where(Expr::exists(
                one("private", "reader_identity", "a")
                    .and_where(Expr::col(("a", "operational")))
                    .take(),
            ))
            .take()
    }

    #[test]
    fn directory_views_keep_route_and_actor_permissions() {
        use sea_query::PostgresQueryBuilder;
        let roles = directory_roles().to_string(PostgresQueryBuilder);
        let people = directory_people().to_string(PostgresQueryBuilder);
        let skills = directory_skills().to_string(PostgresQueryBuilder);
        let topics = directory_topics().to_string(PostgresQueryBuilder);
        for sql in [&roles, &people, &skills, &topics] {
            assert!(sql.contains("/rpc/session_directory"));
        }
        assert!(roles.contains("/rpc/portal_bootstrap"));
        assert!(roles.contains("guest") && roles.contains("participant"));
        assert!(people.contains("users.manage") && people.contains("bio_de"));
        assert!(skills.contains("qualifications.verify") && skills.contains("valid_until"));
        assert!(topics.contains("description_de") && topics.contains("reader_identity"));
    }
}
mod learning {
    //! Learning topic and course facts for visible profile routes.
    use crate::{commands::uid, reader_scope};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    pub(super) fn profiles_topics() -> SelectStatement {
        let client_visible = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "dashboard_memberships"))
                .take(),
        )
        .and(Func::coalesce([
            Expr::col(("v", "topics_visible")),
            Expr::val(true),
        ]));
        let allowed = Expr::col(("a", "id")).eq(uid()).or(Expr::case(
            Expr::col(("a", "client")),
            client_visible,
        )
        .finally(reader_scope::grant("qualifications.verify")));
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "label_de"),
                ("t", "label_en"),
                ("t", "kind"),
                ("l", "verified"),
                ("l", "valid_until"),
            ])
            .from_as(("private", "profiles_target"), "a")
            .join_as(
                InnerJoin,
                ("public", "lecturer_topics"),
                "l",
                Expr::col(("l", "user_id")).equals(("a", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("l", "topic_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "staff_contact_visibility"),
                "v",
                Expr::col(("v", "user_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("a", "path")).eq("/rpc/person_profile"))
            .and_where(allowed)
            .take()
    }

    pub(super) fn profiles_courses() -> SelectStatement {
        let course_manager = reader_scope::grant("courses.manage");
        let enrollment = Expr::col(("e", "user_id")).is_not_null();
        let can_open_lecturer = reader_scope::teaching_role()
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "jobs"), "h")
                    .join_as(
                        InnerJoin,
                        ("public", "job_claims"),
                        "k",
                        Expr::col(("k", "job_id")).equals(("h", "id")),
                    )
                    .and_where(Expr::col(("h", "course_run_id")).equals(("r", "id")))
                    .and_where(Expr::col(("k", "lecturer_id")).eq(uid()))
                    .and_where(Expr::col(("k", "status")).eq("confirmed"))
                    .take(),
            ))
            .and(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "company_lecturer_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .and_where(Expr::col(("b", "lecturer_id")).eq(uid()))
                        .and_where(Expr::col(("b", "blocked")))
                        .take(),
                )
                .not(),
            );
        let can_open = enrollment
            .clone()
            .or(course_manager)
            .or(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "reader_lms_clients"), "x")
                    .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ))
            .or(can_open_lecturer);
        let client_access = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let participant_access = enrollment
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "reader_roles"))
                    .and_where(Expr::col("role").eq("participant"))
                    .take(),
            ))
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "company_participant_memberships"), "m")
                    .and_where(Expr::col(("m", "user_id")).eq(uid()))
                    .and_where(Expr::col(("m", "status")).eq("active"))
                    .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ));
        let management = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").is_in(["jobs.manage", "courses.manage"]))
                .take(),
        );
        let other_access = Expr::col(("a", "moderator"))
            .or(management)
            .or(participant_access);

        Query::select()
            .columns([
                ("r", "id"),
                ("r", "template_id"),
                ("t", "title"),
                ("r", "time_zone"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .expr_as(can_open, "can_open")
            .from_as(("private", "profiles_target"), "a")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "lecturer_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "id")),
            )
            .join_as(
                LeftJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "user_id")).eq(uid()))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .and_where(Expr::col(("a", "path")).eq("/rpc/profile_courses"))
            .and_where(
                Expr::col(("a", "id")).eq(uid()).or(Expr::case(
                    Expr::col(("a", "client")),
                    client_access,
                )
                .finally(other_access)),
            )
            .take()
    }

    pub(super) fn profiles_course_topics() -> SelectStatement {
        let courses = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "profiles_courses"), "r")
                .and_where(Expr::col(("r", "template_id")).equals(("c", "template_id")))
                .take(),
        );
        Query::select()
            .columns([("c", "template_id"), ("t", "id")])
            .from_as(("public", "course_template_topics"), "c")
            .join_as(
                InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("c", "topic_id")),
            )
            .and_where(courses)
            .take()
    }

    #[test]
    fn profile_learning_views_keep_route_access_and_projection_order() {
        use sea_query::PostgresQueryBuilder;
        let topics = profiles_topics().to_string(PostgresQueryBuilder);
        let courses = profiles_courses().to_string(PostgresQueryBuilder);
        let course_topics = profiles_course_topics().to_string(PostgresQueryBuilder);
        assert!(topics.contains("/rpc/person_profile"));
        assert!(topics.contains("qualifications.verify"));
        assert!(topics.contains("topics_visible"));
        assert!(courses.contains("/rpc/profile_courses"));
        assert!(courses.contains("company_lecturer_blocks"));
        assert!(!courses.contains("profile_premium"));
        assert!(courses.contains("courses.manage"));
        assert!(course_topics.contains("profiles_courses"));
        assert!(
            course_topics.find(r#""c"."template_id""#).unwrap()
                < course_topics.find(r#""t"."id""#).unwrap()
        );
    }
}
mod write {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn actor_path(pathname: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "profiles_actor"))
                .and_where(Expr::col("path").eq(pathname))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
        "profiles_write_",
        actor_path("/rpc/save_profile_details"),
        &[
            (
                "details",
                "user_id,country,languages,teaching_experience,labels,updated_at",
                "public.profile_details",
                Expr::col("user_id").eq(uid()),
                "select,insert(user_id,country,languages,teaching_experience,labels),update(country,languages,teaching_experience,labels,updated_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("resource_id").eq(uid()))
                    .and(Expr::col("action").eq("profile.details.saved")),
                "insert",
            ),
        ],
    )?;
        c.install_built(
            "profiles_write_",
            actor_path("/rpc/save_welcome_progress"),
            &[(
                "welcome",
                "user_id,step,status,version,updated_at",
                "private.welcome_progress",
                Expr::col("user_id").eq(uid()),
                "select,insert(user_id,step,status,version),update(step,status,version,updated_at)",
            )],
        )?;
        let profile_access = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "profiles_account"))
                .take(),
        );
        c.install_built(
            "profiles_write_",
            path().eq("/rpc/save_account_profile").and(profile_access),
            &[(
                "account",
                "id,display_name,bio_de,bio_en,phone,time_zone,locale",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(display_name,bio_de,bio_en,phone,time_zone,locale)",
            )],
        )?;
        let managed_target = Query::select()
            .column("id")
            .from(("private", "profiles_managed_target"))
            .take();
        c.install_built(
            "profiles_managed_",
            actor_path("/rpc/save_managed_profile_details").and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "profiles_managed_target"))
                    .take(),
            )),
            &[
                (
                    "account",
                    "id,display_name,bio_de,bio_en,phone,time_zone,locale",
                    "public.profiles",
                    Expr::col("id").in_subquery(managed_target.clone()),
                    "select,update(display_name,bio_de,bio_en,phone,time_zone,locale)",
                ),
                (
                    "details",
                    "user_id,country,languages,teaching_experience,labels,updated_at",
                    "public.profile_details",
                    Expr::col("user_id").in_subquery(managed_target.clone()),
                    "select,insert(user_id,country,languages,teaching_experience,labels),update(country,languages,teaching_experience,labels,updated_at)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("resource_id").in_subquery(managed_target))
                        .and(Expr::col("action").eq("account.profile_details_updated")),
                    "insert",
                ),
            ],
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn profile_write_commands_keep_exact_path_and_owner_gates() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for path in [
                "/rpc/save_profile_details",
                "/rpc/save_welcome_progress",
                "/rpc/save_account_profile",
                "/rpc/save_managed_profile_details",
            ] {
                assert!(sql.contains(path));
            }
            assert!(sql.contains("profile.details.saved"));
            assert!(sql.contains("account.profile_details_updated"));
            assert!(sql.contains("profiles_managed_target"));
            assert!(
                sql.contains("update(country,languages,teaching_experience,labels,updated_at)")
            );
            assert!(sql.contains("update(step,status,version,updated_at)"));
            assert!(sql.contains("update(display_name,bio_de,bio_en,phone,time_zone,locale)"));
            assert!(sql.contains("profiles_account"));
        }
    }
}
fn internal() -> Expr {
    Expr::from(
        Query::select()
            .expr(Expr::col("edition").eq("internal"))
            .from(("private", "reader_installation"))
            .take(),
    )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("directory_roles", directory::directory_roles()),
    built_view!("directory_people", directory::directory_people()),
    built_view!("directory_skills", directory::directory_skills()),
    built_view!("directory_topics", directory::directory_topics()),
    built_view!("profiles_account", account::profiles_account()),
    built_view!("profiles_actor", account::profiles_actor()),
    built_view!("profiles_welcome", account::profiles_welcome()),
    built_view!("profiles_target", account::profiles_target()),
    built_view!("profiles_details", account::profiles_details()),
    built_view!("profiles_certificates", account::profiles_certificates()),
    built_view!(
        "profiles_managed_target",
        account::profiles_managed_target()
    ),
    built_view!("profiles_topics", learning::profiles_topics()),
    built_view!("profiles_delivery", delivery::profiles_delivery()),
    built_view!("profiles_courses", learning::profiles_courses()),
    built_view!("profiles_course_topics", learning::profiles_course_topics()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
