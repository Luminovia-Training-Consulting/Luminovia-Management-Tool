//! Commands use the authenticated actor's local date, never the device date.
//! Revisions, audit records, command receipts and receipt ownership are atomic.
use super::*;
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
            let row=sqlx::query("select revision,state,claim_id::text,session_id::text,session_starts_at::text from private.expense_write_own where id=$1::text::uuid for update").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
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
        sqlx::query("select id from private.expense_write_claims where id=$1::text::uuid and (status='confirmed' or $2) for share")
    .bind(&claim).bind(self.p_expense_id.is_some()).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let start = if let Some(key) = &slot {
            Some(sqlx::query_scalar::<_,String>("select starts_at::text from private.expense_write_slots where id=$1::text::uuid and claim_id=$2::text::uuid for share").bind(key).bind(&claim).fetch_optional(&mut *db).await?.or(previous).ok_or(DENIED)?)
        } else {
            None
        };
        let bound:Option<String>=sqlx::query_scalar("select expense_id::text from private.expense_write_reservations where version_id=$1::text::uuid for update").bind(&receipt).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if bound.is_some() && bound != self.p_expense_id {
            return Err(DENIED);
        }
        let key: String = if let Some(key) = &self.p_expense_id {
            sqlx::query_scalar("update private.expense_write_own set session_id=$1::text::uuid,session_starts_at=$2::text::timestamptz,category=$3,spent_on=$4::text::date,description=$5,currency=$6,requested_amount=$7::text::numeric,receipt_version_id=$8::text::uuid,state='submitted',review_note='',revision=$9,updated_at=$12::text::timestamptz where id=$10::text::uuid and revision=$11 returning id::text")
    .bind(slot).bind(start).bind(category).bind(spent).bind(note).bind(unit).bind(cost).bind(&receipt).bind(revision).bind(key).bind(self.p_expected_revision).bind(jiff::Timestamp::now().to_string()).fetch_optional(&mut *db).await?.ok_or(STALE)?
        } else {
            sqlx::query_scalar("insert into private.expense_write_own(session_id,session_starts_at,category,spent_on,description,currency,requested_amount,receipt_version_id,claim_id,lecturer_id,state,revision) values($1::text::uuid,$2::text::timestamptz,$3,$4::text::date,$5,$6,$7::text::numeric,$8::text::uuid,$9::text::uuid,auth.uid(),'submitted',1) returning id::text")
     .bind(slot).bind(start).bind(category).bind(spent).bind(note).bind(unit).bind(cost).bind(&receipt).bind(claim).fetch_one(&mut *db).await?
        };
        if sqlx::query("update private.expense_write_reservations set expense_id=$1::text::uuid where version_id=$2::text::uuid")
   .bind(&key).bind(receipt).execute(db).await?.rows_affected()!=1{return Err(STALE);}
        Ok((key, "submitted".into()))
    }
    async fn review(
        &self,
        db: &mut PgConnection,
        today: &str,
        revision: i32,
    ) -> Result<(String, String)> {
        let key = self.p_expense_id.as_deref().ok_or(BAD)?;
        let row=sqlx::query("select revision,state,claim_id::text,requested_amount::text,spent_on::text,approved_amount::text,review_note,invoice_id::text,paid_on::text,payment_reference from private.expense_write_staff where id=$1::text::uuid for update")
   .bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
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
        {
            sqlx::query("select i.id from private.expense_write_invoices i join private.expense_write_items x on x.invoice_id=i.id
     where i.id=$1::text::uuid and x.claim_id=$2::text::uuid and i.id in(select id from private.expense_invoices where expense_id=$3::text::uuid) for share of i,x")
     .bind(bill).bind(row.try_get::<&str,_>(2)?).bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
        if sqlx::query("update private.expense_write_staff set revision=$1,state=$2,approved_amount=$3::text::numeric,review_note=$4,invoice_id=$5::text::uuid,paid_on=$6::text::date,payment_reference=$7,updated_at=$10::text::timestamptz where id=$8::text::uuid and revision=$9")
   .bind(revision).bind(next).bind(approved).bind(note).bind(invoice).bind(paid).bind(reference).bind(key).bind(self.p_expected_revision).bind(jiff::Timestamp::now().to_string()).execute(db).await?.rows_affected()!=1{return Err(STALE);}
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
        format!(":{}", &request),
    )
    .acquire(&mut *db)
    .await?;
    if let Some((old,result))=sqlx::query_as::<_,(String,String)>("select command::text,result::text from private.expense_write_commands where request_id=$1::text::uuid").bind(&request).fetch_optional(&mut *db).await?{
  if serde_json::from_str::<Value>(&old).map_err(|_|INVALID)?!=command{return Err(STALE);}
  return serde_json::from_str(&result).map_err(|_|INVALID);
 }
    let revision = p.p_expected_revision.checked_add(1).ok_or(BAD)?;
    let (key, state) = if staff {
        p.review(db, &today, revision).await?
    } else {
        p.submit(db, &today, revision).await?
    };
    let result = json!({"id":key,"revision":revision,"state":state});
    sqlx::query("insert into private.expense_write_commands(actor_id,request_id,expense_id,revision,command,result) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4::text::jsonb,$5::text::jsonb)")
  .bind(request).bind(&key).bind(revision).bind(command.to_string()).bind(result.to_string()).execute(&mut *db).await?;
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
