//! Only accept a grant for this exact clean object from the caller-scoped projection.
use super::Kind;
use serde_json::Value;

pub(super) fn validate(
    kind: Kind,
    target: &str,
    version: &str,
    grant: &Value,
    metadata: &Value,
) -> bool {
    let document = &metadata["document"];
    if !metadata["size_bytes"]
        .as_u64()
        .is_some_and(|size| size > 0 && size <= crate::upload_policy::MAX_FILE_SIZE as u64)
        || !metadata["sha256"].as_str().is_some_and(super::digest)
        || grant["sha256"] != metadata["sha256"]
        || grant["version_id"] != version
        || grant["document_id"] != metadata["document_id"]
        || metadata["status"] != "clean"
        || !document["deleted_at"].is_null()
    {
        return false;
    }
    match kind {
        Kind::Certificate => {
            grant["id"] == target
                && grant["name"] == metadata["original_name"]
                && grant["user_id"] == document["owner_id"]
                && document["scope"] == "personal"
                && document["kind"] == "certificate"
        }
        Kind::Contract => {
            version == target
                && grant["user_id"] == document["owner_id"]
                && grant["file_name"] == metadata["original_name"]
                && metadata["mime_type"] == "application/pdf"
                && document["scope"] == "personal"
                && document["kind"] == "contract"
        }
        Kind::OrganisationContract => {
            grant["document_id"] == target
                && grant["file_name"] == metadata["original_name"]
                && metadata["mime_type"] == "application/pdf"
                && document["kind"] == "organisation_contract"
        }
        _ => false,
    }
}
