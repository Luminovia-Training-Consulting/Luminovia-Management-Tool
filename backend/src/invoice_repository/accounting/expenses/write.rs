//! Commands use the authenticated actor's local date, never the device date.
//! Revisions, audit records, command receipts and receipt ownership are atomic.
use super::*;
mod dao;
const STALE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::accounting) struct Input {
    p_action: String,
    p_expense_id: Option<String>,
    p_request_id: String,
    p_expected_revision: i32,
    p_payload: Value,
}
fn only(p: &Value, keys: &[&str]) -> Result<()> {
    if p.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !keys.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}
fn required<'a>(p: &'a Value, k: &str) -> Result<&'a str> {
    p[k].as_str().filter(|s| !s.contains('\0')).ok_or(BAD)
}
fn optional(p: &Value, k: &str) -> Result<Option<String>> {
    if p[k].is_null() {
        Ok(None)
    } else {
        Ok(Some(id(required(p, k)?)?))
    }
}
fn date<'a>(p: &'a Value, k: &str, today: &str) -> Result<&'a str> {
    let s = required(p, k)?;
    if s > today || day(s).is_none() {
        return Err(BAD);
    }
    Ok(s)
}
fn amount(p: &Value) -> Result<i64> {
    let raw = match &p["amount"] {
        Value::String(raw) => raw.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err(BAD),
    };
    let (whole, frac) = raw.split_once('.').unwrap_or((&raw, ""));
    if whole.len() > 10
        || frac.len() > 2
        || whole.is_empty()
        || raw.ends_with('.')
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(BAD);
    }
    let n = format!("{whole}{frac:0<2}")
        .parse::<i64>()
        .map_err(|_| BAD)?;
    if n <= 0 {
        return Err(BAD);
    }
    Ok(n)
}
fn description(s: &str, n: usize, optional: bool) -> Result<&str> {
    let s = s.trim();
    if s.contains('\0') || s.chars().count() > n || (!optional && s.is_empty()) {
        return Err(BAD);
    }
    Ok(s)
}
impl Input {
    async fn submit(
        &self,
        db: &mut PgConnection,
        today: &str,
        revision: i32,
    ) -> Result<(String, String)> {
        let p = &self.p_payload;
        only(
            p,
            &[
                "claim_id",
                "session_id",
                "receipt_version_id",
                "category",
                "spent_on",
                "description",
                "amount",
                "currency",
            ],
        )?;
        let claim = id(required(p, "claim_id")?)?;
        let slot = optional(p, "session_id")?;
        let receipt = id(required(p, "receipt_version_id")?)?;
        let category = required(p, "category")?;
        let unit = required(p, "currency")?;
        let spent = date(p, "spent_on", today)?;
        let note = description(required(p, "description")?, 1000, false)?;
        let cost = fixed(i128::from(amount(p)?))?;
        if !currency(unit)
            || !matches!(
                category,
                "travel" | "parking" | "accommodation" | "meals" | "materials" | "other"
            )
        {
            return Err(BAD);
        }
        let mut previous = None;
        if let Some(key) = &self.p_expense_id {
            let row = dao::own_for_update(db, key).await?.ok_or(DENIED)?;
            if row.try_get::<i32, _>(0)? != self.p_expected_revision {
                return Err(STALE);
            }
            if row.try_get::<&str, _>(1)? != "correction" || row.try_get::<&str, _>(2)? != claim {
                return Err(BAD);
            }
            if row.try_get::<Option<String>, _>(3)? == slot {
                previous = row.try_get::<Option<String>, _>(4)?;
            }
        }
        if !dao::claim_lock(db, &claim, self.p_expense_id.is_some()).await? {
            return Err(DENIED);
        }
        let start = if let Some(key) = &slot {
            Some(
                dao::slot_start(db, key, &claim)
                    .await?
                    .or(previous)
                    .ok_or(DENIED)?,
            )
        } else {
            None
        };
        let bound = dao::reservation(db, &receipt).await?.ok_or(DENIED)?;
        if bound.is_some() && bound != self.p_expense_id {
            return Err(DENIED);
        }
        let submission = dao::Submit {
            slot,
            starts: start,
            category,
            spent,
            note,
            currency: unit,
            amount: cost,
            receipt: &receipt,
        };
        let key = if let Some(key) = &self.p_expense_id {
            dao::update_submission(
                db,
                key,
                submission,
                revision,
                self.p_expected_revision,
                jiff::Timestamp::now().to_string(),
            )
            .await?
            .ok_or(STALE)?
        } else {
            dao::insert_submission(db, &claim, submission).await?
        };
        if !dao::bind_receipt(db, &key, &receipt).await? {
            return Err(STALE);
        }
        Ok((key, "submitted".into()))
    }
    async fn review(
        &self,
        db: &mut PgConnection,
        today: &str,
        revision: i32,
    ) -> Result<(String, String)> {
        let key = self.p_expense_id.as_deref().ok_or(BAD)?;
        let row = dao::staff_for_update(db, key).await?.ok_or(DENIED)?;
        if row.try_get::<i32, _>(0)? != self.p_expected_revision {
            return Err(STALE);
        }
        let p = &self.p_payload;
        let state: &str = row.try_get(1)?;
        let mut approved: Option<String> = row.try_get(5)?;
        let mut note: &str = row.try_get(6)?;
        let mut invoice: Option<String> = row.try_get(7)?;
        let mut paid: Option<&str> = row.try_get(8)?;
        let mut reference: Option<&str> = row.try_get(9)?;
        let action = self.p_action.as_str();
        let next = match action {
            "correction" | "rejected" if state == "submitted" => {
                only(p, &["note"])?;
                note = description(required(p, "note")?, 1000, false)?;
                action
            }
            "approve" if state == "submitted" => {
                only(p, &["note", "invoice_id", "amount"])?;
                let total = cents(row.try_get(3)?)?;
                let value = amount(p)?;
                if value > total {
                    return Err(BAD);
                }
                note = description(
                    if p["note"].is_null() {
                        ""
                    } else {
                        required(p, "note")?
                    },
                    1000,
                    value == total,
                )?;
                approved = Some(fixed(i128::from(value))?);
                invoice = optional(p, "invoice_id")?;
                "approved"
            }
            "link" if matches!(state, "approved" | "reimbursed") => {
                only(p, &["invoice_id"])?;
                if !p.as_object().ok_or(BAD)?.contains_key("invoice_id") {
                    return Err(BAD);
                }
                invoice = optional(p, "invoice_id")?;
                state
            }
            "reimburse" if state == "approved" => {
                only(p, &["paid_on", "reference"])?;
                let day = date(p, "paid_on", today)?;
                if day < row.try_get::<&str, _>(4)? {
                    return Err(BAD);
                }
                paid = Some(day);
                reference = Some(description(required(p, "reference")?, 200, false)?);
                "reimbursed"
            }
            _ => return Err(BAD),
        };
        if matches!(action, "link" | "approve")
            && let Some(bill) = invoice.as_deref()
            && !dao::validate_invoice(db, bill, row.try_get(2)?, key).await? {
                return Err(DENIED);
            }
        let review = dao::Review {
            revision,
            next,
            approved,
            note,
            invoice,
            paid,
            reference,
            prior: self.p_expected_revision,
            now: jiff::Timestamp::now().to_string(),
        };
        if !dao::review(db, key, review).await? {
            return Err(STALE);
        }
        Ok((key.to_owned(), next.to_owned()))
    }
}
pub(in crate::invoice_repository::accounting) async fn execute(
    db: &mut PgConnection,
    mut p: Input,
) -> Result<Value> {
    let staff = match p.p_action.as_str() {
        "submit" | "resubmit" => false,
        "correction" | "rejected" | "approve" | "link" | "reimburse" => true,
        _ => return Err(BAD),
    };
    if (p.p_action == "submit") != p.p_expense_id.is_none()
        || p.p_expected_revision < 0
        || p.p_expense_id.is_none() && p.p_expected_revision != 0
        || !p.p_payload.is_object()
        || p.p_payload.to_string().len() > 8192
    {
        return Err(BAD);
    }
    let (today, _) = authorize(db, staff).await?;
    let request = id(&p.p_request_id)?;
    p.p_expense_id = p.p_expense_id.as_deref().map(id).transpose()?;
    let command = json!([
        p.p_action,
        p.p_expense_id,
        p.p_expected_revision,
        p.p_payload
    ]);
    crate::invoice_repository::context_dao::Lock::actor(
        "expense-command:",
        format!(":{}", request),
    )
    .acquire(&mut *db)
    .await?;
    if let Some((old, result)) = dao::command(db, &request).await? {
        if serde_json::from_str::<Value>(&old).map_err(|_| INVALID)? != command {
            return Err(STALE);
        }
        return serde_json::from_str(&result).map_err(|_| INVALID);
    }
    let revision = p.p_expected_revision.checked_add(1).ok_or(BAD)?;
    let (key, state) = if staff {
        p.review(db, &today, revision).await?
    } else {
        p.submit(db, &today, revision).await?
    };
    let result = json!({"id":key,"revision":revision,"state":state});
    dao::save_command(db, &request, &key, revision, &command, &result).await?;
    crate::invoice_repository::journal_dao::EXPENSE_WRITE_AUDIT
        .record(
            db,
            format!("expense.{}", p.p_action),
            &key,
            &json!({"revision":revision}),
        )
        .await?;
    Ok(result)
}
