use super::Projection;
// Delivery and evaluation routes support participants. Access to an
// assignment never implies that the teacher may read every session's link.
use crate::{commands::member, reader_scope::operational};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
mod scope {
    use crate::{
        commands::{scalar_field, uid},
        reader_scope::{grant, operational},
    };
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    fn teacher() -> Expr {
        let lecturer = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let blocked = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("b", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("b", "blocked")))
                .take(),
        );
        let instructor = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "academy_course_instructors"), "t")
                .and_where(Expr::col(("t", "course_id")).equals(("r", "id")))
                .and_where(Expr::col(("t", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("t", "instructor_id")).equals(("c", "lecturer_id")))
                .and_where(Expr::col(("t", "released_at")).is_null())
                .take(),
        );
        let assigned = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "c")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id")).equals(("c", "job_id")),
                )
                .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .and_where(Expr::col(("i", "edition")).eq("internal").or(instructor))
                .take(),
        );
        lecturer.and(blocked.not()).and(assigned)
    }

    fn licensed() -> Expr {
        let now = Expr::from(Func::cust("pg_catalog.statement_timestamp"));
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "installation_identity"), "cap")
                .join_as(
                    InnerJoin,
                    ("private", "academy_course_access"),
                    "a",
                    Expr::col(("a", "installation_id")).equals(("cap", "installation_id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "installation_verified_licence"),
                    "l",
                    Expr::col(("l", "installation_id")).equals(("cap", "installation_id")),
                )
                .and_where(Expr::col(("cap", "edition")).ne("internal"))
                .and_where(Expr::col(("l", "starts_at")).lte(now.clone()))
                .and_where(now.lt(Expr::col(("l", "grace_until"))))
                .and_where(
                    Expr::col(("l", "terms"))
                        .binary(PgBinOper::CastJsonField, "release_commit")
                        .equals(("a", "release_commit")),
                )
                .take(),
        )
    }

    fn learner() -> Expr {
        let company = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "organisations"), "o")
                .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("o", "archived_at")).is_null())
                .take(),
        );
        let internal = Expr::col(("i", "edition")).eq("internal");
        let enabled = internal
            .clone()
            .and(Expr::col(("s", "enabled")))
            .or(internal.not().and(licensed()));
        let enrolled = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_enrolments"), "e")
                .join_as(
                    InnerJoin,
                    ("public", "user_roles"),
                    "u",
                    Expr::col(("u", "user_id"))
                        .equals(("e", "user_id"))
                        .and(Expr::col(("u", "role")).eq("participant")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "company_participant_memberships"),
                    "m",
                    Expr::col(("m", "user_id"))
                        .equals(("e", "user_id"))
                        .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id"))),
                )
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("e", "user_id")).eq(uid()))
                .and_where(Expr::col(("m", "status")).eq("active"))
                .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                .take(),
        );
        company.and(enabled).and(enrolled)
    }

    pub(super) fn delivery_scope() -> SelectStatement {
        let client = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_lms_clients"), "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let company_member = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("client"))
                .take(),
        )
        .and(Expr::col(("i", "edition")).eq("internal"))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        ));
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "delivery_type"),
            ])
            .expr_as(grant("courses.manage"), "manager")
            .expr_as(client.clone().or(company_member.clone()), "client")
            .expr_as(company_member, "company_manager")
            .expr_as(teacher(), "teacher")
            .expr_as(learner(), "learner")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("private", "platform_lms_settings"),
                "s",
                Expr::col(("s", "singleton")).equals(("i", "singleton")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(operational().or(scalar_field("reader_identity", "participant")))
            .take()
    }

    pub(super) fn delivery_runs() -> SelectStatement {
        let claimed = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .take(),
        );
        let offered = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "jobs"), "j")
                .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
                .and_where(
                    Expr::col(("j", "status"))
                        .is_in(["published", "filled"])
                        .or(claimed),
                )
                .take(),
        );
        let enrolled = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_enrolments"), "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .take(),
        );
        let published = Expr::col(("r", "id")).in_subquery(
            Query::select()
                .column("id")
                .from(("public", "course_runs"))
                .and_where(Expr::col("published"))
                .take(),
        );
        Query::select()
            .columns(
                [
                    "id",
                    "organisation_id",
                    "delivery_type",
                    "manager",
                    "teacher",
                    "learner",
                ]
                .map(|f| ("r", f)),
            )
            .columns([
                ("d", "revision"),
                ("d", "defaults"),
                ("d", "overrides_enabled"),
                ("l", "company_platform"),
            ])
            .expr_as(offered, "offered")
            .expr_as(enrolled, "enrolled")
            .expr_as(published, "published")
            .from_as(("private", "delivery_scope"), "r")
            .join_as(
                LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_meeting_links"),
                "l",
                Expr::col(("l", "course_run_id")).equals(("r", "id")),
            )
            .and_where(
                Expr::col(("r", "manager"))
                    .or(Expr::col(("r", "teacher")))
                    .or(Expr::col(("r", "learner")))
                    .or(Expr::col(("r", "client"))),
            )
            .take()
    }
}
mod sessions {
    use crate::{commands::uid, reader_scope::operational};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    pub(super) fn delivery_slots() -> SelectStatement {
        let customer = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_customer_jobs"), "cj")
                .and_where(Expr::col(("cj", "id")).equals(("j", "id")))
                .take(),
        );
        let assigned = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "assignment_sessions"), "a")
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id"))
                        .equals(("a", "claim_id"))
                        .and(Expr::col(("c", "status")).eq("confirmed")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id"))
                        .equals(("c", "job_id"))
                        .and(Expr::col(("j", "course_run_id")).equals(("r", "id"))),
                )
                .and_where(Expr::col(("a", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("a", "released_at")).is_null())
                .and_where(customer)
                .and_where(Expr::col(("a", "starts_at")).equals(("s", "starts_at")))
                .and_where(Expr::col(("a", "ends_at")).equals(("s", "ends_at")))
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([
                ("s", "id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("o", "config"),
            ])
            .expr_as(Expr::col(("r", "teacher")).and(assigned), "instructor")
            .from_as(("private", "delivery_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_session_delivery"),
                "o",
                Expr::col(("o", "course_session_id")).equals(("s", "id")),
            )
            .take()
    }
    pub(super) fn delivery_offers() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "course_run_id")])
            .from_as(("public", "jobs"), "j")
            .and_where(operational())
            .and_where(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "reader_visible_jobs"), "v")
                    .and_where(Expr::col(("v", "id")).equals(("j", "id")))
                    .take(),
            ))
            .take()
    }
    pub(super) fn delivery_agreements() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("a", "sessions")])
            .from_as(("private", "delivery_offers"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "status")).eq("confirmed"))
                    .and(Expr::col(("c", "lecturer_id")).eq(uid())),
            )
            .join_as(
                InnerJoin,
                ("private", "training_assignment_delivery"),
                "a",
                Expr::col(("a", "claim_id")).equals(("c", "id")),
            )
            .take()
    }
    // Expose only city and country for a listing. Full venue details stay private.
    pub(super) fn delivery_places() -> SelectStatement {
        let defaults = Expr::col(("d", "defaults"));
        let config = Expr::col(("o", "config"));
        let venue = |value: Expr, field: &'static str| {
            value
                .binary(PgBinOper::GetJsonField, "venue")
                .binary(PgBinOper::CastJsonField, field)
        };
        Query::select()
            .column(("j", "id"))
            .expr_as(
                defaults.clone().binary(PgBinOper::CastJsonField, "mode"),
                "mode",
            )
            .expr_as(venue(defaults.clone(), "city"), "city")
            .expr_as(venue(defaults, "country"), "country")
            .column(("d", "overrides_enabled"))
            .expr_as(
                config.clone().binary(PgBinOper::CastJsonField, "mode"),
                "slot_mode",
            )
            .expr_as(
                Func::cust("pg_catalog.jsonb_exists")
                    .arg(config.clone())
                    .arg("venue"),
                "has_venue",
            )
            .expr_as(venue(config.clone(), "city"), "slot_city")
            .expr_as(venue(config, "country"), "slot_country")
            .from_as(("private", "delivery_offers"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_sessions"),
                "p",
                Expr::col(("p", "job_id")).equals(("j", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("p", "course_session_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("s", "course_run_id")).equals(("j", "course_run_id"))),
            )
            .join_as(
                InnerJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("j", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_session_delivery"),
                "o",
                Expr::col(("o", "course_session_id")).equals(("s", "id")),
            )
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("delivery_scope", scope::delivery_scope()),
    built_view!("delivery_runs", scope::delivery_runs()),
    built_view!("delivery_slots", sessions::delivery_slots()),
    built_view!("delivery_offers", sessions::delivery_offers()),
    built_view!("delivery_agreements", sessions::delivery_agreements()),
    built_view!("delivery_places", sessions::delivery_places()),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let managed_run = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "delivery_scope"), "s")
            .and_where(Expr::col(("s", "id")).equals(("training_course_delivery", "course_run_id")))
            .and_where(Expr::col(("s", "manager")).or(Expr::col(("s", "company_manager"))))
            .take(),
    );
    let managed_slot = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "delivery_scope"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .and_where(
                Expr::col(("s", "id")).equals(("training_session_delivery", "course_session_id")),
            )
            .and_where(Expr::col(("r", "manager")).or(Expr::col(("r", "company_manager"))))
            .take(),
    );
    access.install_built(
        "write_delivery_",
        operational(),
        &[
            (
                "location",
                "id,organisation_id,revision,details,is_default,archived_at,updated_at",
                "private.training_venues",
                member("organisation_id", "work_clients", "id"),
                concat!(
                    "select,insert(organisation_id,details,is_default),",
                    "update(revision,details,is_default,archived_at,updated_at)",
                ),
            ),
            (
                "plan",
                "course_run_id,revision,defaults,overrides_enabled",
                "private.training_course_delivery",
                managed_run,
                concat!(
                    "select,insert(course_run_id,defaults,overrides_enabled),",
                    "update(revision,defaults,overrides_enabled)",
                ),
            ),
            (
                "override",
                "course_session_id,config",
                "private.training_session_delivery",
                managed_slot,
                "select,insert,update(config),delete",
            ),
        ],
    )
}

#[test]
fn listing_omits_full_addresses_and_instructor_access_matches_both_session_boundaries() {
    use sea_query::PostgresQueryBuilder;
    let places = sessions::delivery_places().to_string(PostgresQueryBuilder);
    assert!(!places.contains("street") && !places.contains("postcode"));
    for field in ["city", "country", "slot_city", "slot_country", "has_venue"] {
        assert!(places.contains(&format!(" AS \"{field}\"")));
    }
    let slots = sessions::delivery_slots().to_string(PostgresQueryBuilder);
    for boundary in ["starts_at", "ends_at"] {
        assert!(slots.contains(&format!(r#""a"."{boundary}" = "s"."{boundary}""#)));
    }
    assert!(slots.contains(r#""a"."released_at" IS NULL"#));
    assert!(slots.contains(r#""c"."status" = 'confirmed'"#));
}
