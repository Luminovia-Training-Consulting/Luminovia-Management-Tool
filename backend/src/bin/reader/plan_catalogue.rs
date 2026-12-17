use super::{Projection, commands::Commands};
#[path = "plan_catalogue/facts.rs"]
mod facts;
#[path = "plan_catalogue/import.rs"]
mod import;
#[path = "plan_catalogue/scope.rs"]
mod scope;
#[path = "plan_catalogue/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_cat_actor", scope::plan_cat_actor()),
    built_view!("plan_cat_job", scope::plan_cat_job()),
    built_view!("plan_cat_busy", scope::plan_cat_busy()),
    built_view!("plan_cat_quote", facts::plan_cat_quote()),
    built_view!("plan_cat_previous", facts::plan_cat_previous()),
    built_view!("plan_cat_assigned", facts::plan_cat_assigned()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)?;
    import::commands(c)
}

#[test]
fn import_receipt_writes_scope_drafts_and_recorded_jobs_separately() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("plan_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let body = |view| {
        sql.split_once(&format!("create or replace view private.{view} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    };
    let recorded = body("plan_cat_receipts");
    assert!(recorded.contains(r#""private"."plan_cat_job""#));
    assert!(recorded.contains(r#""owner_organisation_id""#));
    let draft = body("plan_cat_draft_receipts");
    assert!(draft.contains(r#""job_id" IS NULL"#));
    assert!(draft.contains(r#""r"."template_id" = "t"."id""#));
    assert!(draft.contains(r#"NOT "r"."published""#));
}
