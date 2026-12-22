//! Single organisation/course/plan facts for internal operations. These views
//! do not give customers broader access to instructor or LMS records.
use super::{
    Projection,
    commands::{Commands, member, path, setting_uuid, uid},
};
use sea_query::{Expr, ExprTrait, Query};
mod access {
    use super::col;
    use crate::commands::{path, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    pub(super) fn actor() -> SelectStatement {
        let has = |table: &'static str, condition: Expr| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", table))
                    .and_where(condition)
                    .take(),
            )
        };
        let deletion = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                col("p", "role").equals(("u", "role")),
            )
            .and_where(col("u", "user_id").equals(("a", "id")))
            .and_where(col("u", "role").is_in(["owner", "admin"]))
            .and_where(col("p", "permission").eq("users.manage"))
            .take();
        Query::select()
            .columns([("a", "id"), ("i", "installation_id")])
            .expr_as(has("reader_roles", Expr::col("role").eq("admin")), "admin")
            .expr_as(
                has(
                    "reader_grants",
                    Expr::col("permission").eq("organisations.manage"),
                ),
                "companies",
            )
            .expr_as(
                has("reader_grants", Expr::col("permission").eq("jobs.manage")),
                "jobs",
            )
            .expr_as(
                has(
                    "reader_roles",
                    Expr::col("role").is_in(["lecturer", "senior_lecturer"]),
                ),
                "teacher",
            )
            .expr_as(Expr::exists(deletion), "deletion_admin")
            .expr_as(setting_uuid("luminovia.organisation_target"), "target")
            .from_as(("private", "reader_identity"), "a")
            .from_as(("private", "installation_identity"), "i")
            .and_where(col("a", "operational"))
            .and_where(col("i", "singleton"))
            .and_where(col("i", "edition").eq("internal"))
            .and_where(path().is_in([
                "/rpc/company_course_assignments",
                "/rpc/platform_lms_settings",
                "/rpc/set_platform_lms_enabled",
                "/rpc/retained_company_lms",
                "/rpc/create_account_organisation",
                "/rpc/deletion_contact_choices",
            ]))
            .take()
    }
    pub(super) fn platform() -> SelectStatement {
        Query::select()
            .columns([("s", "enabled"), ("s", "version")])
            .from_as(("private", "platform_lms_settings"), "s")
            .from_as(("private", "organisation_action_actor"), "a")
            .and_where(col("s", "singleton"))
            .and_where(col("a", "admin"))
            .and_where(path().eq("/rpc/platform_lms_settings"))
            .take()
    }
    pub(super) fn plan() -> SelectStatement {
        let confirmed = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(col("op", "plan_id").equals(("p", "id")))
            .take();
        Query::select()
            .columns([("p", "id"), ("p", "target_id")])
            .expr_as(col("c", "id"), "source_id")
            .column(("c", "organisation_id"))
            .expr_as(
                col("a", "companies").or(col("a", "deletion_admin")),
                "authorised",
            )
            .expr_as(
                col("p", "snapshot").binary(PgBinOper::GetJsonField, "contact_reassignment"),
                "reassignment",
            )
            .expr_as(Expr::exists(confirmed), "confirmed")
            .from_as(("private", "organisation_action_actor"), "a")
            .join_as(
                InnerJoin,
                ("private", "deletion_plans"),
                "p",
                col("p", "actor_id")
                    .equals(("a", "id"))
                    .and(col("p", "kind").eq("organisation_contact")),
            )
            .join_as(
                LeftJoin,
                ("public", "organisation_contacts"),
                "c",
                col("c", "id").equals(("p", "target_id")),
            )
            .and_where(col("p", "id").eq(setting_uuid("luminovia.organisation_deletion_plan")))
            .and_where(col("p", "expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
            .and_where(path().eq("/rpc/deletion_contact_choices"))
            .take()
    }
    pub(super) fn options() -> SelectStatement {
        let field = |k: &'static str| col("p", "reassignment").binary(PgBinOper::CastJsonField, k);
        Query::select()
            .columns([("c", "id"), ("c", "name")])
            .expr_as(Func::lower(col("c", "name")), "sort_name")
            .from_as(("private", "organisation_contact_plan"), "p")
            .join_as(
                InnerJoin,
                ("public", "organisation_contacts"),
                "c",
                col("c", "organisation_id")
                    .equals(("p", "organisation_id"))
                    .and(col("c", "archived_at").is_null())
                    .and(col("c", "id").ne(col("p", "target_id"))),
            )
            .and_where(col("p", "authorised"))
            .and_where(col("p", "confirmed").not())
            .and_where(field("compatible").cast_as("boolean"))
            .and_where(
                field("course_count")
                    .cast_as("bigint")
                    .gt(0)
                    .or(field("company_default_count").cast_as("bigint").gt(0)),
            )
            .take()
    }
}
mod retained {
    //! Preserve retired numeric columns on upgrades. Only scoped fact tags
    //! reach the Rust counter, never message contents or participant identities.
    use super::col;
    use crate::commands::path;
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType,
    };
    fn retired() -> Expr {
        Expr::val(None::<i64>).cast_as("bigint")
    }
    pub(super) fn company() -> SelectStatement {
        let active = Query::select()
            .expr(1)
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(col("p", "organisation_id").equals(("o", "id")))
            .and_where(col("p", "enabled"))
            .and_where(col("p", "activation"))
            .take();
        let enabled = Query::select()
            .expr(1)
            .from(("private", "platform_lms_settings"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take();
        Query::select()
            .column(("o", "id"))
            .expr_as(
                col("o", "archived_at").is_null().and(Expr::exists(active)),
                "premium_enabled",
            )
            .expr_as(retired(), "course_count")
            .from_as(("public", "organisations"), "o")
            .join_as(
                InnerJoin,
                ("private", "organisation_action_actor"),
                "a",
                col("a", "target")
                    .equals(("o", "id"))
                    .and(col("a", "admin")),
            )
            .and_where(path().eq("/rpc/retained_company_lms"))
            .and_where(Expr::exists(enabled))
            .take()
    }
    fn runs() -> SelectStatement {
        Query::select()
            .from_as(("private", "organisation_retained_company"), "o")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                col("r", "organisation_id").equals(("o", "id")),
            )
            .take()
    }
    pub(super) fn courses() -> SelectStatement {
        let mut q = runs();
        q.columns([("r", "id"), ("t", "title"), ("r", "archived_at")]);
        for name in [
            "sessions",
            "enrolments",
            "attendance_entries",
            "course_group_messages",
            "questions",
            "quiz_attempts",
            "completion_records",
        ] {
            q.expr_as(retired(), name);
        }
        q.expr_as(col("t", "id").is_not_null(), "has_template")
            .join_as(
                LeftJoin,
                ("public", "course_templates"),
                "t",
                col("t", "id").equals(("r", "template_id")),
            )
            .take()
    }
    pub(super) fn facts() -> SelectStatement {
        let tag = |kind: i32, schema: &'static str, table: &'static str, key: &'static str| {
            Query::select()
                .expr_as(kind, "kind")
                .from_as((schema, table), "s")
                .and_where(col("s", key).equals(("r", "id")))
                .take()
        };
        let attendance = tag(2, "public", "course_sessions", "course_run_id")
            .join_as(
                InnerJoin,
                ("private", "course_attendance"),
                "a",
                col("a", "session_id").equals(("s", "id")),
            )
            .take();
        let messages = tag(3, "public", "chat_rooms", "course_run_id")
            .join_as(
                InnerJoin,
                ("public", "messages"),
                "m",
                col("m", "room_id").equals(("s", "id")),
            )
            .and_where(col("s", "kind").eq("participant_course"))
            .and_where(col("m", "deleted_at").is_null())
            .take();
        let mut facts = tag(0, "public", "course_sessions", "course_run_id");
        for query in [
            tag(1, "public", "course_enrolments", "course_run_id"),
            attendance,
            messages,
            tag(4, "private", "course_questions", "run_id"),
            tag(5, "private", "course_quiz_attempts", "run_id"),
            tag(6, "private", "course_completion_records", "run_id"),
        ] {
            facts.union(UnionType::All, query);
        }
        Query::select()
            .expr_as(col("r", "id"), "run_id")
            .column(("f", "kind"))
            .from_as(("private", "organisation_retained_courses"), "r")
            .join_lateral(InnerJoin, facts, "f", Expr::val(true))
            .and_where(col("r", "has_template"))
            .take()
    }
    pub(super) fn resources() -> SelectStatement {
        runs()
            .column(("f", "run_id"))
            .expr_as(col("v", "original_name"), "name")
            .columns([("v", "version"), ("f", "audience")])
            .expr_as(col("f", "removed_at").is_not_null(), "removed")
            .join_as(
                InnerJoin,
                ("private", "course_resources"),
                "f",
                col("f", "run_id").equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                col("v", "id").equals(("f", "version_id")),
            )
            .take()
    }
}
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}

