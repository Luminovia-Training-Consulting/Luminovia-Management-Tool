//! Notification grants use the exact saved LMS row and its current authorized
//! course scope. Recipient groups carry only identifiers.
use super::{Projection, commands::Commands};
#[path = "learning_notices/hooks.rs"]
mod hooks;
pub(super) use hooks::{install, trigger_pins};

use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};
#[path = "learning_notices/extra.rs"]
mod extra;
#[path = "learning_notices/recipients.rs"]
mod recipients;
#[path = "learning_notices/request.rs"]
mod request;
#[path = "learning_notices/scope.rs"]
mod scope;
#[path = "learning_notices/workspace.rs"]
mod workspace;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "learning_notice_request",
        request::learning_notice_request()
    ),
    built_view!("learning_notice_scope_workspace", scope::scope_workspace()),
    built_view!(
        "learning_notice_scope_session_attendance",
        scope::scope_session_attendance()
    ),
    built_view!("learning_notice_scope_bank_quiz", scope::scope_bank_quiz()),
    built_view!("learning_notice_scope_weighted", scope::scope_weighted()),
    built_view!("learning_notice_scope_exam", scope::scope_exam()),
    built_view!("learning_notice_scope_enrolled", scope::scope_enrolled()),
    built_view!(
        "learning_notice_scope_participant_enrolled",
        scope::scope_participant_enrolled()
    ),
    built_view!("learning_notice_scope_assigned", scope::scope_assigned()),
    built_view!("learning_notice_scope", scope::learning_notice_scope()),
    built_view!(
        "learning_notice_workspace_facts_workspace",
        workspace::facts_workspace()
    ),
    built_view!(
        "learning_notice_workspace_facts_session_attendance",
        workspace::facts_session_attendance()
    ),
    built_view!(
        "learning_notice_workspace_facts_bank_quiz",
        workspace::facts_bank_quiz()
    ),
    built_view!(
        "learning_notice_workspace_facts",
        workspace::learning_notice_workspace_facts()
    ),
    built_view!(
        "learning_notice_recipients_workspace",
        recipients::workspace_from("learning_notice_workspace_facts_workspace")
    ),
    built_view!(
        "learning_notice_recipients_session_attendance",
        recipients::workspace_from("learning_notice_workspace_facts_session_attendance")
    ),
    built_view!(
        "learning_notice_recipients_bank_quiz",
        recipients::workspace_from("learning_notice_workspace_facts_bank_quiz")
    ),
    built_view!(
        "learning_notice_recipients_weighted",
        extra::weighted_from("learning_notice_scope_weighted")
    ),
    built_view!(
        "learning_notice_recipients_exam",
        extra::exam_from("learning_notice_scope_exam")
    ),
    built_view!(
        "learning_notice_recipients_enrolled",
        extra::enrolled_from("learning_notice_scope_enrolled")
    ),
    built_view!(
        "learning_notice_recipients_participant_enrolled",
        extra::enrolled_from("learning_notice_scope_participant_enrolled")
    ),
    built_view!(
        "learning_notice_recipients_assigned",
        extra::assigned_from("learning_notice_scope_assigned")
    ),
    built_view!("learning_notice_recipients", learning_notice_recipients()),
];

