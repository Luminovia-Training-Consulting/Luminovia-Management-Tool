//! Sum a single authorised dashboard snapshot without mixing currencies,
//! companies or scopes. Preserve source order and reject malformed amounts.
use crate::identifiers::OrganisationId;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct InvalidSummary;

#[derive(Copy, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "DashboardScopeKind", rename_all = "lowercase")
)]
#[serde(rename_all = "lowercase", try_from = "String")]
pub(crate) enum Kind {
    Platform,
    Client,
    Lecturer,
}

// Serde's default enum decoder also accepts externally tagged objects.
impl TryFrom<String> for Kind {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "platform" => Ok(Self::Platform),
            "client" => Ok(Self::Client),
            "lecturer" => Ok(Self::Lecturer),
            _ => Err("invalid dashboard scope"),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DashboardFinancialSummaryRow"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    kind: Kind,
    currency: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    amount: Number,
    #[serde(deserialize_with = "Option::deserialize")]
    #[cfg_attr(feature = "ts-bindings", ts(type = "number | null"))]
    accepted_gross: Option<Number>,
    #[serde(deserialize_with = "Option::deserialize")]
    organisation_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    organisation_name: Option<String>,
}

// JSON arrays can otherwise deserialize as positional structs. Require the
// same object shape as the public API, retaining duplicate-field rejection.
struct ObjectRow(Row);
impl<'de> Deserialize<'de> for ObjectRow {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ObjectRow;
            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("a dashboard object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> Result<Self::Value, A::Error> {
                Row::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(ObjectRow)
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

fn safe_cents(value: i64) -> Result<i64, InvalidSummary> {
    (value.unsigned_abs() <= 9_007_199_254_740_991)
        .then_some(value)
        .ok_or(InvalidSummary)
}

pub(crate) fn cents(amount: &Number) -> Result<i64, InvalidSummary> {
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
    safe_cents(raw.parse().map_err(|_| InvalidSummary)?)
}
pub(crate) fn money(value: i64) -> Result<Number, InvalidSummary> {
    safe_cents(value)?;
    let number = Number::from_f64(value as f64 / 100.0).ok_or(InvalidSummary)?;
    if cents(&number)? != value {
        return Err(InvalidSummary);
    }
    Ok(number)
}

/// Use checked integer addition and never emit partial results.
pub fn summarize(input: &[u8]) -> Result<Vec<u8>, InvalidSummary> {
    let rows: Vec<ObjectRow> = serde_json::from_slice(input).map_err(|_| InvalidSummary)?;
    summarize_rows(rows.into_iter().map(|r| r.0), false)
}

#[cfg(feature = "finance-db")]
impl Row {
    pub(crate) fn platform(
        currency: String,
        amount: i64,
        gross: i64,
    ) -> Result<Self, InvalidSummary> {
        Ok(Self {
            kind: Kind::Platform,
            currency,
            amount: money(amount)?,
            accepted_gross: Some(money(gross)?),
            organisation_id: None,
            organisation_name: None,
        })
    }
    pub(crate) fn lecturer(currency: String, amount: i64) -> Result<Self, InvalidSummary> {
        Ok(Self {
            kind: Kind::Lecturer,
            currency,
            amount: money(amount)?,
            accepted_gross: None,
            organisation_id: None,
            organisation_name: None,
        })
    }
    pub(crate) fn client(
        currency: String,
        amount: i64,
        id: String,
        name: String,
    ) -> Result<Self, InvalidSummary> {
        Ok(Self {
            kind: Kind::Client,
            currency,
            amount: money(amount)?,
            accepted_gross: None,
            organisation_id: Some(id),
            organisation_name: Some(name),
        })
    }
}
/// The optional browser fold receives no company rows or private keys.
/// A large snapshot is always reduced in full rather than truncated.
#[cfg(feature = "finance-db")]
pub(crate) fn project(
    mut rows: Vec<Row>,
    inputs: bool,
    sort_currency: bool,
) -> Result<Vec<u8>, InvalidSummary> {
    if !inputs || rows.len() > 512 || rows.iter().any(|r| r.kind == Kind::Client) {
        return summarize_rows(rows, sort_currency);
    }
    let kind = rows.first().map(|r| r.kind);
    for row in &rows {
        row.validate(kind)?;
    }
    rows.sort_by(|a, b| a.currency.cmp(&b.currency));
    serde_json::to_vec(&rows).map_err(|_| InvalidSummary)
}
impl Row {
    fn validate(&self, kind: Option<Kind>) -> Result<Option<OrganisationId>, InvalidSummary> {
        if Some(self.kind) != kind
            || !matches!(self.currency.as_str(), "AUD" | "CHF" | "EUR" | "USD")
            || self.accepted_gross.is_some() != (self.kind == Kind::Platform)
        {
            return Err(InvalidSummary);
        }
        match (&self.organisation_id, &self.organisation_name, self.kind) {
            (Some(id), Some(_), Kind::Client) => Ok(Some(
                id.parse::<OrganisationId>().map_err(|_| InvalidSummary)?,
            )),
            (None, None, Kind::Lecturer | Kind::Platform) => Ok(None),
            _ => Err(InvalidSummary),
        }
    }
}
pub(crate) fn summarize_rows(
    rows: impl IntoIterator<Item = Row>,
    sort_currency: bool,
) -> Result<Vec<u8>, InvalidSummary> {
    let mut rows = rows.into_iter().peekable();
    let kind = rows.peek().map(|r| r.kind);
    let mut indices = BTreeMap::new();
    let mut totals: Vec<(Row, i64, i64)> = Vec::new();
    for row in rows {
        let org = row.validate(kind)?;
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
            *a = safe_cents(a.checked_add(amount).ok_or(InvalidSummary)?)?;
            *g = safe_cents(g.checked_add(gross).ok_or(InvalidSummary)?)?;
        } else {
            indices.insert(key, totals.len());
            totals.push((row, amount, gross));
        }
    }
    if sort_currency {
        totals.sort_unstable_by(|a, b| a.0.currency.cmp(&b.0.currency));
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
    #[test]
    fn requires_explicit_nulls_and_object_rows() {
        let row = json!({"kind":"lecturer","currency":"EUR","amount":3,"accepted_gross":null,"organisation_id":null,"organisation_name":null});
        assert!(totals(json!([row])).is_ok());
        let mut object_kind = row.clone();
        object_kind["kind"] = json!({"lecturer": null});
        assert!(totals(json!([object_kind])).is_err());
        assert!(summarize(br#"[{"kind":"lecturer","kind":"lecturer","currency":"EUR","amount":3,"accepted_gross":null,"organisation_id":null,"organisation_name":null}]"#).is_err());
        for key in ["accepted_gross", "organisation_id", "organisation_name"] {
            let mut partial = row.clone();
            partial.as_object_mut().unwrap().remove(key);
            assert!(totals(json!([partial])).is_err(), "{key}");
        }
        assert!(totals(json!([["lecturer", "EUR", 3, null, null, null]])).is_err());
    }

    #[test]
    fn cancellations_never_hide_unsafe_inputs_or_running_totals() {
        for key in ["amount", "accepted_gross"] {
            for sign in [-1_i64, 1] {
                for amounts in [
                    vec![90_071_992_547_410_i64, -90_071_992_547_410],
                    vec![90_071_992_547_409, 1, -1],
                ] {
                    let rows: Vec<_> = amounts.into_iter().map(|n| {
                        let mut row=json!({"kind":"platform","currency":"EUR","amount":0,"accepted_gross":0,"organisation_id":null,"organisation_name":null});
                        row[key]=json!(n*sign);
                        row
                    }).collect();
                    assert!(totals(Value::Array(rows)).is_err(), "{key}");
                }
            }
        }
    }
}
