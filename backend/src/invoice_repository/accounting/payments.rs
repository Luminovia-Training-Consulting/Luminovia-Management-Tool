//! Invoice review and payment transitions. Lock the owner before changing a
//! series and the invoice before summing its non-voided payments.
use super::*;
use crate::invoice_repository::period::stamp;
use jiff::{SignedDuration, Timestamp};
const STALE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Labels {
    p_invoice_id: String,
    p_labels: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    p_invoice_id: String,
    p_status: String,
    p_note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Payment {
    p_invoice_id: String,
    p_amount: serde_json::Number,
    p_paid_at: String,
    p_reference: String,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Void {
    p_payment_id: String,
    p_reason: String,
}
pub(super) async fn labels(db: &mut PgConnection, p: Labels) -> Result<Value> {
    let key = id(&p.p_invoice_id)?;
    if p.p_labels.len() > 10 {
        return Err(BAD);
    }
    let mut values = vec![];
    for label in &p.p_labels {
        let s = label.trim();
        if s.is_empty() || s.chars().count() > 50 || label.chars().any(char::is_control) {
            return Err(BAD);
        }
        values.push(s);
    }
    values.sort_unstable();
    values.dedup();
    let current: Vec<String> = sqlx::query_scalar(
        "select labels from private.billing_labels where id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if current != values {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_LABELS)
            .bind(values)
            .bind(&key)
            .execute(&mut *db)
            .await?;
        sqlx::query(crate::admin_activity::BILLING_LABEL_AUDIT)
            .bind(key)
            .execute(db)
            .await?;
    }
    Ok(Value::Null)
}
async fn finance(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.billing_event','rust-v1',true) from private.analytics_actor where finance").fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::BILLING_AUDIT)
        .bind(action)
        .bind(key)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
struct Invoice {
    key: String,
    owner: String,
    status: String,
    amount: i64,
    currency: String,
    credited: bool,
    note: Option<String>,
    mine: bool,
}
impl Invoice {
    async fn lock(db: &mut PgConnection, key: String) -> Result<Self> {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('invoice:'||user_id::text,0)) from private.billing_invoices where id=$1::text::uuid")
   .bind(&key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
        let r=sqlx::query("select user_id::text,status,total_amount::text,currency,series_approval_id is not null,note,reviewed_by=auth.uid() from private.billing_invoices where id=$1::text::uuid for update").bind(&key).fetch_optional(db).await?.ok_or(BAD)?;
        let amount = cents(r.try_get(2)?)?;
        Ok(Self {
            key,
            owner: r.try_get(0)?,
            status: r.try_get(1)?,
            amount,
            currency: r.try_get(3)?,
            credited: r.try_get::<bool, _>(4)? && amount == 0,
            note: r.try_get(5)?,
            mine: r.try_get::<Option<bool>, _>(6)?.unwrap_or(false),
        })
    }
    async fn notify(&self, db: &mut PgConnection, kind: &str) -> Result<()> {
        let at = Timestamp::now().to_string();
        let n=sqlx::query("update private.billing_notices set read_at=null,created_at=$4::text::timestamptz where user_id=$1::text::uuid and kind=$2 and resource_id=$3::text::uuid")
   .bind(&self.owner).bind(kind).bind(&self.key).bind(at).execute(&mut *db).await?;
        if n.rows_affected() == 0 {
            crate::invoice_repository::notification_create::Notice::Invoice {
                owner: &self.owner,
                kind,
            }
            .insert(db, &self.key)
            .await?;
        }
        Ok(())
    }
    async fn status(&self, db: &mut PgConnection, next: &str, note: Option<&str>) -> Result<()> {
        if note.is_none() && self.status == next {
            return Ok(());
        }
        let n = if let Some(note) = note {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_INVOICES,
            )
            .bind(next)
            .bind(note)
            .bind(&self.key)
            .bind(&self.status)
            .bind(crate::invoice_repository::period::write_time())
            .execute(&mut *db)
            .await?
        } else {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_INVOICES_2,
            )
            .bind(next)
            .bind(&self.key)
            .bind(&self.status)
            .execute(&mut *db)
            .await?
        };
        if n.rows_affected() != 1 {
            return Err(STALE);
        }
        if self.status != next {
            let kind = if next == "paid" && self.credited {
                "invoice_fully_credited".into()
            } else {
                format!("invoice_{next}")
            };
            self.notify(db, &kind).await?;
        }
        Ok(())
    }
}
pub(super) async fn review(db: &mut PgConnection, p: Review) -> Result<Value> {
    finance(db).await?;
    if !matches!(p.p_status.as_str(), "approved" | "rejected" | "cancelled")
        || p.p_note.contains('\0')
        || p.p_note.chars().count() > 2000
    {
        return Err(BAD);
    }
    let invoice = Invoice::lock(db, id(&p.p_invoice_id)?).await?;
    let approved = p.p_status == "approved";
    let next = if approved && invoice.credited {
        "paid"
    } else {
        &p.p_status
    };
    if invoice.status == next && invoice.mine && invoice.note.as_ref() == Some(&p.p_note) {
        return Ok(Value::Null);
    }
    if invoice.status=="paid"&&(!invoice.credited||approved)||sqlx::query("select id from private.billing_payments where invoice_id=$1::text::uuid and voided_at is null limit 1")
  .bind(&invoice.key).fetch_optional(&mut *db).await?.is_some(){return Err(BAD);}
    let expected = if approved {
        Some(approval::validate(db, &invoice.key).await?)
    } else {
        None
    };
    let touched =
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_LINES)
            .bind(approved)
            .bind(&invoice.key)
            .execute(&mut *db)
            .await?
            .rows_affected();
    if expected.is_some_and(|count| count as u64 != touched) {
        return Err(STALE);
    }
    invoice.status(db, next, Some(&p.p_note)).await?;
    audit(db, "invoice.reviewed", &invoice.key, json!({"status":next})).await?;
    Ok(Value::Null)
}
pub(super) async fn pay(db: &mut PgConnection, p: Payment) -> Result<Value> {
    finance(db).await?;
    let key = id(&p.p_invoice_id)?;
    let token = id(&p.p_client_id)?;
    let amount = crate::dashboard::cents(&p.p_amount).map_err(|_| BAD)?;
    let at = p.p_paid_at.parse::<Timestamp>().map_err(|_| BAD)?;
    if !(1..=999_999_999_999).contains(&amount)
        || p.p_reference.contains('\0')
        || p.p_reference.chars().count() > 200
        || at.as_nanosecond() % 1000 != 0
        || at
            > Timestamp::now()
                .checked_add(SignedDuration::from_secs(300))
                .map_err(|_| INVALID)?
    {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('payment:'||auth.uid()::text,0))")
        .execute(&mut *db)
        .await?;
    if let Some(row)=sqlx::query("select id::text,invoice_id::text,amount::text,paid_at::text,reference from private.billing_payments where recorded_by=auth.uid() and client_id=$1::text::uuid")
   .bind(&token).fetch_optional(&mut *db).await?{
    if row.try_get::<&str,_>(1)?!=key||cents(row.try_get(2)?)?!=amount||stamp(row.try_get(3)?)?!=at||row.try_get::<&str,_>(4)?!=p.p_reference{return Err(STALE);}
    return Ok(json!(row.try_get::<&str,_>(0)?));
 }
    let invoice = Invoice::lock(db, key).await?;
    let mut paid = amount;
    let reference = p.p_reference.trim().to_lowercase();
    for row in bounded(sqlx::query("select amount::text,paid_at::text,reference,currency from private.billing_payments where invoice_id=$1::text::uuid and voided_at is null limit $2").bind(&invoice.key).bind(LIMIT).fetch_all(&mut *db).await?)?{
  let n=cents(row.try_get(0)?)?;
  if row.try_get::<&str,_>(3)?!=invoice.currency{return Err(INVALID);}
  if !reference.is_empty()&&amount==n&&stamp(row.try_get(1)?)?==at&&row.try_get::<&str,_>(2)?.trim().to_lowercase()==reference{return Err(STALE);}
  paid=paid.checked_add(n).ok_or(INVALID)?;
 }
    if invoice.status != "approved" || paid > invoice.amount {
        return Err(BAD);
    }
    let payment:String=sqlx::query_scalar("insert into private.billing_new(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id) values($1::text::uuid,$2::text::numeric,$3,$4::text::timestamptz,$5,auth.uid(),$6::text::uuid) returning id::text")
  .bind(&invoice.key).bind(fixed(i128::from(amount))?).bind(&invoice.currency).bind(utc(at)).bind(&p.p_reference).bind(token).fetch_one(&mut *db).await?;
    invoice.notify(db, "payment_received").await?;
    if paid == invoice.amount {
        invoice.status(db, "paid", None).await?;
    }
    audit(
        db,
        "invoice.payment_recorded",
        &payment,
        json!({"invoice_id":invoice.key,"amount":p.p_amount,"currency":invoice.currency}),
    )
    .await?;
    Ok(json!(payment))
}
pub(super) async fn void(db: &mut PgConnection, p: Void) -> Result<Value> {
    finance(db).await?;
    let key = id(&p.p_payment_id)?;
    // Match PostgreSQL trim(text), including exact comparison on a retry.
    let reason = p.p_reason.trim_matches(' ');
    if reason.is_empty() || reason.contains('\0') || reason.chars().count() > 2000 {
        return Err(BAD);
    }
    let target: String = sqlx::query_scalar(
        "select invoice_id::text,set_config('luminovia.void_payment',id::text,true)
         from private.billing_payments where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let invoice = Invoice::lock(db, target).await?;
    if sqlx::query("select 1 from private.billing_corrections where credited_payment_ids @> array[$1::text::uuid]
 union all select 1 from private.billing_credits where payment_id=$1::text::uuid limit 1")
 .bind(&key).fetch_optional(&mut *db).await?.is_some(){return Err(STALE);}
    let r=sqlx::query("select voided_at is not null,voided_by=auth.uid(),void_reason from private.billing_payments where id=$1::text::uuid and invoice_id=$2::text::uuid")
 .bind(&key).bind(&invoice.key).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    if r.try_get::<bool, _>(0)? {
        if r.try_get::<Option<bool>, _>(1)? == Some(true)
            && r.try_get::<Option<&str>, _>(2)? == Some(reason)
        {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    let at = Timestamp::now().to_string();
    let n=sqlx::query("update private.billing_void set voided_at=$3::text::timestamptz,voided_by=auth.uid(),void_reason=$1 where id=$2::text::uuid and voided_at is null").bind(reason).bind(&key).bind(at).execute(&mut *db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    invoice.status(db, "approved", None).await?;
    audit(db, "invoice.payment_voided", &key, json!({"reason":reason})).await?;
    Ok(Value::Null)
}
