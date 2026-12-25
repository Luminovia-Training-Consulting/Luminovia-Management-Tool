//! Only authorised staff can inspect the pinned job. Rust determines what
//! the current editor may disclose and change.
use super::{
    Projection,
    commands::{path, setting_uuid, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
mod write {
    use super::{APPLY, DECIDE, col};
    use crate::commands::{Commands, member, path, scalar_field, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
    use std::io::{self, Write};

    fn paired_claim(table: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "correct_claims"), "a")
                .and_where(col("a", "id").equals((table, "claim_id")))
                .and_where(col("a", "lecturer_id").equals((table, "lecturer_id")))
                .take(),
        )
    }

    fn amendment() -> Expr {
        let matching = Query::select()
            .expr(1)
            .from_as(("private", "correct_changes"), "d")
            .and_where(col("d", "id").equals(("assignment_amendments", "change_id")))
            .and_where(col("d", "claim_id").equals(("assignment_amendments", "claim_id")))
            .and_where(col("d", "lecturer_id").equals(("assignment_amendments", "lecturer_id")))
            .take();
        Expr::col("manager_id")
            .eq(uid())
            .and(Expr::col("approval_mode").eq("staff_correction"))
            .and(Expr::exists(matching))
    }

    fn manager() -> Expr {
        let roles = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "r",
                col("r", "role").equals(("u", "role")),
            )
            .and_where(col("u", "user_id").equals(("profiles", "id")))
            .and_where(col("r", "permission").eq("jobs.manage"))
            .take();
        Expr::col("active").and(Expr::exists(roles))
    }

    fn audit() -> Expr {
        let event = |action: &'static str, table: &'static str| {
            Expr::col("action")
                .eq(action)
                .and(member("resource_id", table, "id"))
        };
        Expr::col("actor_id")
            .eq(uid())
            .and(event("job.staff_direct_edit", "correct_jobs").or(event(
                "assignment.change.apply_direct_correction",
                "correct_changes",
            )))
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let gate = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "correction_actor"))
                .take(),
        )
        .and(path().is_in([APPLY, DECIDE]));
        let own = || Expr::col("actor_id").eq(uid());
        let teacher = || member("user_id", "correct_claims", "lecturer_id");
        let run = || member("course_run_id", "correct_runs", "id");
        let course = || member("course_session_id", "correct_courses", "id");
        let attendance = || member("session_id", "correct_courses", "id");
        let slot = || member("session_id", "correct_slots", "id");
        let definitions = [
            (
                "receipts",
                "actor_id,request_id,request_digest,result,money_scope",
                "private.job_direct_edit_receipts",
                own(),
                "select,insert",
            ),
            (
                "people",
                "id,active",
                "public.profiles",
                Expr::col("id")
                    .eq(uid())
                    .or(member("id", "correction_claim_index", "lecturer_id")),
                "select,update(id)",
            ),
            (
                "topics",
                "user_id,topic_id",
                "public.lecturer_topics",
                member("user_id", "correction_claim_index", "lecturer_id"),
                "select,update(topic_id)",
            ),
            (
                "jobs",
                "id,title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version,capacity",
                "public.jobs",
                Expr::col("id").eq(setting_uuid("luminovia.edit_job")),
                "select,update(capacity,title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version)",
            ),
            (
                "claims",
                "id,lecturer_id",
                "public.job_claims",
                Expr::col("job_id")
                    .eq(scalar_field("correct_jobs", "id"))
                    .and(Expr::col("status").eq("confirmed")),
                "select,update(id)",
            ),
            (
                "runs",
                "id,venue,archived_at",
                "public.course_runs",
                Expr::col("id").eq(scalar_field("correction_source", "course_run_id")),
                "select,update(venue)",
            ),
            (
                "agreements",
                "id,parent_contract_id,version,effective_from,expires_at,status,revoked_at",
                "public.contracts",
                teacher(),
                "select",
            ),
            (
                "teacher",
                "user_id,role",
                "public.user_roles",
                teacher().and(Expr::col("role").is_in(["lecturer", "senior_lecturer"])),
                "select",
            ),
            (
                "other",
                "starts_at,ends_at",
                "public.assignment_sessions",
                member("lecturer_id", "correct_claims", "lecturer_id")
                    .and(member("claim_id", "correct_claims", "id").not())
                    .and(Expr::col("released_at").is_null()),
                "select",
            ),
            (
                "calendar",
                "starts_at,ends_at",
                "public.personal_events",
                teacher(),
                "select",
            ),
            (
                "blocked",
                "starts_at,ends_at",
                "public.lecturer_availability",
                teacher().and(Expr::col("kind").eq("unavailable")),
                "select",
            ),
            (
                "replacement",
                "id",
                "private.replacement_offers",
                member("original_claim_id", "correct_claims", "id")
                    .and(Expr::col("status").eq("open")),
                "select",
            ),
            (
                "slots",
                "id,claim_id,lecturer_id,starts_at,ends_at,released_at",
                "public.assignment_sessions",
                paired_claim("assignment_sessions"),
                "select,update(released_at),insert(claim_id,lecturer_id,starts_at,ends_at)",
            ),
            (
                "changes",
                "id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,manager_approved_by,manager_approved_at,staff_direct,version,applied_at,updated_at",
                "private.assignment_change_requests",
                Expr::col("staff_direct")
                    .and(Expr::col("requester_id").eq(uid()))
                    .and(Expr::col("manager_approved_by").eq(uid()))
                    .and(Expr::col("lecturer_id").ne(uid()))
                    .and(paired_claim("assignment_change_requests")),
                "select,insert,update(status,version,applied_at,updated_at)",
            ),
            (
                "amendments",
                "id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode",
                "private.assignment_amendments",
                amendment(),
                "select,insert",
            ),
            (
                "ledger",
                "amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent",
                "private.assignment_financial_amendments",
                member("amendment_id", "correct_amendments", "id").and(member(
                    "claim_id",
                    "correct_claims",
                    "id",
                )),
                "insert",
            ),
            (
                "outdated",
                "session_id,amendment_id",
                "private.assignment_session_supersessions",
                slot(),
                "select,insert",
            ),
            (
                "events",
                "change_id,actor_id,action,note,previous_version",
                "private.assignment_change_events",
                own()
                    .and(Expr::col("action").eq("apply_staff_direct"))
                    .and(member("change_id", "correct_changes", "id")),
                "insert",
            ),
            (
                "operations",
                "actor_id,request_id,payload,result",
                "private.assignment_change_operations",
                own().and(member("result", "correct_changes", "id")),
                "insert",
            ),
            (
                "readiness",
                "course_run_id,meeting_url,version,confirmed_at,updated_at",
                "private.course_readiness_settings",
                run(),
                "select,insert(course_run_id,meeting_url,version),update(meeting_url,version,updated_at)",
            ),
            (
                "ready_events",
                "course_run_id,actor_id,action,details",
                "private.course_readiness_events",
                own()
                    .and(run())
                    .and(Expr::col("action").eq("assignment_amendment")),
                "insert",
            ),
            ("managers", "id", "public.profiles", manager(), "select"),
            (
                "notify",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                Expr::col("kind")
                    .eq("assignment_change")
                    .and(member("resource_id", "correct_changes", "id"))
                    .and(
                        Expr::col("user_id")
                            .eq(uid())
                            .or(member("user_id", "correct_managers", "id"))
                            .or(teacher()),
                    ),
                "select(id,created_at),insert(user_id,kind,resource_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(),
                "insert",
            ),
            (
                "courses",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                run(),
                "select,insert(course_run_id,starts_at,ends_at),delete,update(id)",
            ),
            (
                "retired",
                "course_session_id,group_id,course_session,offer_sessions",
                "private.shared_course_retired_sessions",
                course().and(member("group_id", "correct_changes", "id")),
                "insert",
            ),
            (
                "enrolled",
                "course_run_id",
                "public.course_enrolments",
                run(),
                "select",
            ),
            (
                "completed",
                "run_id",
                "private.course_completion_records",
                member("run_id", "correct_runs", "id"),
                "select",
            ),
            (
                "roll",
                "session_id",
                "private.course_attendance",
                attendance(),
                "select",
            ),
            (
                "attendance",
                "session_id",
                "private.course_attendance_audit",
                attendance(),
                "select",
            ),
            (
                "evidence",
                "session_id",
                "private.course_attendance_evidence",
                attendance(),
                "select",
            ),
            (
                "overrides",
                "course_session_id",
                "private.training_session_delivery",
                course(),
                "select",
            ),
            (
                "delivery",
                "session_id,latest_submission_id",
                "private.delivery_records",
                slot(),
                "select",
            ),
            (
                "timesheets",
                "session_id",
                "private.teaching_timesheets",
                slot(),
                "select",
            ),
            (
                "logs",
                "session_id",
                "private.course_lesson_log_versions",
                slot(),
                "select",
            ),
            (
                "offer_links",
                "id,job_id,course_session_id",
                "public.job_sessions",
                course(),
                "select,update(id)",
            ),
        ];
        c.install_built("correct_", gate, &definitions)
    }
}
pub(super) use write::commands;

