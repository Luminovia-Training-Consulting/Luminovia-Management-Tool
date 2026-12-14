use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    p_invoice_id: String,
    p_credit_note_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unapply {
    p_invoice_id: String,
    p_application_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pay {
    p_invoice_id: String,
    p_amount: String,
    p_paid_at: String,
    p_reference: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reverse {
    p_invoice_id: String,
    p_payment_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Refund {
    p_invoice_id: String,
    p_amount: String,
    p_refunded_at: String,
    p_reference: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cancel {
    p_invoice_id: String,
    p_refund_id: String,
    p_reason: String,
    p_request_id: String,
}

struct Position {
    original: i128,
    net: i128,
    received: i128,
    refunded: i128,
}
impl Position {
    async fn load(db: &mut PgConnection, key: &str) -> Result<Self> {
        let total: String = sqlx::query_scalar(
            "select total_amount::text from private.receivable_invoice_lock for update",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        let original = i128::from(cents(&total)?);
        let mut result = Self {
            original,
            net: original,
            received: 0,
            refunded: 0,
        };
        for (sum, q) in [
            (
                &mut result.received,
                "select amount::text,reverses_id is not null from private.settlement_payments where invoice_id=$1::text::uuid limit $2",
            ),
            (
                &mut result.refunded,
                "select amount::text,reverses_id is not null from private.settlement_refunds where invoice_id=$1::text::uuid limit $2",
            ),
            (
                &mut result.net,
                "select amount::text,reverses_id is null from private.settlement_credits where invoice_id=$1::text::uuid limit $2",
            ),
        ] {
            let rows = sqlx::query_as::<_, (String, bool)>(q)
                .bind(key)
                .bind(LIMIT)
                .fetch_all(&mut *db)
                .await?;
            for (amount, subtract) in bounded(rows)? {
                let n = i128::from(cents(&amount)?);
                *sum += if subtract { -n } else { n };
            }
        }
        Ok(result)
    }
    fn allow_reversal(&self, n: i128) -> Result<()> {
        if self.refunded > (self.received - self.net - n).max(0) {
            return Err(STALE);
        }
        Ok(())
    }
}
pub(super) async fn apply(db: &mut PgConnection, p: Apply) -> Result<Value> {
    credit(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Some(id(&p.p_credit_note_id)?),
        None,
    )
    .await
}
pub(super) async fn unapply(db: &mut PgConnection, p: Unapply) -> Result<Value> {
    credit(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        None,
        Some(id(&p.p_application_id)?),
    )
    .await
}
async fn credit(
    db: &mut PgConnection,
    key: String,
    request: String,
    reason: String,
    note: Option<String>,
    prior: Option<String>,
) -> Result<Value> {
    scope(db, None, Some(&key), true).await?;
    if !valid(&reason, 5, 1000) {
        return Err(BAD);
    }
    let action = if prior.is_some() {
        "customer_credit_application_reversed"
    } else {
        "customer_credit_note_applied"
    };
    let command = json!({"action":action,"invoice_id":key,"credit_note_id":note,"application_id":prior,"reason":reason});
    if let Some(result) = retry(db, &request, &command).await? {
        return Ok(result);
    }
    let balance = Position::load(db, &key).await?;
    let note = if let Some(source) = &prior {
        let (note,amount,reversed):(String,String,bool)=sqlx::query_as("select c.credit_note_id::text,c.amount::text,exists(select from private.settlement_credits r where r.reverses_id=c.id) from private.settlement_credits c where c.id=$1::text::uuid and c.invoice_id=$2::text::uuid and c.reverses_id is null")
 .bind(source).bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if reversed {
            return Err(STALE);
        }
        balance.allow_reversal(i128::from(cents(&amount)?))?;
        note
    } else {
        let note = note.ok_or(BAD)?;
        let amount: String = sqlx::query_scalar(
            "select amount::text from private.receivable_notes where id=$1::text::uuid",
        )
        .bind(&note)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        if sqlx::query("select c.id from private.settlement_credits c where c.invoice_id=$1::text::uuid and c.credit_note_id=$2::text::uuid and c.reverses_id is null and not exists(select from private.settlement_credits r where r.reverses_id=c.id)").bind(&key).bind(&note).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
        if i128::from(cents(&amount)?) > balance.net {
            return Err(BAD);
        }
        note
    };
    let entry:String=sqlx::query_scalar("insert into private.receivable_applications(invoice_id,credit_note_id,reverses_id,reason,recorded_by) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,auth.uid()) returning id::text")
 .bind(key).bind(note).bind(prior).bind(reason.trim_matches(' ')).fetch_one(&mut *db).await?;
    finish(
        db,
        &request,
        command,
        &format!("accounting.{action}"),
        &entry,
    )
    .await
}
enum Event {
    Record(String, String),
    Reverse(String),
}
pub(super) async fn pay(db: &mut PgConnection, p: Pay) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reference,
        Event::Record(p.p_amount, p.p_paid_at),
        false,
    )
    .await
}
pub(super) async fn reverse(db: &mut PgConnection, p: Reverse) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Event::Reverse(id(&p.p_payment_id)?),
        false,
    )
    .await
}
pub(super) async fn refund(db: &mut PgConnection, p: Refund) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reference,
        Event::Record(p.p_amount, p.p_refunded_at),
        true,
    )
    .await
}
pub(super) async fn cancel(db: &mut PgConnection, p: Cancel) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Event::Reverse(id(&p.p_refund_id)?),
        true,
    )
    .await
}
async fn cash(
    db: &mut PgConnection,
    key: String,
    request: String,
    reference: String,
    event: Event,
    refund: bool,
) -> Result<Value> {
    scope(db, None, Some(&key), true).await?;
    let (amount, at, prior) = match event {
        Event::Reverse(id) => {
            if !valid(&reference, 5, 1000) {
                return Err(BAD);
            }
            (None, None, Some(id))
        }
        Event::Record(raw, time) => {
            if !valid(&reference, 1, if refund { 120 } else { 1000 })
                || refund && reference.chars().any(char::is_control)
            {
                return Err(BAD);
            }
            let n = money(&raw)?;
            let at = time.parse::<Timestamp>().map_err(|_| BAD)?;
            let now: String = sqlx::query_scalar("select clock_timestamp()::text")
                .fetch_one(&mut *db)
                .await?;
            if at > stamp(&now)? {
                return Err(BAD);
            }
            (
                Some(n),
                Some(utc(
                    Timestamp::from_microsecond(at.as_microsecond()).map_err(|_| BAD)?
                )),
                None,
            )
        }
    };
    let action = match (refund, prior.is_some()) {
        (true, true) => "customer_refund_reversed",
        (true, false) => "customer_refund_recorded",
        (false, true) => "customer_payment_reversed",
        (false, false) => "customer_payment_recorded",
    };
    let command = if refund {
        json!({"action":action,"invoice_id":key,"amount":amount.map(decimal),"refunded_at":at,"reference":reference,"refund_id":prior})
    } else {
        json!({"action":"customer_payment","invoice_id":key,"amount":amount.map(decimal),"paid_at":at,"reference":reference,"reverses_id":prior})
    };
    if let Some(r) = retry(db, &request, &command).await? {
        return Ok(r);
    }
    let balance = Position::load(db, &key).await?;
    let memo = reference.trim_matches(' ');
    let n = if let Some(old) = &prior {
        let query = if refund {
            "select p.amount::text,exists(select from private.settlement_refunds r where r.reverses_id=p.id) from private.settlement_refunds p where p.invoice_id=$1::text::uuid and p.id=$2::text::uuid and p.reverses_id is null"
        } else {
            "select p.amount::text,exists(select from private.settlement_payments r where r.reverses_id=p.id) from private.settlement_payments p where p.invoice_id=$1::text::uuid and p.id=$2::text::uuid and p.reverses_id is null"
        };
        let (amount, reversed): (String, bool) = sqlx::query_as(query)
            .bind(&key)
            .bind(old)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(if refund { DENIED } else { BAD })?;
        if reversed {
            return Err(if refund { STALE } else { BAD });
        }
        let n = i128::from(cents(&amount)?);
        if !refund {
            balance.allow_reversal(n)?
        }
        n
    } else {
        let n = amount.ok_or(BAD)?;
        if refund {
            if n > balance.received - balance.refunded - balance.net {
                return Err(STALE);
            }
            if sqlx::query("select p.id from private.settlement_refunds p where p.invoice_id=$1::text::uuid and p.reverses_id is null and lower(p.reference)=lower($2) and not exists(select from private.settlement_refunds r where r.reverses_id=p.id)").bind(&key).bind(memo).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
        } else {
            if sqlx::query("select p.id from private.settlement_payments p where p.invoice_id=$1::text::uuid and p.reverses_id is null and lower(p.reference)=lower($2) and p.amount=$3::text::numeric and p.paid_at=$4::text::timestamptz and not exists(select from private.settlement_payments r where r.reverses_id=p.id)").bind(&key).bind(memo).bind(decimal(n)).bind(&at).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
            if balance.received + n > balance.original {
                return Err(BAD);
            }
        }
        n
    };
    let query = if refund {
        "insert into private.receivable_refunds(invoice_id,amount,refunded_at,reference,reverses_id,recorded_by) values($1::text::uuid,$2::text::numeric,$3::text::timestamptz,$4,$5::text::uuid,auth.uid()) returning id::text"
    } else {
        "insert into private.receivable_payments(invoice_id,amount,paid_at,reference,reverses_id,recorded_by) values($1::text::uuid,$2::text::numeric,coalesce($3::text::timestamptz,clock_timestamp()),$4,$5::text::uuid,auth.uid()) returning id::text"
    };
    let entry: String = sqlx::query_scalar(query)
        .bind(key)
        .bind(decimal(n))
        .bind(at)
        .bind(memo)
        .bind(prior)
        .fetch_one(&mut *db)
        .await?;
    finish(
        db,
        &request,
        command,
        &format!("accounting.{action}"),
        &entry,
    )
    .await
}
