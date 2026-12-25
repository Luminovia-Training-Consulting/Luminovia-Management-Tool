//! Separate private appointment and global calendar permissions. Subscription
//! digests are exposed only on the owner-bound command connection.
use super::{Projection, commands::Commands};
mod access {
    use crate::commands::scalar_field;
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn planner_access() -> SelectStatement {
        Query::select()
            .columns([("p", "id"), ("p", "staff")])
            .expr_as(grant("courses.manage"), "manager")
            .from_as(("private", "personal_capabilities"), "p")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .take()
    }

    pub(super) fn planner_links() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "label",
                "include_private",
                "expires_at",
                "revoked_at",
                "version",
                "created_at",
            ])
            .from(("private", "calendar_subscriptions"))
            .and_where(Expr::col("user_id").eq(scalar_field("planner_access", "id")))
            .take()
    }
}
mod facts {
    //! Personal, assigned and global calendar projections.
    use crate::commands::{path, scalar_field};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn planner_personal() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "title",
                "description",
                "starts_at",
                "ends_at",
                "time_zone",
                "meeting_url",
                "edit_version",
                "user_id",
                "recurrence_series_id",
            ])
            .from(("public", "personal_events"))
            .and_where(Expr::col("user_id").eq(scalar_field("planner_access", "id")))
            .take()
    }
    pub(super) fn planner_slots() -> SelectStatement {
        let calendar_path = path().is_in([
            "/rpc/personal_calendar_window",
            "/rpc/calendar_assignment_start",
        ]);
        let own_slot = Expr::col(("s", "lecturer_id")).equals(("a", "id"));
        let company_slot = calendar_path.and(super::scope::company_job(Expr::col(("c", "job_id"))));
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "lecturer_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("c", "job_id"),
                ("s", "claim_id"),
            ])
            .expr_as(Expr::col(("m", "title")), "job_title")
            .column(("m", "course_run_id"))
            .columns([
                ("m", "organisation_id"),
                ("m", "organisation_name"),
                ("m", "customer_name_fallback"),
            ])
            .from_as(("private", "planner_access"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "claim_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("s", "lecturer_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "planner_metadata"),
                "m",
                Expr::col(("m", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("s", "released_at")).is_null())
            .and_where(own_slot.or(company_slot))
            .and_where(path().is_in([
                "/rpc/personal_calendar_window",
                "/rpc/calendar_assignment_start",
                "/rpc/my_job_allocation",
                "/rpc/assignment_case_rows",
            ]))
            .take()
    }
    pub(super) fn planner_assigned() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("j", "title"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("j", "time_zone"),
            ])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "planner_access"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("a", "id")).equals(("s", "lecturer_id"))),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("s", "released_at")).is_null())
            .take()
    }
    pub(super) fn planner_reserved() -> SelectStatement {
        Query::select()
            .columns(["starts_at", "ends_at"])
            .from_as(("public", "assignment_sessions"), "s")
            .and_where(Expr::col(("s", "lecturer_id")).eq(scalar_field("planner_access", "id")))
            .and_where(Expr::col(("s", "released_at")).is_null())
            .take()
    }
    pub(super) fn planner_global() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "title"),
                ("e", "description"),
                ("e", "starts_at"),
                ("e", "ends_at"),
                ("e", "time_zone"),
                ("e", "link_url"),
                ("e", "published"),
                ("e", "archived_at"),
                ("e", "version"),
                ("e", "updated_at"),
            ])
            .from_as(("public", "global_events"), "e")
            .join_as(
                JoinType::CrossJoin,
                ("private", "planner_access"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "manager"))
                    .or(Expr::col(("e", "published"))
                        .and(Expr::col(("e", "archived_at")).is_null())),
            )
            .take()
    }
}
mod scope {
    use crate::commands::{path, scalar_field, uid};
    use crate::reader_scope::{grant, operational, role};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn company_job(job_id: Expr) -> Expr {
        role("client").and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_job_owners"), "owner")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "dashboard_memberships"),
                    "dm",
                    Expr::col(("dm", "organisation_id")).equals(("owner", "organisation_id")),
                )
                .and_where(Expr::col(("owner", "job_id")).eq(job_id))
                .take(),
        ))
    }

    pub(super) fn planner_runs() -> SelectStatement {
        let confirmed_run = || {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "jobs"), "j")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        Expr::col(("c", "job_id")).equals(("j", "id")),
                    )
                    .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
                    .and_where(Expr::col(("c", "status")).eq("confirmed"))
                    .take(),
            )
        };
        let is_manager = grant("courses.manage");
        let allowed_path = || path().eq("/rpc/calendar_course_runs");
        let allowed_identity = || operational().or(scalar_field("reader_identity", "participant"));
        let manager_runs = Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "template_id"),
                ("r", "time_zone"),
                ("t", "title"),
                ("o", "name"),
            ])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(allowed_path())
            .and_where(allowed_identity())
            .and_where(is_manager.clone())
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("r", "published")).or(confirmed_run()))
            .take();

        let same_template = Expr::col(("t", "owner_organisation_id"))
            .is_null()
            .or(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")));
        let template_visible = same_template.and(
            Expr::col(("a", "teacher"))
                .or(Expr::col(("a", "learner")))
                .or(Expr::col(("a", "client"))),
        );
        let scoped_runs = Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "template_id"),
                ("r", "time_zone"),
                ("t", "title"),
                ("o", "name"),
            ])
            .from_as(("private", "delivery_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_customer_runs"),
                "released",
                Expr::col(("released", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("r", "published")).or(confirmed_run()))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id"))
                    .equals(("r", "template_id"))
                    .and(template_visible),
            )
            .and_where(allowed_path())
            .and_where(allowed_identity())
            .and_where(is_manager.not())
            .and_where(
                Expr::col(("a", "teacher"))
                    .or(Expr::col(("a", "client")).or(Expr::col(("a", "learner")))),
            )
            .take();

        let mut union = manager_runs;
        union.union(UnionType::All, scoped_runs);
        union
    }
    pub(super) fn planner_course_slots() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "course_run_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("r", "template_id"),
                ("r", "organisation_id"),
                ("r", "time_zone"),
                ("r", "title"),
                ("r", "name"),
            ])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "planner_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }
    pub(super) fn planner_course_topics() -> SelectStatement {
        Query::select()
            .columns([
                ("l", "template_id"),
                ("l", "topic_id"),
                ("t", "label_de"),
                ("t", "label_en"),
            ])
            .from_as(("public", "course_template_topics"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("l", "topic_id")),
            )
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "planner_runs"), "r")
                    .and_where(Expr::col(("r", "template_id")).equals(("l", "template_id")))
                    .and_where(Expr::col(("r", "title")).is_not_null())
                    .take(),
            ))
            .and_where(operational().or(scalar_field("reader_identity", "participant")))
            .take()
    }
    pub(super) fn planner_course_lecturers() -> SelectStatement {
        let company = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        Query::select()
            .distinct()
            .expr_as(Expr::col(("r", "id")), "course_run_id")
            .columns([("c", "lecturer_id"), ("p", "display_name")])
            .from_as(("private", "planner_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(
                grant("courses.manage")
                    .or(grant("jobs.manage"))
                    .or(company)
                    .or(Expr::col(("c", "lecturer_id"))
                        .eq(uid())
                        .and(crate::reader_scope::teaching_role())),
            )
            .take()
    }
    pub(super) fn planner_metadata() -> SelectStatement {
        let access = Expr::col(("access", "id")).is_not_null();
        let course_run = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_customer_runs"), "u")
                .and_where(Expr::col(("u", "id")).equals(("r", "id")))
                .take(),
        )
        .and(
            grant("courses.manage")
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_lms_clients"), "x")
                        .and_where(
                            Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                ))
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "dashboard_memberships"), "m")
                        .and_where(
                            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                ))
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "delivery_scope"), "v")
                        .and_where(Expr::col(("v", "id")).equals(("r", "id")))
                        .and_where(Expr::col(("v", "teacher")))
                        .take(),
                )),
        );
        let confirmed_claim = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        let any_confirmed_claim = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        let manager_role = role("admin").or(role("owner")).or(role("management"));
        let staff = crate::reader_scope::teaching_role().or(manager_role
            .and(grant("jobs.manage"))
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "reader_installation"))
                    .and_where(Expr::col("edition").eq("internal"))
                    .take(),
            )));
        let unblocked = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_unblocked_jobs"), "visible")
                .and_where(Expr::col(("visible", "id")).equals(("j", "id")))
                .take(),
        );
        let lecturer_access = unblocked.and(staff).and(confirmed_claim);
        let company_access = company_job(Expr::col(("j", "id")))
            .and(any_confirmed_claim)
            .and(
                Expr::col(("r", "id"))
                    .is_null()
                    .or(Expr::col(("r", "archived_at")).is_null()),
            );
        let same_org = Expr::col(("ct", "owner_organisation_id")).equals(("r", "organisation_id"));
        let same_template = Expr::col(("ct", "owner_organisation_id"))
            .is_null()
            .or(access.clone().and(same_org));
        let trimmed_template = Func::cust("pg_catalog.btrim").arg(Expr::col(("ct", "title")));
        let title = Func::coalesce([
            Expr::from(Func::cust("nullif").arg(trimmed_template).arg("")),
            Expr::col(("j", "title")),
        ]);
        Query::select()
            .column(("j", "id"))
            .expr_as(title, "title")
            .expr_as(
                Expr::case(course_run, Expr::col(("r", "id"))),
                "course_run_id",
            )
            .expr_as(
                Expr::case(access.clone(), Expr::col(("r", "organisation_id"))),
                "organisation_id",
            )
            .expr_as(
                Expr::case(access.clone(), Expr::col(("o", "name"))),
                "organisation_name",
            )
            .expr_as(
                Expr::case(
                    access.and(Expr::col(("o", "name")).is_null()),
                    Expr::col(("j", "customer_name")),
                ),
                "customer_name_fallback",
            )
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_customer_jobs"),
                "access",
                Expr::col(("access", "id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "ct",
                Expr::col(("ct", "id"))
                    .equals(("r", "template_id"))
                    .and(grant("courses.manage").or(same_template)),
            )
            .and_where(lecturer_access.or(company_access))
            .take()
    }
    pub(super) fn planner_topics() -> SelectStatement {
        let links = Query::select()
            .column("topic_id")
            .from(("public", "job_requirements"))
            .and_where(Expr::col("job_id").equals(("m", "id")))
            .union(
                UnionType::Distinct,
                Query::select()
                    .column("topic_id")
                    .from(("public", "course_template_topics"))
                    .and_where(Expr::col("template_id").equals(("r", "template_id")))
                    .take(),
            )
            .take();
        Query::select()
            .columns([("m", "id")])
            .expr_as(Expr::col(("t", "id")), "topic_id")
            .columns([("t", "label_de"), ("t", "label_en")])
            .from_as(("private", "planner_metadata"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("m", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_lateral(JoinType::InnerJoin, links, "link", Expr::val(true))
            .join_as(
                JoinType::InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("link", "topic_id")),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "planner_write_",
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "planner_access"))
                    .take(),
            ),
            &[
                (
                    "links",
                    "id,user_id,label,include_private,token_hash,client_id,rotation_client_id,\
                rotation_expected_version,expires_at,revoked_at,version,created_at,\
                updated_at",
                    "private.calendar_subscriptions",
                    Expr::col("user_id").eq(uid()),
                    "select,insert(user_id,label,include_private,token_hash,client_id,\
                expires_at),update(rotation_client_id,rotation_expected_version,\
                label,token_hash,include_private,expires_at,revoked_at,version,\
                updated_at)",
                ),
                (
                    "events",
                    "id,user_id,title,description,meeting_url,starts_at,ends_at,time_zone,\
                recurrence_series_id,import_key,edit_version",
                    "public.personal_events",
                    Expr::col("user_id").eq(uid()),
                    "select,insert,update(title,description,meeting_url,starts_at,ends_at,\
                time_zone,edit_version),delete",
                ),
                (
                    "series",
                    "id,user_id,request_id,payload_digest,created_count",
                    "private.personal_event_series",
                    Expr::col("user_id").eq(uid()),
                    "select,insert(user_id,request_id,payload_digest,created_count)",
                ),
                (
                    "commands",
                    "actor_id,request_id,request_digest,result",
                    "private.calendar_json_command_receipts",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
            ],
        )?;
        c.install_built(
            "planner_write_",
            scalar_field("planner_access", "manager"),
            &[
                (
                    "global",
                    "id,title,description,starts_at,ends_at,time_zone,link_url,published,\
                archived_at,version,updated_at",
                    "public.global_events",
                    Expr::val(true),
                    "select,insert(title,description,starts_at,ends_at,time_zone,link_url),\
                update(title,description,starts_at,ends_at,time_zone,link_url,published,\
                archived_at,version,updated_at)",
                ),
                (
                    "requests",
                    "actor_id,request_id,payload,result",
                    "private.global_event_requests",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").is_in([
                            "calendar.global_save",
                            "calendar.global_publish",
                            "calendar.global_unpublish",
                            "calendar.global_archive",
                            "calendar.global_recover",
                        ])),
                    "insert",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("planner_runs", scope::planner_runs()),
    built_view!("planner_course_slots", scope::planner_course_slots()),
    built_view!("planner_course_topics", scope::planner_course_topics()),
    built_view!(
        "planner_course_lecturers",
        scope::planner_course_lecturers()
    ),
    built_view!("planner_metadata", scope::planner_metadata()),
    built_view!("planner_topics", scope::planner_topics()),
    built_view!("planner_access", access::planner_access()),
    built_view!("planner_links", access::planner_links()),
    built_view!("planner_personal", facts::planner_personal()),
    built_view!("planner_slots", facts::planner_slots()),
    built_view!("planner_assigned", facts::planner_assigned()),
    built_view!("planner_reserved", facts::planner_reserved()),
    built_view!("planner_global", facts::planner_global()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn calendar_metadata_uses_optional_customer_scope() {
    use sea_query::PostgresQueryBuilder;
    let metadata = scope::planner_metadata().to_string(PostgresQueryBuilder);
    assert!(metadata.contains(r#"LEFT JOIN "private"."reader_customer_jobs" AS "access""#));
    assert!(metadata.contains(r#"CASE WHEN ("access"."id" IS NOT NULL)"#));
    assert!(metadata.contains(r#"LEFT JOIN "public"."course_templates" AS "ct""#));
    assert!(
        metadata.contains(
            r#"COALESCE(nullif(pg_catalog.btrim("ct"."title"), ''), "j"."title") AS "title""#
        ),
        "{metadata}"
    );
    for role_name in ["'admin'", "'owner'", "'management'"] {
        assert!(
            metadata.contains(role_name),
            "{role_name} missing from {metadata}"
        );
    }
    let slots = facts::planner_slots().to_string(PostgresQueryBuilder);
    assert!(slots.contains(r#""m"."title" AS "job_title""#), "{slots}");
    assert!(slots.contains(r#""m"."course_run_id""#), "{slots}");
    assert!(slots.contains(r#""m"."organisation_id""#), "{slots}");
    assert!(slots.contains(r#""m"."organisation_name""#), "{slots}");
    assert!(slots.contains(r#""m"."customer_name_fallback""#), "{slots}");
    assert!(
        !access::planner_links()
            .to_string(PostgresQueryBuilder)
            .contains("token_hash")
    );
    let topics = scope::planner_topics().to_string(PostgresQueryBuilder);
    assert!(topics.contains(" UNION ") && !topics.contains(" UNION ALL "));
    let runs = scope::planner_runs().to_string(PostgresQueryBuilder);
    assert!(runs.contains(" UNION ALL "), "{runs}");
    assert!(
        runs.contains(r#"INNER JOIN "private"."installation_identity" AS "i""#),
        "{runs}"
    );
    assert!(runs.contains("NOT EXISTS("), "{runs}");
    let course_slots = scope::planner_course_slots().to_string(PostgresQueryBuilder);
    for col in [
        r#""s"."id""#,
        r#""s"."course_run_id""#,
        r#""s"."starts_at""#,
        r#""s"."ends_at""#,
        r#""r"."template_id""#,
        r#""r"."organisation_id""#,
        r#""r"."time_zone""#,
        r#""r"."title""#,
        r#""r"."name""#,
    ] {
        assert!(
            course_slots.contains(col),
            "{col} missing in {course_slots}"
        );
    }
}
