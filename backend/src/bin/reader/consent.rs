//! Transaction-scoped writes for change requests. Responders can record
//! consent. Only management can apply a change to the original assignment.
use crate::commands::{Commands, member, path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use std::io::{self, Write};

fn replan_claim_column(column: &'static str) -> sea_query::SelectStatement {
    Query::select()
        .column(("c", column))
        .from_as(("private", "change_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "replan_root"),
            "r",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let action_path = path().eq("/rpc/assignment_change_action");
    let actor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "change_actor"))
            .take(),
    );
    let key = setting_uuid("luminovia.amend_key");
    let group = setting_uuid("luminovia.amend_group");
    let manager = crate::commands::scalar_field("change_actor", "manager");
    let visible = member("id", "change_visible", "id");
    let manager_roles = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("profiles", "id")))
            .and_where(Expr::col(("r", "permission")).eq("jobs.manage"))
            .take(),
    );
    let notification_requests = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "consent_requests"), "r")
            .and_where(Expr::col(("r", "id")).equals(("notifications", "resource_id")))
            .and_where(
                Expr::col(("notifications", "user_id"))
                    .eq(Expr::col(("r", "requester_id")))
                    .or(Expr::col(("notifications", "user_id"))
                        .eq(Expr::col(("r", "lecturer_id")))
                        .or(Expr::col(("notifications", "user_id")).in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "consent_managers"))
                                .take(),
                        ))),
            )
            .take(),
    );
    let consent_requests = Expr::col("company_review_patch")
        .is_null()
        .and(visible)
        .and(
            Expr::col("id")
                .eq(key.clone())
                .or(Expr::col("shared_schedule_group_id")
                    .eq(group)
                    .and(manager.clone())),
        );
    c.install_built("consent_", action_path.clone().and(actor), &[
        ("requests", "id,claim_id,requester_id,lecturer_id,reason,status,version,original,proposed,source_hash,manager_approved_by,manager_approved_at,lecturer_approved_at,created_at,updated_at,applied_at,requested_by_customer,shared_schedule_group_id,shared_schedule_offer_hash,requires_coordination,staff_direct", "private.assignment_change_requests", consent_requests, "select,update(status,version,manager_approved_by,manager_approved_at,lecturer_approved_at,updated_at,applied_at,shared_schedule_group_id,shared_schedule_offer_hash)"),
        ("events", "change_id,actor_id,action,note,previous_version,snapshot", "private.assignment_change_events", Expr::col("actor_id").eq(uid()).and(member("change_id", "consent_requests", "id")).and(Expr::col("action").is_in(["submit","accept","reject","withdraw","coordinate","apply","apply_staff_direct","apply_direct_correction"])), "insert"),
        ("audit", "actor_id,action,resource_id", "public.audit_events", Expr::col("actor_id").eq(uid()).and(member("resource_id", "consent_requests", "id")).and(Expr::col("action").is_in(["assignment.change.submit","assignment.change.accept","assignment.change.reject","assignment.change.withdraw","assignment.change.coordinate","assignment.change.apply","assignment.change.apply_direct_correction"])), "insert"),
        ("managers", "id", "public.profiles", Expr::col("active").and(manager_roles), "select"),
        ("notify", "user_id,kind,resource_id,read_at,created_at", "public.notifications", Expr::col("kind").eq("assignment_change").and(notification_requests), "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
        ("profiles", "id", "public.profiles", Expr::col("id").eq(uid()).or(member("id", "consent_requests", "lecturer_id")), "select,update(id)"),
    ])?;

    let replan_permission = action_path.and(manager);
    let root_row = Expr::col("id")
        .eq(key)
        .and(Expr::col("company_review_patch").is_null())
        .and(member("id", "change_visible", "id"));
    let run_for_root = Expr::col("id").in_subquery(replan_claim_column("course_run_id"));
    let job_for_root = Expr::col("id").in_subquery(replan_claim_column("job_id"));
    let sibling = Expr::col("requester_id")
        .eq(uid())
        .and(member("shared_schedule_group_id", "replan_root", "id"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "replan_claims"), "c")
                .and_where(
                    Expr::col(("c", "id")).equals(("assignment_change_requests", "claim_id")),
                )
                .and_where(
                    Expr::col(("c", "lecturer_id"))
                        .equals(("assignment_change_requests", "lecturer_id")),
                )
                .take(),
        ));
    let slots = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "replan_claims"), "c")
            .and_where(Expr::col(("c", "id")).equals(("assignment_sessions", "claim_id")))
            .and_where(
                Expr::col(("c", "lecturer_id")).equals(("assignment_sessions", "lecturer_id")),
            )
            .take(),
    );
    let amendments = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "consent_requests"), "r")
            .and_where(Expr::col(("r", "id")).equals(("assignment_amendments", "change_id")))
            .and_where(Expr::col(("r", "claim_id")).equals(("assignment_amendments", "claim_id")))
            .and_where(
                Expr::col(("r", "lecturer_id")).equals(("assignment_amendments", "lecturer_id")),
            )
            .and_where(
                Expr::col(("r", "manager_approved_by"))
                    .eq(Expr::col(("assignment_amendments", "manager_id")))
                    .and(Expr::col(("assignment_amendments", "approval_mode")).eq("consented"))
                    .and(Expr::col(("r", "status")).eq("accepted"))
                    .or(Expr::col(("assignment_amendments", "manager_id"))
                        .eq(uid())
                        .and(
                            Expr::col(("assignment_amendments", "approval_mode"))
                                .eq("staff_correction"),
                        )
                        .and(Expr::col(("r", "status")).eq("draft"))
                        .and(Expr::col(("r", "requester_id")).eq(uid()))),
            )
            .take(),
    );
    let students = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_participant_memberships"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "replan_runs"),
                "r",
                Expr::col(("r", "organisation_id")).equals(("m", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .and_where(Expr::col(("m", "status")).eq("active"))
            .and_where(Expr::col(("m", "user_id")).equals(("course_enrolments", "user_id")))
            .take(),
    );
    c.install_built("replan_", replan_permission, &[
        ("root", "id,claim_id", "private.assignment_change_requests", root_row, "select"),
        ("runs", "id,venue,organisation_id", "public.course_runs", run_for_root, "select,update(venue)"),
        ("jobs", "id,title,location,description,terms,amount,total_amount,rate_unit,lifecycle_version,terms_version,claim_deadline,status,capacity", "public.jobs", member("course_run_id", "replan_runs", "id").or(job_for_root), "select,update(capacity,title,location,description,terms,amount,total_amount,rate_unit,lifecycle_version,terms_version,claim_deadline)"),
        ("claims", "id,job_id,lecturer_id", "public.job_claims", member("job_id", "replan_jobs", "id").and(Expr::col("status").eq("confirmed")), "select,update(id)"),
        ("topics", "user_id,topic_id", "public.lecturer_topics", member("user_id", "replan_claims", "lecturer_id"), "select,update(topic_id)"),
        ("siblings", "id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,shared_schedule_group_id", "private.assignment_change_requests", sibling, "select,insert"),
        ("courses", "id,course_run_id,starts_at,ends_at", "public.course_sessions", member("course_run_id", "replan_runs", "id"), "select,insert(course_run_id,starts_at,ends_at),delete,update(starts_at,ends_at)"),
        ("offers", "id,job_id,course_session_id,starts_at,ends_at", "public.job_sessions", member("job_id", "replan_jobs", "id").and(Expr::col("course_session_id").is_null().or(member("course_session_id", "replan_courses", "id"))), "select,insert(job_id,course_session_id,starts_at,ends_at),delete,update(starts_at,ends_at)"),
        ("retired", "course_session_id,group_id,course_session,offer_sessions", "private.shared_course_retired_sessions", member("course_session_id", "replan_courses", "id").and(member("group_id", "consent_requests", "id")), "insert"),
        ("slots", "id,claim_id,lecturer_id,starts_at,ends_at,released_at", "public.assignment_sessions", slots, "select,insert(claim_id,lecturer_id,starts_at,ends_at),update(released_at)"),
        ("amendments", "id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode", "private.assignment_amendments", amendments, "select,insert"),
        ("ledger", "amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent", "private.assignment_financial_amendments", member("amendment_id", "replan_amendments", "id").and(member("claim_id", "replan_claims", "id")), "insert"),
        ("outdated", "session_id,amendment_id", "private.assignment_session_supersessions", member("session_id", "replan_slots", "id").and(member("amendment_id", "replan_amendments", "id")), "insert"),
        ("readiness", "course_run_id,meeting_url,version,updated_at", "private.course_readiness_settings", member("course_run_id", "replan_runs", "id"), "select,insert(course_run_id,meeting_url,version),update(meeting_url,version,updated_at)"),
        ("ready_events", "course_run_id,actor_id,action,details", "private.course_readiness_events", Expr::col("actor_id").eq(uid()).and(member("course_run_id", "replan_runs", "id")).and(Expr::col("action").eq("assignment_amendment")), "insert"),
        ("company", "id", "public.organisations", member("id", "replan_runs", "organisation_id").and(Expr::col("archived_at").is_null()), "select,update(id)"),
        ("premium", "organisation_id", "private.company_premium_settings", member("organisation_id", "replan_company", "id").and(Expr::col("enabled")).and(Expr::col("activation")), "select,update(organisation_id)"),
        ("students", "user_id,course_run_id", "public.course_enrolments", member("course_run_id", "replan_runs", "id").and(Expr::col("status").eq("enrolled")).and(students), "select"),
        ("notify", "user_id,kind,resource_id,read_at,created_at", "public.notifications", Expr::col("kind").eq("course_schedule_changed").and(member("resource_id", "replan_runs", "id")).and(member("user_id", "replan_students", "user_id")), "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_and_replan_commands_keep_their_scopes_and_grants() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("consent_writer"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("/rpc/assignment_change_action"));
        assert!(sql.contains("consent_requests"));
        assert!(sql.contains("replan_claims"));
        assert!(sql.contains("company_review_patch"));
        assert!(sql.contains("update(status,version,manager_approved_by,manager_approved_at,lecturer_approved_at,updated_at,applied_at,shared_schedule_group_id,shared_schedule_offer_hash)"));
        assert!(
            sql.contains(
                "insert(course_run_id,starts_at,ends_at),delete,update(starts_at,ends_at)"
            )
        );
        assert!(sql.contains("assignment_amendment"));
    }
}
