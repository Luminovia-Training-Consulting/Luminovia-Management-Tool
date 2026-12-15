use super::{Digest, Sha256, Value, json};
use std::collections::{BTreeSet, HashSet};

/// The v1 identity binds to the request alone. The approval binds to every
/// byte of its schema-normalized JS encoding, including object key order.
pub(super) fn plan(input: &Value) -> Option<Value> {
    let mut requests = HashSet::new();
    let mut domains = HashSet::new();
    let mut roots = BTreeSet::new();
    let mut result = Vec::new();
    for record in input["drafts"].as_array()? {
        let wire = record.as_str()?;
        let draft: Value = serde_json::from_str(wire).ok()?;
        let request = draft["request_id"].as_str()?;
        let target = &draft["target"];
        let host = target["host_reference"].as_str()?;
        let directory = target["runtime_directory"].as_str()?;
        if !requests.insert(request.to_owned())
            || !domains.insert(target["portal_origin"].as_str()?.to_owned())
            || !roots.insert((host.to_owned(), directory.to_owned()))
        {
            return None;
        }
        let mut id = Sha256::digest(format!("Luminovia Academy Draft Identity v1\n{request}"));
        id[6] = (id[6] & 15) | 128;
        id[8] = (id[8] & 63) | 128;
        let hex = format!("{:x}", id);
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
        result.push(json!({"installation_id":installation,"approval_sha256":format!("{:x}",sha.finalize())}));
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
    Some(Value::Array(result))
}
