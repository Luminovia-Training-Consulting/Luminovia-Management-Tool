//! Sum a single authorised dashboard snapshot without mixing currencies,
//! companies or scopes. Preserve source order and reject malformed amounts.
use crate::identifiers::OrganisationId;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct InvalidSummary;

#[derive(Copy, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Platform,
    Client,
    Lecturer,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    kind: Kind,
    currency: String,
    amount: Number,
    accepted_gross: Option<Number>,
    organisation_id: Option<String>,
    organisation_name: Option<String>,
}

fn cents(amount: &Number) -> Result<i64, InvalidSummary> {
    let text = amount.to_string();
    let (whole, decimal) = text
        .trim_start_matches('-')
        .split_once('.')
        .unwrap_or((&text, ""));
    if decimal.len() > 2 || !decimal.bytes().all(|n| n.is_ascii_digit()) {
        return Err(InvalidSummary);
    }
    let raw = format!(
        "{}{}{:0<2}",
        if text.starts_with('-') { "-" } else { "" },
        whole.trim_start_matches('-'),
        decimal
    );
    raw.parse().map_err(|_| InvalidSummary)
}
fn money(value: i64) -> Result<Number, InvalidSummary> {
    if value.unsigned_abs() > 9_007_199_254_740_991 {
        return Err(InvalidSummary);
    }
    let number = Number::from_f64(value as f64 / 100.0).ok_or(InvalidSummary)?;
    if cents(&number)? != value {
        return Err(InvalidSummary);
    }
    Ok(number)
}

/// Use checked integer addition and never emit partial results.
pub fn summarize(input: &[u8]) -> Result<Vec<u8>, InvalidSummary> {
    let rows: Vec<Row> = serde_json::from_slice(input).map_err(|_| InvalidSummary)?;
    let kind = rows.first().map(|r| r.kind);
    let mut indices = BTreeMap::new();
    let mut totals: Vec<(Row, i64, i64)> = Vec::new();
    for row in rows {
        if Some(row.kind) != kind
            || !matches!(row.currency.as_str(), "AUD" | "CHF" | "EUR" | "USD")
            || row.accepted_gross.is_some() != (row.kind == Kind::Platform)
        {
            return Err(InvalidSummary);
        }
        let org = match (&row.organisation_id, &row.organisation_name, row.kind) {
            (Some(id), Some(_), Kind::Client) => {
                Some(id.parse::<OrganisationId>().map_err(|_| InvalidSummary)?)
            }
            (None, None, Kind::Lecturer | Kind::Platform) => None,
            _ => return Err(InvalidSummary),
        };
        let amount = cents(&row.amount)?;
        let gross = row
            .accepted_gross
            .as_ref()
            .map(cents)
            .transpose()?
            .unwrap_or(0);
        let key = (org, row.currency.clone());
        if let Some(&index) = indices.get(&key) {
            let (first, a, g): &mut (Row, i64, i64) = &mut totals[index];
            if first.organisation_name != row.organisation_name {
                return Err(InvalidSummary);
            }
            *a = a.checked_add(amount).ok_or(InvalidSummary)?;
            *g = g.checked_add(gross).ok_or(InvalidSummary)?;
        } else {
            indices.insert(key, totals.len());
            totals.push((row, amount, gross));
        }
    }
    let mut output = Vec::with_capacity(totals.len());
    for (mut row, amount, gross) in totals {
        row.amount = money(amount)?;
        if row.kind == Kind::Platform {
            row.accepted_gross = Some(money(gross)?);
        }
        output.push(row);
    }
    serde_json::to_vec(&output).map_err(|_| InvalidSummary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn totals(rows: Value) -> Result<Value, InvalidSummary> {
        let result = summarize(&serde_json::to_vec(&rows).unwrap())?;
        Ok(serde_json::from_slice(&result).unwrap())
    }

    #[test]
    fn sums_signed_cents_and_preserves_currencies() {
        let row = json!({"kind":"platform","currency":"EUR","amount":12.31,"accepted_gross":34.29,"organisation_id":null,"organisation_name":null});
        let mut refund = row.clone();
        refund["amount"] = json!(-12.30);
        let mut usd = row.clone();
        usd["currency"] = json!("USD");
        let value = totals(json!([row, usd, refund])).unwrap();
        assert_eq!(value[0]["amount"], json!(0.01));
        assert_eq!(value[0]["accepted_gross"], json!(68.58));
        assert_eq!(value[1], usd);
    }

    #[test]
    fn scopes_are_disjoint_and_no_partial_totals_escape() {
        let teacher = json!({"kind":"lecturer","currency":"EUR","amount":0,"accepted_gross":null,"organisation_id":null,"organisation_name":null});
        let company = json!({"kind":"client","currency":"EUR","amount":43.10,"accepted_gross":null,"organisation_id":"4143259f-f1e8-44ca-979c-fbd82843e182","organisation_name":"Example"});
        let mut second = company.clone();
        second["organisation_id"] = json!("4143259f-f1e8-44ca-979c-fbd82843e183");
        assert_eq!(
            totals(json!([company, second])).unwrap(),
            json!([company, second])
        );
        assert!(totals(json!([teacher, company])).is_err());
        for (field, bad) in [
            ("currency", json!("XYZ")),
            ("amount", json!(0.005)),
            ("accepted_gross", json!(5)),
            ("amount", json!(1e20)),
            ("id", json!("unneeded")),
        ] {
            let mut invalid = teacher.clone();
            invalid[field] = bad;
            assert!(totals(json!([teacher, invalid])).is_err());
        }
        assert_eq!(totals(json!([])).unwrap(), json!([]));
    }
}