mod courses {
    use crate::{
        changes::{request_facts, schedule_facts},
        commands::{distinct, path},
    };
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType,
    };

    use super::col;
    pub(super) fn course() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id")])
            .expr_as(col("r", "archived_at").is_not_null(), "archived")
            .expr_as(col("a", "id"), "actor_id")
            .columns([("a", "jobs"), ("a", "teacher")])
            .from_as(("private", "organisation_action_actor"), "a")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                col("r", "id").equals(("a", "target")),
            )
            .join_as(
                InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                col("m", "organisation_id").equals(("r", "organisation_id")),
            )
            .and_where(path().eq("/rpc/company_course_assignments"))
            .take()
    }
    fn course_jobs() -> SelectStatement {
        Query::select()
            .from_as(("private", "organisation_company_course"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "course_run_id").equals(("r", "id")),
            )
            .take()
    }
    fn owned() -> SelectStatement {
        course_jobs()
            .join_as(
                InnerJoin,
                ("private", "reader_job_owners"),
                "owner",
                col("owner", "job_id")
                    .equals(("j", "id"))
                    .and(col("owner", "organisation_id").equals(("r", "organisation_id"))),
            )
            .take()
    }
    pub(super) fn jobs() -> SelectStatement {
        owned()
            .columns(["id", "status", "capacity", "title", "created_at"].map(|k| ("j", k)))
            .expr_as(col("r", "jobs"), "actor_jobs")
            .take()
    }
    pub(super) fn claims() -> SelectStatement {
        owned()
            .column(("c", "job_id"))
            .expr_as(col("c", "id"), "claim_id")
            .expr_as(
                Func::coalesce([col("l", "organisation_id"), col("r", "organisation_id")])
                    .eq(col("r", "organisation_id")),
                "company_match",
            )
            .expr_as(
                col("c", "lecturer_id")
                    .equals(("r", "actor_id"))
                    .and(col("r", "teacher")),
                "actor_claim",
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "job_id")
                    .equals(("j", "id"))
                    .and(col("c", "status").eq("confirmed")),
            )
            .join_as(
                LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                col("l", "claim_id").equals(("c", "id")),
            )
            .and_where(Expr::val(false))
            .take()
    }
    pub(super) fn times() -> SelectStatement {
        Query::select()
            .columns([("c", "claim_id"), ("s", "starts_at")])
            .from_as(("private", "organisation_course_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                col("s", "claim_id")
                    .equals(("c", "claim_id"))
                    .and(col("s", "released_at").is_null()),
            )
            .and_where(Expr::val(false))
            .take()
    }
    pub(super) fn state() -> SelectStatement {
        let foreign = Query::select()
            .expr(1)
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("public", "job_sessions"),
                "offer",
                col("offer", "course_session_id").equals(("s", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "job",
                col("job", "id").equals(("offer", "job_id")),
            )
            .and_where(col("s", "course_run_id").equals(("r", "id")))
            .and_where(distinct(col("job", "course_run_id"), col("r", "id")))
            .take();
        schedule_facts(
            Query::select()
                .columns([("r", "id"), ("r", "archived")])
                .expr_as(Expr::exists(foreign), "foreign_offer"),
        )
        .from_as(("private", "organisation_company_course"), "r")
        .and_where(Expr::val(false))
        .take()
    }
    pub(super) fn offers() -> SelectStatement {
        request_facts(course_jobs().columns([("j", "id"), ("j", "status"), ("j", "capacity")]))
            .join_as(
                LeftJoin,
                ("private", "client_course_requests"),
                "request",
                col("request", "job_id").equals(("j", "id")),
            )
            .and_where(Expr::val(false))
            .take()
    }
    // A bounded number of job tokens exposes occupancy without lecturer identities.
    pub(super) fn occupied() -> SelectStatement {
        let occupied = Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .and_where(col("c", "job_id").equals(("j", "id")))
            .and_where(col("c", "status").eq("confirmed"))
            .limit(21)
            .take();
        Query::select()
            .expr_as(col("j", "id"), "job_id")
            .from_as(("private", "organisation_offer_facts"), "j")
            .join_lateral(InnerJoin, occupied, "occupied", Expr::val(true))
            .and_where(Expr::val(false))
            .take()
    }
    // Preserve unmatched offer slots with a null token, never a foreign course ID.
    pub(super) fn slots() -> SelectStatement {
        let matching = col("s", "id")
            .equals(("o", "course_session_id"))
            .and(col("s", "course_run_id").equals(("r", "id")))
            .and(col("s", "starts_at").equals(("o", "starts_at")))
            .and(col("s", "ends_at").equals(("o", "ends_at")));
        let offers = course_jobs()
            .expr_as(col("j", "id"), "job_id")
            .expr_as(col("s", "id"), "slot")
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "starts_at",
            )
            .join_as(
                InnerJoin,
                ("public", "job_sessions"),
                "o",
                col("o", "job_id").equals(("j", "id")),
            )
            .join_as(LeftJoin, ("public", "course_sessions"), "s", matching)
            .and_where(Expr::val(false))
            .take();
        Query::select()
            .expr_as(Expr::val(None::<String>).cast_as("uuid"), "job_id")
            .expr_as(col("s", "id"), "slot")
            .column(("s", "starts_at"))
            .from_as(("private", "organisation_company_course"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                col("s", "course_run_id").equals(("r", "id")),
            )
            .and_where(Expr::val(false))
            .union(UnionType::All, offers)
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("organisation_action_actor", access::actor()),
    built_view!("organisation_platform_read", access::platform()),
    built_view!("organisation_retained_company", retained::company()),
    built_view!("organisation_retained_courses", retained::courses()),
    built_view!("organisation_retained_facts", retained::facts()),
    built_view!("organisation_retained_resources", retained::resources()),
    built_view!("organisation_contact_plan", access::plan()),
    built_view!("organisation_contact_options", access::options()),
    built_view!("organisation_company_course", courses::course()),
    built_view!("organisation_course_jobs_v2", courses::jobs()),
    built_view!("organisation_course_claims", courses::claims()),
    built_view!("organisation_course_claim_times", courses::times()),
    built_view!("organisation_schedule_state", courses::state()),
    built_view!("organisation_offer_facts", courses::offers()),
    built_view!("organisation_confirmed_slots", courses::occupied()),
    built_view!("organisation_schedule_slots", courses::slots()),
];

fn gate(route: &'static str, permission: &'static str) -> Expr {
    path().eq(route).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "organisation_action_actor"))
            .and_where(Expr::col(permission))
            .take(),
    ))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let audit = |action: &'static str, scope: Expr| {
        Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").eq(action))
            .and(scope)
    };
    let target = |key| member(key, "organisation_action_actor", "target");
    let platform = [
        (
            "actor",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "roles",
            "role",
            "public.user_roles",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("role").is_in(["admin", "owner"])),
            "select,update(role)",
        ),
        (
            "flag",
            "enabled,version",
            "private.platform_lms_settings",
            Expr::col("singleton"),
            "select,update(enabled,version)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(
                "platform.lms_changed",
                member(
                    "resource_id",
                    "organisation_action_actor",
                    "installation_id",
                ),
            ),
            "insert",
        ),
    ];
    c.install_built(
        "organisation_platform_write_",
        gate("/rpc/set_platform_lms_enabled", "admin"),
        &platform,
    )?;
    let create = [
        (
            "org",
            "id,name,country,time_zone,industry,city,tags,archived_at",
            "public.organisations",
            target("id"),
            "insert",
        ),
        (
            "details",
            "organisation_id,private_notes",
            "public.organisation_private_details",
            target("organisation_id"),
            "select,insert,update(private_notes)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit("organisation.saved", target("resource_id")),
            "insert",
        ),
        (
            "receipt",
            "actor_id,request_id,name_fingerprint,organisation_id",
            "private.account_organisation_creations",
            Expr::col("actor_id").eq(uid()).and(
                Expr::col("request_id").eq(setting_uuid("luminovia.organisation_create_request")),
            ),
            "select,insert",
        ),
    ];
    c.install_built(
        "organisation_create_",
        gate("/rpc/create_account_organisation", "companies"),
        &create,
    )?;
    let retained = "organisation_retained_company";
    c.install_built(
        "organisation_retained_",
        Expr::exists(Query::select().expr(1).from(("private", retained)).take()),
        &[(
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(
                "company.premium_retained_data_viewed",
                member("resource_id", retained, "id"),
            ),
            "insert",
        )],
    )
}

#[test]
fn organisation_creation_keeps_target_and_receipt_scoped() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("scope_fixture"))).unwrap();
    let ddl = String::from_utf8(out).unwrap();
    let details = ddl
        .split_once("view private.organisation_create_details ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    for marker in [
        "public.organisation_private_details",
        "organisation_action_actor",
        "target",
        "/rpc/create_account_organisation",
        "companies",
    ] {
        assert!(details.contains(marker), "{details}");
    }
    assert!(ddl.contains("luminovia.organisation_create_request"));
}
