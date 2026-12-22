use super::super::canonical::canonical;
use super::*;
use score::Decimal;
use sha2::{Digest, Sha256};

pub(super) struct Snapshot {
    pub body: String,
    pub fingerprint: String,
    pub preview: Value,
}
fn number(v: Option<Decimal>) -> String {
    v.map_or_else(|| "null".to_owned(), Decimal::raw)
}
// JSONB preserves decimal trailing zeros. Keep already formatted numeric
// tokens outside serde_json's binary floating point representation.
fn object(data: &Value, raw: &[(&str, String)]) -> Result<String> {
    let mut fields: Vec<_> = data
        .as_object()
        .ok_or(INVALID)?
        .iter()
        .map(|(key, value)| (key.as_str(), canonical(value)))
        .collect();
    fields.extend(raw.iter().cloned());
    fields.sort_unstable_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    let body = fields
        .into_iter()
        .map(|(key, s)| format!("{}: {}", json!(key), s))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!("{{{body}}}"))
}
pub(super) async fn calculate(
    db: &mut PgConnection,
    policy: &Value,
    exemptions: &Value,
) -> Result<Snapshot> {
    let mut keys = Vec::new();
    for item in array(&policy["items"])? {
        let key = item["key"].as_str().ok_or(INVALID)?;
        if exemptions[key]["excused"] != true {
            keys.push(key.to_owned())
        }
    }
    let mut sources = evidence::load(db, &keys).await?;
    let mut numerator = Decimal::default();
    let mut denominator = 0i64;
    let mut bonus = Decimal::default();
    let mut blocked = false;
    let mut components = Vec::new();
    let mut basis = Vec::new();
    for item in array(&policy["items"])? {
        let key = item["key"].as_str().ok_or(INVALID)?;
        let treatment = item["treatment"].as_str().ok_or(INVALID)?;
        let weight = item["weight"].as_i64().ok_or(INVALID)?;
        let exemption = &exemptions[key];
        let evidence = sources.remove(key);
        let score = evidence.as_ref().and_then(|e| e.score);
        let status = if exemption["excused"] == true {
            "excused"
        } else if evidence
            .as_ref()
            .is_some_and(|e| e.data["unscored"] == true)
        {
            blocked |= treatment == "required";
            "unscored"
        } else if treatment == "bonus" {
            let contribution = score
                .unwrap_or_default()
                .mul(weight)?
                .div(Decimal::integer(100)?)?;
            bonus = bonus.add(contribution)?;
            if score.is_some() { "graded" } else { "missing" }
        } else if let Some(result) = score {
            denominator += weight;
            numerator = numerator.add(result.mul(weight)?)?;
            "graded"
        } else if treatment == "optional" {
            "missing"
        } else if policy["missing_required"] == "zero" {
            denominator += weight;
            "zero"
        } else {
            blocked = true;
            "missing"
        };
        let mut component = item.clone();
        component["status"] = json!(status);
        components.push(object(
            &component,
            &[("score", number(score.map(Decimal::round).transpose()?))],
        )?);
        let raw = if let Some(source) = evidence {
            object(&source.data, &[("score", number(score))])?
        } else {
            "null".into()
        };
        basis.push(object(
            &json!({"key":key,"exemption_revision":exemption["revision"]}),
            &[("evidence", raw)],
        )?);
    }
    let threshold = Decimal::integer(policy["threshold"].as_i64().ok_or(INVALID)?)?;
    let (percent, passed) = if blocked || denominator == 0 {
        (None, None)
    } else {
        let average = numerator.div(Decimal::integer(denominator)?)?.add(bonus)?;
        let max = Decimal::integer(100)?;
        let grade = if average.greater(max)? { max } else { average }.round()?;
        (Some(grade), Some(!threshold.greater(grade)?))
    };
    let mut base = json!({"policy_version":policy["version"],"threshold":policy["threshold"],"missing_required":policy["missing_required"],"passed":passed});
    if !array(&policy["categories"])?.is_empty() {
        base["categories"] = policy["categories"].clone()
    }
    let body = object(
        &base,
        &[
            ("components", format!("[{}]", components.join(", "))),
            ("basis", format!("[{}]", basis.join(", "))),
            ("percent", number(percent)),
        ],
    )?;
    let fingerprint = crate::hex::encode_lower(&Sha256::digest(body.as_bytes()));
    let mut preview = parse(&body)?;
    preview.as_object_mut().ok_or(INVALID)?.remove("basis");
    Ok(Snapshot {
        body,
        fingerprint,
        preview,
    })
}
