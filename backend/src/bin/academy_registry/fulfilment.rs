use serde_json::{Value, json};

fn matches_approval(draft: &Value, licence: &Value, request: &Value) -> bool {
    draft.pointer("/draft/request_id") == request.get("draft_request_id")
        && licence.pointer("/request/action_id") == request.get("licence_action_id")
        && licence.pointer("/request/draft_request_id") == request.get("draft_request_id")
        && licence.get("installation_id") == draft.get("installation_id")
        && licence.pointer("/request/release_commit")
            == draft.pointer("/draft/licence/release_commit")
        && licence.pointer("/request/agreement_reference") == request.get("agreement_reference")
}

/// Produce the receipt fields that can be recorded after artifact and licence checks.
pub(super) fn plan(
    draft: &Value,
    request: &Value,
    licence: &Value,
    artifacts: &Value,
) -> Option<Value> {
    if !matches_approval(draft, licence, request)
        || artifacts.get("licence_exported").and_then(Value::as_bool) != Some(true)
        || artifacts.get("licence_state").and_then(Value::as_str) != Some("active")
    {
        return None;
    }
    let handoff_sha256 = artifacts.get("handoff_sha256")?.as_str()?;
    if !luminovia_backend::upload_policy::canonical_sha256(handoff_sha256) {
        return None;
    }
    let licence_sha256 = licence.get("licence_sha256")?.as_str()?;
    Some(json!({"handoff_sha256": handoff_sha256, "licence_sha256": licence_sha256}))
}

/// Parse a strict RFC 3339 instant (no annotations, omitted seconds, non-`±HH:MM` offsets, `>= 24h` offsets, or `:60`).
fn parse_rfc3339(s: &str) -> Option<jiff::Timestamp> {
    let b = s.as_bytes();
    if b.len() < 20
        || !b[..4].iter().all(u8::is_ascii_digit)
        || b[4] != b'-'
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || b[7] != b'-'
        || !b[8..10].iter().all(u8::is_ascii_digit)
        || !matches!(b[10], b'T' | b't' | b' ')
        || !b[11..13].iter().all(u8::is_ascii_digit)
        || b[13] != b':'
        || !b[14..16].iter().all(u8::is_ascii_digit)
        || b[16] != b':'
        || !b[17..19].iter().all(u8::is_ascii_digit)
        || b[17] >= b'6'
    {
        return None;
    }
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return None;
        }
    }
    let offset_ok = match &b[i..] {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => {
            h1.is_ascii_digit()
                && h2.is_ascii_digit()
                && m1.is_ascii_digit()
                && m2.is_ascii_digit()
                && (*h1 - b'0') * 10 + (*h2 - b'0') < 24
                && (*m1 - b'0') * 10 + (*m2 - b'0') < 60
        }
        _ => false,
    };
    if !offset_ok {
        return None;
    }
    s.parse::<jiff::Timestamp>().ok()
}

/// Validate a recorded fulfilment against its approved draft and licence action.
pub(super) fn valid(draft: &Value, receipt: &Value, licence: &Value) -> bool {
    let Some(request) = receipt.get("request") else {
        return false;
    };
    let millis = |v: &Value| {
        let s = v.as_str()?;
        let normalized;
        let s = if s.len() == 17 && s.ends_with('Z') {
            normalized = format!("{}:00Z", s.strip_suffix('Z')?);
            &normalized
        } else {
            s
        };
        let t = parse_rfc3339(s)?;
        Some(t.as_nanosecond().div_euclid(1_000_000))
    };
    let Some(confirmed) = millis(&receipt["confirmed_at"]) else {
        return false;
    };
    matches_approval(draft, licence, request)
        && receipt.get("licence_sha256") == licence.get("licence_sha256")
        && [
            &draft["approved_at"],
            &licence["recorded_at"],
            &licence["request"]["starts_at"],
        ]
        .iter()
        .all(|v| millis(v).is_some_and(|start| start <= confirmed))
        && millis(&licence["request"]["expires_at"]).is_some_and(|end| confirmed < end)
}

/// Check the exact exported bytes. The signature domain digest is different
/// from the receipt, which covers the entire file including its line ending.
pub(super) fn artifacts(input: &Value) -> Option<Value> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let read = |key: &str| {
        let wire = input.get(key)?.as_str()?;
        if wire.len() > 24 * 1024 {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(wire).ok()?;
        (bytes.len() <= 17 * 1024).then_some(bytes)
    };
    let now = input.get("observed_ms")?.as_i64()?;
    let target = input.get("target")?;
    let mut result = json!({"now":now,"licence_exported":false});
    if input.get("handoff").is_some() {
        let check = || {
            let bytes = read("handoff")?;
            let wire = std::str::from_utf8(&bytes).ok()?;
            let verified = super::runtime::verify(&json!({
                "wire":wire.strip_prefix('\u{feff}').unwrap_or(wire),
                "public_key":input.get("public_key")?,
            }))?;
            let actual: Value = serde_json::from_str(verified["wire"].as_str()?).ok()?;
            (&actual == target)
                .then(|| luminovia_backend::hex::encode_lower(&Sha256::digest(&bytes)))
        };
        let Some(hash) = check() else {
            return Some(json!({"error":"handoff"}));
        };
        result["handoff_sha256"] = json!(hash);
    }
    if let Some(envelope) = input.get("envelope") {
        let verify = || {
            let request = json!({
                "installation_id":target.get("installation_id")?,
                "edition":target.get("edition")?,
                "release_commit":target.get("source_revision")?,
                "envelope":envelope,
                "observed_ms":now,
            });
            let verified = crate::academy_operator::offline_request(
                false,
                &serde_json::to_vec(&request).ok()?,
            )
            .ok()?;
            if verified.get("terms")? != input.get("terms")? {
                return None;
            }
            if input.get("exported").is_some()
                && read("exported")?.strip_suffix(b"\n")? != envelope.as_str()?.as_bytes()
            {
                return None;
            }
            verified.get("state").cloned()
        };
        let Some(state) = verify() else {
            return Some(json!({"error":"licence"}));
        };
        result["licence_state"] = state;
        result["licence_exported"] = json!(input.get("exported").is_some());
    } else if input.get("terms").is_some() || input.get("exported").is_some() {
        return None;
    }
    Some(result)
}
