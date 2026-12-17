use std::collections::{BTreeMap, BTreeSet};

use luminovia_backend::identifiers::canonical_uuid;
use reqwest::{Method, RequestBuilder, header::CONTENT_RANGE};
use serde::Deserialize;
use serde_json::json;

const MAX_OWNER_IDS: usize = 64;
const MAX_DOCUMENTS: usize = 512;
const MAX_VERSIONS: usize = 512;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
struct DocumentRow {
    id: String,
    owner_id: String,
}

#[derive(Debug, Deserialize)]
struct VersionRow {
    id: String,
    document_id: String,
    object_path: String,
}

fn owned_object_path(path: &str, owner: &str, document: &str, version: &str) -> bool {
    let mut parts = path.split('/');
    parts.next() == Some(owner)
        && parts.next() == Some(document)
        && parts.next() == Some(version)
        && parts.next().is_none()
}

async fn fetch_rows<T: for<'de> Deserialize<'de>>(
    request: RequestBuilder,
    max_rows: usize,
) -> Result<Vec<T>, &'static str> {
    let response = request
        .header("Prefer", "count=exact")
        .header("Range", format!("0-{}", max_rows.saturating_sub(1)))
        .send()
        .await
        .map_err(|_| "QA cleanup request failed")?;
    if !response.status().is_success() {
        return Err("QA cleanup request was rejected");
    }
    let total = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit_once('/').map(|(_, total)| total))
        .and_then(|total| total.parse::<usize>().ok())
        .ok_or("QA cleanup row count was unavailable")?;
    if total > max_rows {
        return Err("QA cleanup row count exceeded its bound");
    }
    let body = super::samples::body(response, MAX_RESPONSE_BYTES)
        .await
        .ok_or("QA cleanup response exceeded its bound")?;
    let rows: Vec<T> =
        serde_json::from_slice(&body).map_err(|_| "QA cleanup response was invalid")?;
    if rows.len() != total {
        return Err("QA cleanup response was truncated");
    }
    Ok(rows)
}

async fn completed(request: RequestBuilder) -> Result<(), &'static str> {
    let response = request
        .send()
        .await
        .map_err(|_| "QA cleanup request failed")?;
    if !response.status().is_success() {
        return Err("QA cleanup request was rejected");
    }
    let _ = super::samples::body(response, MAX_RESPONSE_BYTES)
        .await
        .ok_or("QA cleanup response exceeded its bound")?;
    Ok(())
}

fn in_filter(ids: &[String]) -> String {
    format!("in.({})", ids.join(","))
}

/// Delete only documents, versions, storage objects and personal events that
/// are provably owned by the disposable fixture accounts.
pub(super) async fn rows(
    fixture: &super::fixture::Fixture,
    owned_ids: &[String],
) -> Result<(), &'static str> {
    if owned_ids.is_empty() {
        return Ok(());
    }
    if owned_ids.len() > MAX_OWNER_IDS
        || owned_ids.iter().any(|id| !canonical_uuid(id))
        || owned_ids.iter().collect::<BTreeSet<_>>().len() != owned_ids.len()
    {
        return Err("QA cleanup owner list was invalid");
    }

    let owners_filter = in_filter(owned_ids);
    let documents: Vec<DocumentRow> = fetch_rows(
        fixture.service(Method::GET, "/rest/v1/documents").query(&[
            ("select", "id,owner_id"),
            ("owner_id", owners_filter.as_str()),
        ]),
        MAX_DOCUMENTS,
    )
    .await?;
    let owner_set: BTreeSet<&str> = owned_ids.iter().map(String::as_str).collect();
    let mut document_owners = BTreeMap::new();
    for document in documents {
        if !canonical_uuid(&document.id)
            || !owner_set.contains(document.owner_id.as_str())
            || document_owners
                .insert(document.id, document.owner_id)
                .is_some()
        {
            return Err("QA cleanup returned a document outside fixture ownership");
        }
    }
    let document_ids: Vec<String> = document_owners.keys().cloned().collect();
    if !document_ids.is_empty() {
        let document_filter = in_filter(&document_ids);
        let versions: Vec<VersionRow> = fetch_rows(
            fixture
                .service(Method::GET, "/rest/v1/document_versions")
                .query(&[
                    ("select", "id,document_id,object_path"),
                    ("document_id", document_filter.as_str()),
                ]),
            MAX_VERSIONS,
        )
        .await?;
        let mut seen_versions = BTreeSet::new();
        let mut paths = Vec::with_capacity(versions.len());
        for version in versions {
            let Some(owner) = document_owners.get(&version.document_id) else {
                return Err("QA cleanup returned a version outside fixture ownership");
            };
            if !canonical_uuid(&version.id)
                || !owned_object_path(
                    &version.object_path,
                    owner,
                    &version.document_id,
                    &version.id,
                )
                || !seen_versions.insert(version.id)
            {
                return Err("QA cleanup returned an invalid owned storage path");
            }
            paths.push(version.object_path);
        }
        if !paths.is_empty() {
            for bucket in ["portal-quarantine", "portal-clean"] {
                completed(
                    fixture
                        .service(Method::DELETE, &format!("/storage/v1/object/{bucket}"))
                        .json(&json!({"prefixes": &paths})),
                )
                .await?;
            }
        }
        completed(
            fixture
                .service(Method::PATCH, "/rest/v1/documents")
                .query(&[("id", &in_filter(&document_ids))])
                .json(&json!({"current_version_id": null})),
        )
        .await?;
        completed(
            fixture
                .service(Method::DELETE, "/rest/v1/document_versions")
                .query(&[("document_id", &in_filter(&document_ids))]),
        )
        .await?;
        completed(
            fixture
                .service(Method::DELETE, "/rest/v1/documents")
                .query(&[("id", &in_filter(&document_ids))]),
        )
        .await?;
    }
    completed(
        fixture
            .service(Method::DELETE, "/rest/v1/personal_events")
            .query(&[("user_id", &in_filter(owned_ids))]),
    )
    .await?;
    completed(
        fixture
            .service(Method::DELETE, "/rest/v1/audit_events")
            .query(&[("actor_id", &in_filter(owned_ids))]),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_path_must_match_owner_document_and_version() {
        let owner = "11b11111-2222-4333-8444-555555555555";
        let document = "22b22222-2222-4333-8444-555555555555";
        let version = "33b33333-2222-4333-8444-555555555555";
        assert!(owned_object_path(
            &format!("{owner}/{document}/{version}"),
            owner,
            document,
            version
        ));
        assert!(!owned_object_path(
            &format!("{owner}/{document}/{version}/extra"),
            owner,
            document,
            version
        ));
        assert!(!owned_object_path(
            &format!("{document}/{document}/{version}"),
            owner,
            document,
            version
        ));
        assert!(canonical_uuid(owner));
        assert!(!canonical_uuid(&owner.to_uppercase()));
    }
}