const APPLY: &str = "/rpc/apply_job_direct_edit";
const DECIDE: &str = "/rpc/decide_company_assignment_change";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("correction_actor", actor()),
    built_view!("correction_source", source()),
    built_view!("correction_claim_index", claims()),
    built_view!("correction_versions", versions()),
    built_view!("correction_terms_v2", terms()),
    built_view!("correction_active_assignment_sessions", active_sessions()),
    built_view!(
        "correction_sessions",
        job_rows(
            "job_sessions",
            ["id", "starts_at", "ends_at", "course_session_id"]
        )
    ),
    built_view!(
        "correction_topics",
        job_rows("job_requirements", ["topic_id"])
    ),
];

fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn actor() -> SelectStatement {
    let has = |table: &'static str, condition: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(condition)
                .take(),
        )
    };
    Query::select()
        .columns([("a", "id"), ("p", "gross"), ("p", "price_own")])
        .expr_as(
            has(
                "reader_grants",
                Expr::col("permission").eq("finance.manage"),
            ),
            "finance",
        )
        .expr_as(
            has("reader_roles", Expr::col("role").eq("management")),
            "management",
        )
        .from_as(("private", "market_actor"), "a")
        .from_as(("private", "pricing_capabilities"), "p")
        .and_where(col("a", "manager"))
        .and_where(has(
            "reader_roles",
            Expr::col("role").is_in(["owner", "admin", "management"]),
        ))
        .and_where(path().is_in(["/rpc/job_direct_edit_snapshot", APPLY, DECIDE]))
        .take()
}

