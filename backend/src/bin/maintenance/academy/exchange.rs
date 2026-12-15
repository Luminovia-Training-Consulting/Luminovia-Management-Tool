//! Decide replacement and renewal under the operator's maintenance lock.
//! Inputs are receipts and digests only. Never accept a licence envelope here.
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange {
    previous: Value,
    receipt: Value,
    replace_revision: Option<String>,
    previous_digest: Option<String>,
}

fn hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn plan(input: Exchange) -> Result<Value, &'static str> {
    let bad_revision = "academy_install_replacement_revision";
    let mismatch = "academy_install_renewal_receipt_mismatch";
    let Exchange {
        previous,
        mut receipt,
        replace_revision,
        previous_digest,
    } = input;
    let old = &previous["release"];
    let new = &receipt["release"];
    let revision = new["source_revision"]
        .as_str()
        .filter(|s| hex(s, 40))
        .ok_or(bad_revision)?;
    let expected = match (replace_revision.as_deref(), previous_digest.as_deref()) {
        (Some(replace), None) if hex(replace, 40) && replace != revision => replace,
        (None, Some(digest)) if hex(digest, 64) => revision,
        _ => return Err(bad_revision),
    };
    if previous["version"] != 1
        || previous["state"] != "browser-staged"
        || old["source_revision"] != expected
        || ["installation_id", "edition"]
            .iter()
            .any(|key| new[*key].as_str().is_none_or(str::is_empty) || old[*key] != new[*key])
    {
        return Err(bad_revision);
    }
    let Some(prior) = previous_digest else {
        return Ok(json!({"action":"replace"}));
    };
    // A renewal may change licence state but must preserve every other
    // release field, including the browser key and the package lock.
    let mut comparable = new.clone();
    comparable["licence_state"] = old.get("licence_state").ok_or(mismatch)?.clone();
    let digest = receipt["licence"]["sha256"]
        .as_str()
        .filter(|s| hex(s, 64))
        .ok_or(mismatch)?;
    let current = previous["licence"]["sha256"] == digest;
    if &comparable != old
        || previous
            .get("brand_manifest_sha256")
            .is_some_and(|v| v != &receipt["brand_manifest_sha256"])
        || (previous.get("licence").is_some_and(|v| !v.is_null())
            && !current
            && previous["licence"]["sha256"] != prior)
    {
        return Err(mismatch);
    }
    receipt["release"] = old.clone();
    Ok(json!({"action":"renew","currentCandidate":current,"alreadyStaged":previous == receipt}))
}
