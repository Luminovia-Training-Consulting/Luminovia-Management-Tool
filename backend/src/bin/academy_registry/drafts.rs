#[path = "../common/academy_runtime.rs"]
mod identity;
use super::{Digest, Sha256, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;

/// The v1 identity binds to the request alone. The approval binds to every
/// byte of its schema-normalized JS encoding, including object key order.
pub(super) fn plan(input: &Value) -> Option<Value> {
    let mut requests = HashSet::new();
    let mut domains = HashSet::new();
    let mut roots = BTreeSet::new();
    let mut existing = None;
    let candidate = input.get("candidate");
    let checking = input["action"] == "verify-drafts";
    let mut result = Vec::new();
    let records = input["drafts"].as_array()?;
    let preview = input["action"] == "draft-plan";
    if preview && records.len() != 1 {
        return None;
    }
    for (index, record) in records.iter().chain(candidate).enumerate() {
        let wire = if checking {
            record["wire"].as_str()?
        } else {
            record.as_str()?
        };
        let draft: Value = serde_json::from_str(wire).ok()?;
        let request = draft["request_id"].as_str()?;
        let target = &draft["target"];
        let host = target["host_reference"].as_str()?;
        let directory = target["runtime_directory"].as_str()?;
        let mut id = Sha256::digest(format!("Luminovia Academy Draft Identity v1\n{request}"));
        id[6] = (id[6] & 15) | 128;
        id[8] = (id[8] & 63) | 128;
        let hex = luminovia_backend::hex::encode_lower(&id);
        let installation = format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        );
        let mut sha = Sha256::new();
        sha.update(b"Luminovia Academy Draft Approval v1\n");
        sha.update(wire.as_bytes());
        let approval = luminovia_backend::hex::encode_lower(&sha.finalize());
        let args = [
            directory,
            target["portal_origin"].as_str()?,
            &installation,
            target["edition"].as_str()?,
        ]
        .map(OsString::from);
        let runtime = match identity::describe(&args) {
            Ok(runtime) => runtime,
            Err(_) if preview => return Some(json!({"error":"invalid_target"})),
            Err(_) => return None,
        };
        if checking && index == records.len() && existing.is_some() {
            if record["approval_sha256"] != approval {
                return None;
            }
            break;
        }
        if !requests.insert(request.to_owned())
            // `describe` only admits `https://<domain>` origins without a
            // port, so origin uniqueness is exactly domain uniqueness.
            || !domains.insert(runtime.portal_origin.clone())
            || !roots.insert((host.to_owned(), directory.to_owned()))
        {
            return None;
        }
        if preview {
            let terms = &draft["licence"];
            let module = match terms.get("lms_package").and_then(Value::as_str) {
                Some("standard") => "lms-standard",
                None | Some("premium") => "lms",
                _ => return None,
            };
            return Some(json!({
                "runtime": runtime,
                "unsigned_licence_selection": {
                    "installation_id": installation,
                    "edition": runtime.edition,
                    "release_commit": terms.get("release_commit")?,
                    "modules": [module],
                    "limits": terms.get("limits")?,
                },
                "approval_sha256":approval
            }));
        }
        if checking {
            if record["installation_id"] != installation || record["approval_sha256"] != approval {
                return None;
            }
            if index < records.len()
                && candidate.is_some_and(|c| c["installation_id"] == installation)
            {
                if candidate?["approval_sha256"] != approval {
                    return Some(json!({"conflict":true}));
                }
                existing = Some(index);
            }
        } else {
            result.push(json!({"installation_id":installation,"approval_sha256":approval}));
        }
    }
    // An intervening sibling such as /app-old must not hide /app/data.
    for (host, root) in &roots {
        let prefix = format!("{root}/");
        if roots
            .range((host.clone(), prefix.clone())..)
            .next()
            .is_some_and(|(other, path)| other == host && path.starts_with(&prefix))
        {
            return None;
        }
    }
    if checking {
        return Some(json!({"conflict":false, "existing_index":existing}));
    }
    Some(Value::Array(result))
}
