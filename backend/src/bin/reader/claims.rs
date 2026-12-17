use super::{Projection, commands::Commands};
#[path = "claims/evidence.rs"]
mod evidence;
#[path = "claims/intakes.rs"]
mod intakes;
#[path = "claims/scope.rs"]
mod scope;
#[path = "claims/write_mutate.rs"]
mod write_mutate;
#[path = "claims/write_read.rs"]
mod write_read;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("receivable_actor", scope::receivable_actor()),
    built_view!("receivable_ledger", scope::receivable_ledger()),
    built_view!("receivable_releases", scope::receivable_releases()),
    built_view!(
        "receivable_replacements",
        intakes::receivable_replacements()
    ),
    built_view!("receivable_intakes", intakes::receivable_intakes()),
    built_view!("receivable_pending", intakes::receivable_pending()),
    built_view!("receivable_approved", intakes::receivable_approved()),
    built_view!("receivable_numbers", evidence::receivable_numbers()),
    built_view!("receivable_original", evidence::receivable_original()),
    built_view!("receivable_proof", evidence::receivable_proof()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_read::commands(c)?;
    write_mutate::commands(c)
}

#[test]
fn receivable_commands_keep_credit_proof_and_review_scope() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("receivable_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("private.receivable_credit"));
    assert!(sql.contains(r#""version_key""#));
    assert!(sql.contains("/rpc/register_customer_credit_note"));
    assert!(sql.contains("grant select,delete on private.receivable_release to authenticated"));
}

#[test]
fn receivable_actor_normalizes_cleared_session_keys_and_proof_tracks_shared_files() {
    use sea_query::PostgresQueryBuilder;
    let actor = scope::receivable_actor().to_string(PostgresQueryBuilder);
    for pin in ["bill_org", "bill_key", "bill_version", "bill_selected"] {
        assert!(
            actor.contains(&format!(
                "NULLIF(pg_catalog.current_setting('luminovia.{pin}', TRUE), '')"
            )),
            "{pin}"
        );
    }
    let proof = evidence::receivable_proof().to_string(PostgresQueryBuilder);
    for related in [
        "messages",
        "invoices",
        "contracts",
        "qualification_evidence",
        "course_exam_documents",
        "course_attendance_evidence",
        "course_resources",
        "wiki_revision_attachments",
    ] {
        assert!(proof.contains(&format!("\"{related}\"")), "{related}");
    }
    assert!(proof.contains(r#""u"."id" <> "v"."id""#));
    assert!(proof.contains(r#""i"."status" = 'approving'"#));
}
