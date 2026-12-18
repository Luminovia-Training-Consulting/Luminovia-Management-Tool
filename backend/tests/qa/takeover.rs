//! Fictional takeover fixtures mirroring `scripts/testing/takeover-fixtures.mjs`.

use super::db::{TestDatabase, quote_sql};
use super::util::{QaError, random_uuid};

async fn insert_clean_file(
    db: &TestDatabase,
    owner: &str,
    kind: &str,
    scanner: Option<&str>,
) -> Result<(String, String, String), QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let request = random_uuid();
    let hash = "a".repeat(64);
    let obj_path = format!("{owner}/{version}");
    let scanner_sql = match scanner {
        Some(s) => quote_sql(s),
        None => "null".to_owned(),
    };
    let stmt = format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\
           values ({doc},{own},{own},'personal',{k},'Fixture.pdf','application/pdf',1,'clean',{req});\
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)\
           values ({ver},{doc},{own},{req},1,{obj},'Fixture.pdf','application/pdf',1,'clean',{h},{sc});\
         update public.documents set current_version_id={ver} where id={doc};",
        doc = quote_sql(&document),
        own = quote_sql(owner),
        k = quote_sql(kind),
        req = quote_sql(&request),
        ver = quote_sql(&version),
        obj = quote_sql(&obj_path),
        h = quote_sql(&hash),
        sc = scanner_sql,
    );
    db.sql(&stmt).await?;
    Ok((document, version, hash))
}

/// Provisions passed CV scan records and optional active contracts for
/// fictional lecturers, mirroring `takeoverLecturerFixtures`.
pub async fn takeover_lecturer_fixtures(
    db: &TestDatabase,
    lecturers: &[&str],
    with_contract: bool,
) -> Result<(), QaError> {
    for &lecturer in lecturers {
        insert_clean_file(db, lecturer, "cv", None).await?;
    }
    if with_contract && !lecturers.is_empty() {
        let values = lecturers
            .iter()
            .map(|id| format!("({},'active','2000-01-01Z',1)", quote_sql(id)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version) values {values}"
        ))
        .await?;
    }
    Ok(())
}

/// Files a cleared agreement for a fictional organisation, mirroring
/// `takeoverCompanyFixture`.
pub async fn takeover_company_fixture(
    db: &TestDatabase,
    owner: &str,
    company: &str,
) -> Result<(), QaError> {
    let (document, version, hash) = insert_clean_file(
        db,
        owner,
        "organisation_contract",
        Some("Luminovia file format validation v1"),
    )
    .await?;
    db.sql(&format!(
        "insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at)\
         values ({},{},{},{},now())",
        quote_sql(&document),
        quote_sql(&version),
        quote_sql(company),
        quote_sql(&hash),
    ))
    .await?;
    Ok(())
}
