//! Native request contract for the financial forecast.
use crate::forecast_inputs::{PgDate, finance_forecast_period};
use jiff::civil::Date;
use serde::Deserialize;

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ForecastProjection", rename_all = "snake_case")
)]
#[serde(try_from = "String")]
pub(crate) enum Projection {
    #[default]
    Full,
    Confirmed,
    BrowserConfirmed,
    BrowserPayments,
}

// Accept only the original string wire format, never a tagged JSON object.
impl TryFrom<String> for Projection {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "full" => Ok(Self::Full),
            "confirmed" => Ok(Self::Confirmed),
            "browser_confirmed" => Ok(Self::BrowserConfirmed),
            "browser_payments" => Ok(Self::BrowserPayments),
            _ => Err("unknown forecast projection"),
        }
    }
}

impl Projection {
    pub(crate) fn browser(self) -> bool {
        matches!(self, Self::BrowserConfirmed | Self::BrowserPayments)
    }

    pub(crate) fn payments(self) -> bool {
        matches!(self, Self::Full | Self::BrowserPayments)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ForecastRequest"))]
#[serde(deny_unknown_fields)]
pub struct Forecast {
    p_from: String,
    p_until: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Projection>", optional))]
    p_projection: Projection,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<f64>", optional))]
    p_pipeline_probability: f64,
}

fn date(value: &str) -> Option<PgDate> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || value.starts_with("0000")
        || !bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return None;
    }
    let parsed = Date::new(
        value[..4].parse().ok()?,
        value[5..7].parse().ok()?,
        value[8..].parse().ok()?,
    )
    .ok()?;
    PgDate::from_binary_days((parsed - Date::constant(2000, 1, 1)).get_days()).ok()
}

impl Forecast {
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
            return None;
        }
        let args: Self = serde_json::from_slice(body).ok()?;
        finance_forecast_period(date(&args.p_from), date(&args.p_until)).ok()?;
        let probability = args.p_pipeline_probability;
        if !(0.0..=1.0).contains(&probability)
            || (args.p_projection.browser() && probability != 0.0)
        {
            return None;
        }
        Some(args)
    }

    pub(crate) fn period(&self) -> (&str, &str, Projection, f64) {
        (
            &self.p_from,
            &self.p_until,
            self.p_projection,
            self.p_pipeline_probability,
        )
    }
}

// Historical compatibility oracle only. Native handlers populate browser
// fields directly, without calling an RPC or rewriting a response body.
#[cfg(test)]
use crate::dashboard::{cents, money};
#[cfg(test)]
use serde_json::{Value, json};
#[cfg(test)]
impl Forecast {
    fn arguments(&self) -> Value {
        let projection = match self.p_projection {
            Projection::BrowserConfirmed | Projection::Confirmed => "confirmed",
            Projection::BrowserPayments | Projection::Full => "full",
        };
        json!({"p_from":self.p_from,"p_until":self.p_until,"p_projection":projection,
            "p_pipeline_probability":self.p_pipeline_probability})
    }

