use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn discovery_labels_belong_to_visible_document_and_session_user() {
    let sql = catalogue::filing_search().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#"LEFT JOIN "private"."document_organisation" AS "o""#));
    assert!(sql.contains(r#""o"."document_id" = "d"."id" AND "o"."user_id" = auth.uid()"#));
    assert!(sql.contains(r#"AS "personal_version""#));
}

#[test]
fn evidence_and_activation_keep_their_document_and_organisation_pins() {
    let sql = filing_evidence().to_string(PostgresQueryBuilder);
    for pin in [
        r#""d"."current_version_id" = "v"."id""#,
        r#""x"."session_id" = "c"."session_key""#,
        r#""x"."expected_sha256" = "v"."sha256""#,
        r#""x"."release_commit" = "c"."installed_release""#,
    ] {
        assert!(sql.contains(pin), "{pin} missing from {sql}");
    }
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("filing_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let premium = definition(&sql, "premium");
    assert!(premium.contains(r#"SELECT "organisation_id" FROM "private"."filing_course""#));
    assert!(premium.contains(r#""enabled" AND "activation""#));
}

#[test]
fn historical_contract_and_invoice_versions_protect_the_document() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("filing_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let protected = definition(&sql, "protected");
    assert!(protected.contains("UNION ALL"));
    for field in [
        r#""v"."document_id""#,
        r#""v"."id""#,
        r#""public"."contracts""#,
        r#""public"."invoices""#,
    ] {
        assert!(
            protected.contains(field),
            "{field} missing from {protected}"
        );
    }
    assert!(protected.contains("select id from public.documents"));
    assert!(!protected.contains("current_version_id"));
    assert!(sql.contains("grant select(id) on private.filing_protected to authenticated"));
}

fn definition<'a>(sql: &'a str, name: &str) -> &'a str {
    sql.split_once(&format!("create or replace view private.filing_{name} "))
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
}