fn source() -> SelectStatement {
    let sibling = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "s")
        .and_where(col("s", "course_run_id").equals(("j", "course_run_id")))
        .and_where(col("s", "id").ne(col("j", "id")))
        .take();
    let history = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "h")
        .and_where(col("h", "job_id").equals(("j", "id")))
        .take();
    Query::select()
        .columns(
            [
                "id",
                "course_run_id",
                "status",
                "title",
                "description",
                "time_zone",
                "delivery_type",
                "location",
                "lifecycle_version",
                "terms_version",
                "terms",
                "requires_contract",
                "claim_deadline",
                "capacity",
                "company_internal",
            ]
            .map(|k| ("j", k)),
        )
        .expr_as(col("j", "created_by").equals(("a", "id")), "owned")
        .columns(["amount", "total_amount", "currency", "rate_unit"].map(|k| ("j", k)))
        .columns(["gross", "finance", "management", "price_own"].map(|k| ("a", k)))
        .expr_as(col("o", "job_id").is_not_null(), "commissioned")
        .columns(
            [
                "gross_amount",
                "gross_total_amount",
                "platform_percent_override",
                "platform_share_per_teaching_day",
            ]
            .map(|k| ("o", k)),
        )
        .expr_as(col("o", "training_components").is_not_null(), "structured")
        .expr_as(Expr::exists(sibling), "sibling")
        .expr_as(Expr::exists(history), "history")
        .from_as(("private", "correction_actor"), "a")
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            col("o", "job_id").equals(("j", "id")),
        )
        .and_where(col("j", "id").eq(setting_uuid("luminovia.edit_job")))
        .take()
}
fn job_rows<const N: usize>(table: &'static str, fields: [&'static str; N]) -> SelectStatement {
    Query::select()
        .columns(fields.map(|k| ("c", k)))
        .from_as(("private", "correction_source"), "j")
        .join_as(
            InnerJoin,
            ("public", table),
            "c",
            col("c", "job_id").equals(("j", "id")),
        )
        .take()
}
fn claims() -> SelectStatement {
    job_rows("job_claims", ["id", "lecturer_id"])
        .and_where(col("c", "status").eq("confirmed"))
        .take()
}
fn versions() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("m", "version")])
        .from_as(("private", "correction_claim_index"), "c")
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            col("m", "claim_id").equals(("c", "id")),
        )
        .take()
}
fn terms() -> SelectStatement {
    let related = |schema: &'static str, table: &'static str| {
        Query::select()
            .expr(1)
            .from_as((schema, table), "x")
            .and_where(col("x", "claim_id").equals(("c", "id")))
            .take()
    };
    let reserved = related("private", "invoice_series_approvals")
        .and_where(col("x", "revoked_at").is_null())
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "lecturer_id")])
        .expr_as(col("c", "lecturer_id").eq(uid()), "own")
        .columns(
            [
                "amount",
                "total_amount",
                "terms",
                "rate_unit",
                "currency",
                "contract_id",
            ]
            .map(|k| ("c", k)),
        )
        .expr_as(col("l", "claim_id").is_not_null(), "ledger")
        .columns([
            ("l", "gross_amount"),
            ("l", "gross_total_amount"),
            ("l", "organisation_id"),
        ])
        .expr_as(col("l", "currency"), "ledger_currency")
        .columns([("m", "accepted"), ("m", "version")])
        .expr_as(Expr::exists(related("public", "invoice_items")), "invoiced")
        .expr_as(
            Expr::exists(related("private", "invoice_review_requests")),
            "under_review",
        )
        .expr_as(
            Expr::exists(related("private", "accounting_customer_items")),
            "billed",
        )
        .expr_as(Expr::exists(reserved), "reserved")
        .from_as(("private", "correction_claim_index"), "scope")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "id").equals(("scope", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            col("l", "claim_id").equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            col("m", "claim_id").equals(("c", "id")),
        )
        .take()
}
fn active_sessions() -> SelectStatement {
    Query::select()
        .expr_as(col("c", "id"), "claim_id")
        .column(("s", "starts_at"))
        .from_as(("private", "correction_claim_index"), "c")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "claim_id").equals(("c", "id")),
        )
        .and_where(col("s", "released_at").is_null())
        .take()
}

#[test]
fn editor_snapshot_cannot_authorise_writes() {
    use crate::commands::Commands;
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("editor_fixture"))).unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    assert!(!ddl.contains("/rpc/job_direct_edit_snapshot"));
    for view in ddl.split("create or replace view ").skip(1) {
        for guard in ["correction_actor", APPLY, DECIDE] {
            assert!(view.contains(guard), "missing {guard} in {view}");
        }
    }
    assert!(ddl.contains("grant select,update(id) on private.correct_claims"));
    assert!(ddl.contains("grant insert on private.correct_ledger"));
}

#[test]
fn amendments_require_the_same_change_claim_and_teacher() {
    use crate::commands::Commands;
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("editor_fixture"))).unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let amendment = ddl
        .split_once("view private.correct_amendments ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    for (field, target) in [
        ("id", "change_id"),
        ("claim_id", "claim_id"),
        ("lecturer_id", "lecturer_id"),
    ] {
        assert!(
            amendment.contains(&format!(
                r#""d"."{field}" = "assignment_amendments"."{target}""#
            )),
            "{amendment}"
        );
    }
}
