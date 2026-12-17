//! Single-course facts for the privileged JSON editor. The plan actor is
//! checked again here because a plan can change its own account roles.
use super::{Projection, commands::Commands};
#[path = "plan_course_tools/facts.rs"]
mod facts;
#[path = "plan_course_tools/scope.rs"]
mod scope;
#[path = "plan_course_tools/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_tool_scope", scope::plan_tool_scope()),
    built_view!("plan_tool_sessions", scope::plan_tool_sessions()),
    built_view!("plan_tool_staff", scope::plan_tool_staff()),
    built_view!("plan_tool_readiness", scope::plan_tool_readiness()),
    built_view!("plan_tool_editors", facts::plan_tool_editors()),
    built_view!("plan_tool_exam", facts::plan_tool_exam()),
    built_view!("plan_tool_quiz", facts::plan_tool_quiz()),
    built_view!("plan_tool_shares", facts::plan_tool_shares()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn course_tools_keep_outline_file_ownership_and_staff_visibility() {
    use sea_query::PostgresQueryBuilder;
    let staff = scope::plan_tool_staff().to_string(PostgresQueryBuilder);
    assert!(staff.starts_with("SELECT DISTINCT"));
    assert!(staff.contains(r#""d"."owner_id" = "v"."uploaded_by""#));
    assert!(staff.contains(r#""s"."released_at" IS NULL"#));
    assert!(staff.contains(r#""f"."id" AS "file_id""#));
    assert!(staff.contains(r#""v"."sha256" ~ '^[0-9a-f]{64}$'"#));
    // Permission may be granted by a role other than the admin role.
    assert!(staff.contains(r#""u"."role" = 'admin'"#));
    assert!(staff.contains(r#""x"."permission" = 'jobs.manage'"#));
    assert_eq!(staff.matches(r#""public"."user_roles""#).count(), 3);
}
