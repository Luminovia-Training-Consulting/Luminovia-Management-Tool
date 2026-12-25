//! Core QA utilities: re-exports reusable helpers from `luminovia-test-support`
//! and hosts DB-coupled accounting evidence seeding helpers.

pub use luminovia_test_support::{
    CatchUnwindFuture, LoopbackHttpUrl, QaError, Utf8StreamCollector, accounting_test_pdf,
    assert_json_num_eq, collect_utf8, load_env_file, migration_map, migration_names,
    parse_loopback_http_url, parse_loopback_url, random_uuid, read_migration_text, repo_root,
    run_bounded, sha256_hex, test_workspace_root,
};

use super::db::{TestDatabase, quote_sql};

/// Seeded document metadata returned by [`seed_accounting_evidence_document`].
#[derive(Debug, Clone)]
pub struct AccountingEvidenceSeed {
    pub document: String,
    pub version: String,
    pub sha: String,
}

/// Registers fictional PDF metadata without touching Storage, matching
/// `seedAccountingEvidenceDocument` in `scripts/testing/accounting-pdf.mjs`.
pub async fn seed_accounting_evidence_document(
    db: &TestDatabase,
    owner: &str,
    status: &str,
    same_hash: Option<&str>,
) -> Result<AccountingEvidenceSeed, QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let sha = match same_hash {
        Some(h) => h.to_owned(),
        None => sha256_hex(document.as_bytes()),
    };
    let obj_path = format!("{owner}/{version}");
    let stmt = format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\
           values({doc},{own},{own},'personal','material','Fictional evidence.pdf','application/pdf',100,{st},{k});\
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\
           values({ver},{doc},{own},{k},1,{obj},'Fictional evidence.pdf','application/pdf',100,{sha_q},{st});\
         update public.documents set current_version_id={ver} where id={doc};",
        doc = quote_sql(&document),
        own = quote_sql(owner),
        st = quote_sql(status),
        k = quote_sql(&key),
        ver = quote_sql(&version),
        obj = quote_sql(&obj_path),
        sha_q = quote_sql(&sha),
    );
    db.sql(&stmt).await?;
    Ok(AccountingEvidenceSeed {
        document,
        version,
        sha,
    })
}
