use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

pub(super) fn validate(
    files: &BTreeMap<&str, &[u8]>,
    revision: &str,
    edition: &str,
) -> Result<(), &'static str> {
    let sbom = files.get("api/browser-sbom.cdx.json");
    let notices = files.get("api/dependency-licenses.txt");
    if sbom.is_none() && notices.is_none() {
        return Ok(());
    }
    let (Some(sbom), Some(notices)) = (sbom, notices) else {
        return Err("Incomplete Academy browser dependency inventory.");
    };
    let doc: Value = serde_json::from_slice(sbom)
        .map_err(|_| "Academy browser dependency inventory differs from the signed delivery.")?;
    let props = doc
        .pointer("/metadata/properties")
        .and_then(Value::as_array);
    let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(notices));
    if doc["bomFormat"] != "CycloneDX"
        || doc["specVersion"] != "1.6"
        || doc["version"] != 1
        || doc
            .pointer("/metadata/component/version")
            .and_then(Value::as_str)
            != Some(revision)
        || props.is_none_or(|p| {
            p.iter().filter(|x| x["name"] == "academy:edition").count() != 1
                || !p
                    .iter()
                    .any(|x| x["name"] == "academy:edition" && x["value"] == edition)
                || p.iter()
                    .filter(|x| x["name"] == "academy:dependency-notices-sha256")
                    .count()
                    != 1
                || !p.iter().any(|x| {
                    x["name"] == "academy:dependency-notices-sha256" && x["value"] == digest
                })
        })
        || doc
            .pointer("/components")
            .and_then(Value::as_array)
            .is_none_or(|c| c.is_empty())
    {
        return Err("Academy browser dependency inventory differs from the signed delivery.");
    }
    let components = doc["components"]
        .as_array()
        .ok_or("Academy browser dependency inventory differs from the signed delivery.")?;
    let mut refs = HashSet::new();
    let mut has_worker = false;
    for c in components {
        let invalid = "Academy browser dependency does not resolve to a delivered file.";
        let ref_id = c["bom-ref"].as_str().ok_or(invalid)?;
        let component_files = c["properties"].as_array().ok_or(invalid)?;
        if ref_id.is_empty()
            || !refs.insert(ref_id)
            || !matches!(c["type"].as_str(), Some("file" | "library"))
            || c["name"].as_str().is_none_or(str::is_empty)
            || c["version"].as_str().is_none_or(str::is_empty)
            || c["licenses"].as_array().is_none_or(|x| x.is_empty())
            || component_files.is_empty()
            || component_files.iter().any(|p| {
                p["name"] != "academy:shipped-in"
                    || p["value"].as_str().is_none_or(|path| {
                        path == "api/browser-sbom.cdx.json"
                            || path == "api/dependency-licenses.txt"
                            || !files.contains_key(path)
                    })
            })
        {
            return Err(invalid);
        }
        has_worker |= component_files.iter().any(|p| {
            p["value"]
                .as_str()
                .is_some_and(|s| s.starts_with("workbox-"))
        });
    }
    if !has_worker {
        return Err("Academy browser inventory omits the delivered worker dependencies.");
    }
    Ok(())
}
