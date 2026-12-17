//! Access-filtered source rows. No aggregate or status calculation in the views.
use super::Projection;
#[path = "learning/history.rs"]
mod history;
#[path = "learning/identity.rs"]
mod identity;
#[path = "learning/pins.rs"]
mod pins;
#[path = "learning/roster.rs"]
mod roster;
#[path = "learning/runs.rs"]
mod runs;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("learning_actor", identity::learning_actor()),
    built_view!("learning_organisations", identity::learning_organisations()),
    built_view!("learning_teachers", identity::learning_teachers()),
    built_view!("learning_clients", runs::learning_clients()),
    built_view!("learning_runs_v2", runs::learning_runs_v2()),
    built_view!("learning_slots", runs::learning_slots()),
    built_view!("learning_roster", roster::learning_roster()),
    built_view!("learning_certificates", roster::learning_certificates()),
    built_view!("learning_marks", roster::learning_marks()),
    built_view!("learning_quizzes", history::learning_quizzes()),
    built_view!("learning_grade_history", history::learning_grade_history()),
    built_view!(
        "learning_submission_history",
        history::learning_submission_history()
    ),
    built_view!("learning_pin_numbers", pins::learning_pin_numbers()),
    built_view!(
        "learning_pinned_decisions",
        pins::learning_pinned_decisions()
    ),
];

#[test]
fn learning_run_names_share_the_access_check_without_widening_run_scope() {
    use sea_query::PostgresQueryBuilder;
    let sql = runs::learning_runs_v2().to_string(PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""private"."reader_customer_runs""#).count(),
        1
    );
    assert!(sql.contains(r#"THEN "o"."name" END) AS "organisation""#));
    assert!(sql.contains(r#"THEN "cl"."name" END) AS "class_name""#));
    let gate = sql.rsplit_once(" WHERE ").unwrap().1;
    assert!(gate.contains(r#""r"."archived_at" IS NULL"#));
    assert!(gate.contains(r#""access"."assigned""#));
    assert!(!gate.contains("customer_visible"));
}
