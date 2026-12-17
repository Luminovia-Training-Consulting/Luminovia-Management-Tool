use super::{Projection, commands::Commands};

#[path = "commercial/companies.rs"]
mod companies;
#[path = "commercial/contracts.rs"]
mod contracts;
#[path = "commercial/spend.rs"]
mod spend;
#[path = "commercial/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("commercial_scope", contracts::commercial_scope()),
    built_view!("commercial_accounts", contracts::commercial_accounts()),
    built_view!("commercial_contracts", contracts::commercial_contracts()),
    built_view!("spend_companies", companies::spend_companies()),
    built_view!("spend_requests", companies::spend_requests()),
    built_view!("spend_offers", companies::spend_offers()),
    built_view!("spend_claims", spend::spend_claims()),
    built_view!("spend_teachers", spend::spend_teachers()),
    built_view!("spend_members", spend::spend_members()),
    built_view!("spend_ledger", spend::spend_ledger()),
];

pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(access)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn commercial_receipts_and_audits_keep_restricted_writes() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("commercial_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("contract.status_changed"));
        assert!(sql.contains("contract.receipt_acknowledged"));
        assert!(sql.contains(r#""c"."document_version_id" IS NOT NULL"#));
        assert!(sql.contains(r#""contract_acceptances"."document_sha256""#));
    }

    #[test]
    fn spending_keeps_request_payload_and_confirmed_claim_scope() {
        let requests = companies::spend_requests().to_string(PostgresQueryBuilder);
        assert!(
            requests.contains(r#"pg_catalog.jsonb_exists("r"."payload", 'own_lecturers_only')"#)
        );
        assert!(requests.contains(r#""o"."organisation_id" = "r"."organisation_id""#));
        let claims = spend::spend_claims().to_string(PostgresQueryBuilder);
        assert!(claims.contains(r#""c"."status" = 'confirmed'"#));
        assert!(claims.contains(r#""private"."spend_companies""#));
    }
}
