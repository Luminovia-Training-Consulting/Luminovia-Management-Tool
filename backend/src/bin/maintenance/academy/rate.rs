//! Only the two licensed token counts may change during renewal.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

fn rate(input: &Value) -> Option<u32> {
    input
        .as_u64()
        .filter(|v| (1..=9_007_199_254_740_991).contains(v))
        .map(|v| v.min(u64::from(u32::MAX)) as u32)
}

fn patch(bytes: &[u8], old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > 16384 {
        return None;
    }
    let mut offset = 0;
    let mut lines = bytes.split_inclusive(|b| *b == b'\n').map(|raw| {
        let line = raw.strip_suffix(b"\n").unwrap_or(raw);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let end = offset + line.len();
        offset += raw.len();
        (line, end)
    });
    let mut output = None;
    while let Some((line, _)) = lines.next() {
        let Some(indent) = line.strip_suffix(b"stat_prefix: academy_licence") else {
            continue;
        };
        if indent.is_empty() || !indent.iter().all(|b| *b == b' ') {
            continue;
        }
        if output.is_some() || lines.next()?.0.strip_prefix(indent)? != b"token_bucket:" {
            return None;
        }
        let mut edited = Vec::with_capacity(bytes.len());
        let mut start = 0;
        for prefix in [b"  max_tokens: ".as_slice(), b"  tokens_per_fill: "] {
            let (line, end) = lines.next()?;
            let value = line.strip_prefix(indent)?.strip_prefix(prefix)?;
            if value != old {
                return None;
            }
            edited.extend_from_slice(&bytes[start..end - value.len()]);
            edited.extend_from_slice(new);
            start = end;
        }
        edited.extend_from_slice(&bytes[start..]);
        output = Some(edited);
    }
    output
}

pub(super) fn plan(input: &Value) -> Option<Value> {
    let next = rate(&input["next"])?;
    if input["mode"] == "limit" {
        return Some(json!({"throughput":next}));
    }
    let old = match input["mode"].as_str()? {
        "renew" => rate(&input["installed"])?.to_string(),
        "template" => "ACADEMY_SIGNED_API_REQUESTS_PER_MINUTE".to_owned(),
        _ => return None,
    };
    let bytes = STANDARD.decode(input["policy"].as_str()?).ok()?;
    let patched = patch(&bytes, old.as_bytes(), next.to_string().as_bytes())?;
    Some(json!({"throughput":next,"policy":STANDARD.encode(patched)}))
}