fn learning_notice_recipients() -> SelectStatement {
    recipients::workspace()
        .union(UnionType::All, extra::weighted())
        .union(UnionType::All, extra::exam())
        .union(UnionType::All, extra::enrolled())
        .union(UnionType::All, extra::assigned())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    for (suffix, scope_view, recipients_view) in [
        (
            "write_workspace",
            "learning_notice_scope_workspace",
            "learning_notice_recipients_workspace",
        ),
        (
            "write_session_attendance",
            "learning_notice_scope_session_attendance",
            "learning_notice_recipients_session_attendance",
        ),
        (
            "write_bank_quiz",
            "learning_notice_scope_bank_quiz",
            "learning_notice_recipients_bank_quiz",
        ),
        (
            "write_weighted",
            "learning_notice_scope_weighted",
            "learning_notice_recipients_weighted",
        ),
        (
            "write_exam",
            "learning_notice_scope_exam",
            "learning_notice_recipients_exam",
        ),
        (
            "write_enrolled",
            "learning_notice_scope_enrolled",
            "learning_notice_recipients_enrolled",
        ),
        (
            "write_participant_enrolled",
            "learning_notice_scope_participant_enrolled",
            "learning_notice_recipients_participant_enrolled",
        ),
        (
            "write_assigned",
            "learning_notice_scope_assigned",
            "learning_notice_recipients_assigned",
        ),
        (
            "write",
            "learning_notice_scope",
            "learning_notice_recipients",
        ),
    ] {
        let scope = Query::select().expr(1).from(("private", scope_view)).take();
        let recipients = Query::select()
            .columns(["user_id", "kind", "resource_id"])
            .from(("private", recipients_view))
            .take();
        c.install_built(
            "learning_notice_",
            Expr::exists(scope),
            &[(
                suffix,
                "user_id,kind,resource_id,created_at,read_at",
                "public.notifications",
                Expr::tuple([
                    Expr::col("user_id"),
                    Expr::col("kind"),
                    Expr::col("resource_id"),
                ])
                .in_subquery(recipients),
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            )],
        )?;
    }
    Ok(())
}

#[test]
fn notice_recipients_deduplicate_workspace_groups_and_keep_exact_row_gates() {
    use sea_query::PostgresQueryBuilder;
    let recipients = learning_notice_recipients().to_string(PostgresQueryBuilder);
    assert_eq!(recipients.matches(" UNION ALL ").count(), 4);
    assert_eq!(recipients.matches(" UNION ").count(), 7);
    assert!(recipients.contains("LIMIT 1 OFFSET 1"));
    assert!(recipients.contains(r#""t"."released_by" = "a"."actor""#));
    assert!(recipients.contains(r#""pref"."job_updates""#));
    let workspace = workspace::learning_notice_workspace_facts().to_string(PostgresQueryBuilder);
    assert_eq!(workspace.matches(" UNION ALL ").count(), 5);
    assert!(workspace.contains(r#""r"."version_id" = "a"."row_id""#));
    assert!(workspace.contains(r#""r"."audience" = "a"."qualifier""#));
}

#[test]
fn learning_notice_scopes_isolate_each_writer_view() {
    use sea_query::PostgresQueryBuilder;
    let all_writers = [
        "ws_writer",
        "att_session",
        "assessment_course",
        "grading_subject",
        "enrol_target",
        "participant_target",
        "coursework_scope",
    ];
    for (name, stmt, expected_writer) in [
        ("workspace", scope::scope_workspace(), "ws_writer"),
        (
            "session_attendance",
            scope::scope_session_attendance(),
            "att_session",
        ),
        ("bank_quiz", scope::scope_bank_quiz(), "assessment_course"),
        ("weighted", scope::scope_weighted(), "grading_subject"),
        ("exam", scope::scope_exam(), "assessment_course"),
        ("enrolled", scope::scope_enrolled(), "enrol_target"),
        (
            "participant_enrolled",
            scope::scope_participant_enrolled(),
            "participant_target",
        ),
        ("assigned", scope::scope_assigned(), "coursework_scope"),
    ] {
        let sql = stmt.to_string(PostgresQueryBuilder);
        assert!(
            sql.contains(&format!(r#""private"."{expected_writer}""#)),
            "{name} missing {expected_writer}"
        );
        for other in all_writers
            .iter()
            .filter(|writer| **writer != expected_writer)
        {
            assert!(
                !sql.contains(&format!(r#""private"."{other}""#)),
                "{name} leaked unrelated writer {other}"
            );
        }
    }
}
