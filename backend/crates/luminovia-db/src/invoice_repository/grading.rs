//! Published marks and versioned weighted reviews. Course permissions and the
//! grading inputs are read from one authenticated transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{HashMap, HashSet};
mod assessment_dao;
pub(crate) mod command;
mod dao;
mod evidence;
pub(crate) mod exams;
pub(crate) mod marks;
pub(super) mod quiz;
pub(super) mod score {
    //! Finite, nonnegative decimal scores. PostgreSQL numeric's division scale
    //! survives in JSONB text and therefore matters for existing review fingerprints.
    use super::*;

    #[derive(Clone, Copy, Default)]
    pub(in crate::invoice_repository) struct Decimal {
        coefficient: i128,
        scale: u32,
    }
    fn pow(n: u32) -> Result<i128> {
        10i128.checked_pow(n).ok_or(INVALID)
    }
    impl Decimal {
        pub(super) fn integer(n: i64) -> Result<Self> {
            if n < 0 {
                return Err(INVALID);
            }
            Ok(Self {
                coefficient: i128::from(n),
                scale: 0,
            })
        }
        pub(in crate::invoice_repository) fn parse(text: &str) -> Result<Self> {
            let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
            if whole.is_empty()
                || frac.len() > 28
                || !whole
                    .bytes()
                    .chain(frac.bytes())
                    .all(|n| n.is_ascii_digit())
            {
                return Err(INVALID);
            }
            let coefficient = format!("{whole}{frac}").parse().map_err(|_| INVALID)?;
            Ok(Self {
                coefficient,
                scale: frac.len() as u32,
            })
        }
        pub(in crate::invoice_repository) fn raw(self) -> String {
            if self.scale == 0 {
                return self.coefficient.to_string();
            }
            let n = self.scale as usize;
            let mut digits = format!("{:0width$}", self.coefficient, width = n + 1);
            digits.insert(digits.len() - n, '.');
            digits
        }
        pub(super) fn mul(self, n: i64) -> Result<Self> {
            if n < 0 {
                return Err(INVALID);
            }
            Ok(Self {
                coefficient: self.coefficient.checked_mul(i128::from(n)).ok_or(INVALID)?,
                ..self
            })
        }
        fn at(self, scale: u32) -> Result<i128> {
            self.coefficient
                .checked_mul(pow(scale - self.scale)?)
                .ok_or(INVALID)
        }
        pub(super) fn add(self, other: Self) -> Result<Self> {
            let scale = self.scale.max(other.scale);
            let coefficient = self
                .at(scale)?
                .checked_add(other.at(scale)?)
                .ok_or(INVALID)?;
            Ok(Self { coefficient, scale })
        }
        pub(super) fn greater(self, other: Self) -> Result<bool> {
            let scale = self.scale.max(other.scale);
            Ok(self.at(scale)? > other.at(scale)?)
        }
        pub(super) fn zero(self) -> bool {
            self.coefficient == 0
        }
        // Leading base-10000 digit and weight, matching select_div_scale.
        fn leading(self) -> Result<(i32, i128)> {
            if self.zero() {
                return Ok((0, 0));
            }
            let exponent = self.coefficient.ilog10() as i32 - self.scale as i32;
            let weight = exponent.div_euclid(4);
            let shift = self.scale as i32 + weight * 4;
            let first = if shift >= 0 {
                self.coefficient / pow(shift as u32)?
            } else {
                self.coefficient * pow((-shift) as u32)?
            };
            Ok((weight, first))
        }
        pub(in crate::invoice_repository) fn div(self, other: Self) -> Result<Self> {
            if other.zero() {
                return Err(INVALID);
            }
            let (w1, f1) = self.leading()?;
            let (w2, f2) = other.leading()?;
            let weight = w1 - w2 - i32::from(f1 <= f2);
            let scale = (16 - 4 * weight).max(0) as u32;
            let scale = scale.max(self.scale).max(other.scale);
            if scale > 30 {
                return Err(INVALID);
            }
            let denominator = other.coefficient;
            let mut quotient = self.coefficient / denominator;
            let mut remainder = self.coefficient % denominator;
            for _ in 0..(scale + other.scale - self.scale) {
                remainder = remainder.checked_mul(10).ok_or(INVALID)?;
                quotient = quotient
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(remainder / denominator))
                    .ok_or(INVALID)?;
                remainder %= denominator;
            }
            let up = remainder >= denominator - denominator / 2;
            Ok(Self {
                coefficient: quotient.checked_add(i128::from(up)).ok_or(INVALID)?,
                scale,
            })
        }
        pub(super) fn round(self) -> Result<Self> {
            let coefficient = if self.scale <= 2 {
                self.at(2)?
            } else {
                let divisor = pow(self.scale - 2)?;
                self.coefficient / divisor + i128::from(self.coefficient % divisor >= divisor / 2)
            };
            Ok(Self {
                coefficient,
                scale: 2,
            })
        }
    }
}
mod snapshot {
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
        let fingerprint = luminovia_domain::hex::encode_lower(&Sha256::digest(body.as_bytes()));
        let mut preview = parse(&body)?;
        preview.as_object_mut().ok_or(INVALID)?.remove("basis");
        Ok(Snapshot {
            body,
            fingerprint,
            preview,
        })
    }
}
pub(crate) mod weighted;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 GRADING_ROUTES,GradingRequest,grading;
 Marks(marks::Page),"course_gradebook",false,marks::page;
 History(marks::History),"course_gradebook_history",false,marks::history;
 Export(marks::Course),"course_gradebook_export",false,marks::export;
 Exam(exams::Page),"course_text_exam_grade_export",false,exams::export;
 Weighted(weighted::Page),"course_weighted_gradebook",false,weighted::page;
 Command(command::Request),"course_weighted_gradebook_command",true,command::execute;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(r: &PgRow, key: &str) -> Result<String> {
    Ok(r.try_get(key)?)
}
fn optional(r: &PgRow, key: &str) -> Result<Option<String>> {
    Ok(r.try_get(key)?)
}
fn int(r: &PgRow, key: &str) -> Result<i32> {
    Ok(r.try_get(key)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn time(r: &PgRow, key: &str) -> Result<String> {
    instant(&text(r, key)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn array(value: &Value) -> Result<&[Value]> {
    value.as_array().map(Vec::as_slice).ok_or(INVALID)
}
struct Context {
    run: String,
    actor: String,
    staff: bool,
    manage: bool,
    internal: bool,
}
impl Context {
    async fn load(db: &mut PgConnection, run: &str) -> Result<Self> {
        let run = id(run)?;
        local_context!(&mut *db, "path_course" => &run).await?;
        let (actor, staff, writable, edition) = dao::access(db).await?;
        Ok(Self {
            run,
            actor,
            staff,
            manage: staff && writable,
            internal: edition == "internal",
        })
    }
    async fn subject(&self, db: &mut PgConnection, user: &str) -> Result<()> {
        if !self.staff && user != self.actor {
            return Err(DENIED);
        }
        local_context!(&mut *db, "path_person" => user).await?;
        crate::invoice_repository::row_dao::grading_subject()
            .optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(())
    }
}