    fn report(&self, bytes: Vec<u8>) -> Option<Vec<u8>> {
        let mut report: Value = serde_json::from_slice(&bytes).ok()?;
        if report["from"] != self.p_from
            || report["until"] != self.p_until
            || report["pipeline_probability"].as_f64()? != self.p_pipeline_probability
            || report["payment_basis"] != "lecturer_invoice_payment_records"
        {
            return None;
        }
        let authorized = report["gross_authorized"].as_bool()?;
        let rows = report.get_mut("months")?.as_array_mut()?;
        if rows.len() > 56 {
            return None;
        }
        for row in rows {
            let item = row.as_object_mut()?;
            if !authorized
                && [
                    "accepted_gross_known",
                    "accepted_margin_known",
                    "priced_lecturer_cost",
                    "pipeline_gross_known",
                    "pipeline_margin_known",
                    "unknown_gross_claims",
                    "unpriced_internal_count",
                    "pipeline_margin_unknown_positions",
                ]
                .iter()
                .any(|key| item.get(*key).is_some_and(|v| !v.is_null()))
            {
                return None;
            }
            if !self.p_projection.browser() {
                continue;
            }
            let paired = if authorized {
                let income = cents(item.get("accepted_gross_known")?.as_number()?).ok()?;
                let margin = cents(item.get("accepted_margin_known")?.as_number()?).ok()?;
                let cost = income.checked_sub(margin)?;
                if cost < 0 {
                    return None;
                }
                Value::Number(money(cost).ok()?)
            } else {
                Value::Null
            };
            item.insert("priced_lecturer_cost".into(), paired);
            item.insert("accepted_margin_known".into(), Value::Null);
            if self.p_projection == Projection::BrowserPayments {
                for key in [
                    "pipeline_cost_unknown_positions",
                    "pipeline_lecturer_cost_known",
                ] {
                    item.insert(key.into(), json!(0));
                }
                for key in [
                    "pipeline_gross_known",
                    "pipeline_margin_known",
                    "pipeline_margin_unknown_positions",
                ] {
                    item.insert(key.into(), json!(authorized.then_some(0)));
                }
            }
        }
        if self.p_projection.browser() {
            serde_json::to_vec(&report).ok()
        } else {
            Some(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(projection: &str, probability: f64) -> Value {
        json!({"p_from":"2027-01-01","p_until":"2027-02-01","p_projection":projection,"p_pipeline_probability":probability})
    }

    fn parse(value: Value) -> Option<Forecast> {
        Forecast::parse(&serde_json::to_vec(&value).unwrap())
    }

    fn response() -> Value {
        json!({"from":"2027-01-01","until":"2027-02-01","gross_authorized":true,
            "payment_basis":"lecturer_invoice_payment_records","pipeline_probability":0,
            "months":[{"accepted_margin_known":null,"priced_lecturer_cost":0.0,"accepted_gross_known":5500,"accepted_lecturer_cost":250}]})
    }

    #[test]
    fn browser_projection_arguments_map_to_installed_schema() {
        for (projection, installed) in [
            ("browser_confirmed", "confirmed"),
            ("browser_payments", "full"),
        ] {
            let args = parse(request(projection, 0.)).unwrap();
            assert_eq!(
                args.arguments(),
                json!({"p_from":"2027-01-01","p_until":"2027-02-01",
                    "p_projection":installed,"p_pipeline_probability":0.0})
            );
        }
    }

    #[test]
    fn non_browser_arguments_and_results_pass_through_exactly() {
        for (projection, probability) in [("full", 0.5), ("confirmed", 0.2)] {
            let args = parse(request(projection, probability)).unwrap();
            assert_eq!(args.arguments(), request(projection, probability));
            let mut input = response();
            input["pipeline_probability"] = json!(probability);
            let bytes = serde_json::to_vec_pretty(&input).unwrap();
            assert_eq!(args.report(bytes.clone()), Some(bytes));
        }

        let args = parse(request("confirmed", 0.)).unwrap();
        let mut unauthorized = response();
        unauthorized["gross_authorized"] = json!(false);
        for key in [
            "accepted_gross_known",
            "accepted_margin_known",
            "priced_lecturer_cost",
            "pipeline_gross_known",
            "pipeline_margin_known",
            "unknown_gross_claims",
            "unpriced_internal_count",
            "pipeline_margin_unknown_positions",
        ] {
            unauthorized["months"][0][key] = Value::Null;
        }
        let bytes = serde_json::to_vec_pretty(&unauthorized).unwrap();
        assert_eq!(args.report(bytes.clone()), Some(bytes));
    }

    #[test]
    fn browser_report_derives_priced_cost_from_valid_upstream_numbers() {
        let args = parse(request("browser_confirmed", 0.)).unwrap();
        let mut input = response();
        input["months"][0]["accepted_margin_known"] = json!(5250);
        input["months"][0]["priced_lecturer_cost"] = Value::Null;
        let reply: Value =
            serde_json::from_slice(&args.report(serde_json::to_vec(&input).unwrap()).unwrap())
                .unwrap();
        assert_eq!(
            reply["months"][0]["priced_lecturer_cost"].as_f64(),
            Some(250.0)
        );
        assert!(reply["months"][0]["accepted_margin_known"].is_null());

        input["gross_authorized"] = json!(false);
        input["months"][0]["accepted_gross_known"] = Value::Null;
        input["months"][0]["accepted_margin_known"] = Value::Null;
        let reply: Value =
            serde_json::from_slice(&args.report(serde_json::to_vec(&input).unwrap()).unwrap())
                .unwrap();
        assert!(reply["months"][0]["priced_lecturer_cost"].is_null());
        assert!(reply["months"][0]["accepted_margin_known"].is_null());

        let payments = parse(request("browser_payments", 0.)).unwrap();
        let mut input = response();
        input["months"][0]["accepted_margin_known"] = json!(5250);
        input["months"][0]["pipeline_gross_known"] = json!(1200);
        input["months"][0]["pipeline_margin_known"] = json!(300);
        input["months"][0]["pipeline_margin_unknown_positions"] = json!(2);
        input["months"][0]["pipeline_cost_unknown_positions"] = json!(3);
        input["months"][0]["pipeline_lecturer_cost_known"] = json!(900);
        let reply: Value = serde_json::from_slice(
            &payments
                .report(serde_json::to_vec(&input).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            reply["months"][0]["priced_lecturer_cost"].as_f64(),
            Some(250.0)
        );
        assert!(reply["months"][0]["accepted_margin_known"].is_null());
        assert_eq!(reply["months"][0]["pipeline_gross_known"], 0);
        assert_eq!(reply["months"][0]["pipeline_margin_known"], 0);
        assert_eq!(reply["months"][0]["pipeline_margin_unknown_positions"], 0);
        assert_eq!(reply["months"][0]["pipeline_cost_unknown_positions"], 0);
        assert_eq!(reply["months"][0]["pipeline_lecturer_cost_known"], 0);
    }

    #[test]
    fn refuse_bad_scopes_and_inconsistent_data() {
        let mut extra = request("confirmed", 0.);
        extra["user_id"] = json!("another");
        for bad in [
            extra,
            request("browser_payments", 0.1),
            request("full", -0.1),
            request("confirmed", 1.01),
            request("other", 0.),
        ] {
            assert!(parse(bad).is_none());
        }
        let args = parse(request("confirmed", 0.)).unwrap();
        for (path, value) in [
            ("/until", json!("2027-02-02")),
            ("/gross_authorized", json!(false)),
        ] {
            let mut data = response();
            *data.pointer_mut(path).unwrap() = value;
            assert!(args.report(serde_json::to_vec(&data).unwrap()).is_none());
        }

        let browser = parse(request("browser_confirmed", 0.)).unwrap();
        for (path, value) in [
            ("/months/0/accepted_gross_known", json!(0.001)),
            ("/months/0/accepted_margin_known", json!(0.001)),
            ("/months/0/accepted_margin_known", json!(5600)),
            ("/months/0/accepted_gross_known", Value::Null),
        ] {
            let mut data = response();
            data["months"][0]["accepted_margin_known"] = json!(5250);
            *data.pointer_mut(path).unwrap() = value;
            assert!(browser.report(serde_json::to_vec(&data).unwrap()).is_none());
        }
    }
}
