use super::*;
use crate::invoice_repository::invoice_item::Authority;
pub(super) async fn ordinary(db: &mut PgConnection, ids: &[String], due: &str) -> Result<Invoice> {
    let locked=sqlx::query("select id from private.submission_lock_claim where id=any($1::text[]::uuid[]) order by id for update")
 .bind(ids).fetch_all(&mut *db).await?;
    if locked.len() != ids.len() {
        return Err(DENIED);
    }
    // Read after locking so a concurrent reassignment cannot produce stale terms.
    let rows=sqlx::query("select c.id::text,c.job_id::text,c.status,c.invoiced,c.company_internal,s.currency::text,
 s.amended,s.total_amount::text,s.amendment::text from private.case_claims c
 join private.series_claims_v2 s on s.id=c.id where c.mine and c.id=any($1::text[]::uuid[]) order by c.id")
 .bind(ids).fetch_all(&mut *db).await?;
    if rows.len() != ids.len() {
        return Err(DENIED);
    }
    let mut jobs = Vec::new();
    for r in &rows {
        if r.try_get::<bool, _>("company_internal")? {
            return Err(BAD);
        }
        match r.try_get::<&str, _>("status")? {
            "cancelled" => return Err(ReadError::InvoiceReviewRequired),
            "confirmed" => jobs.push(r.try_get::<&str, _>("job_id")?),
            _ => return Err(DENIED),
        }
    }
    let reserved = sqlx::query(
        "select 1 from private.series_approvals
         where mine and claim_id=any($1::text[]::uuid[]) and revoked_at is null limit 1",
    )
    .bind(ids)
    .fetch_optional(&mut *db)
    .await?
    .is_some();
    if reserved {
        return Err(STALE);
    }
    let claim_ids = ids.iter().map(String::as_str).collect::<Vec<_>>();
    let mut schedules = invoice_cases::schedules(db, &claim_ids, false).await?;
    let planned = invoice_cases::planned(db, &jobs).await?;
    let now = Timestamp::now();
    let mut existing = false;
    for (r, job) in rows.iter().zip(jobs) {
        let schedule = schedules
            .remove(r.try_get::<&str, _>("id")?)
            .unwrap_or_default();
        if schedule
            .reason("confirmed", planned.get(job).copied().unwrap_or_default())
            .is_some()
        {
            return Err(ReadError::InvoiceReviewRequired);
        }
        if schedule.end.is_some_and(|end| end > now) {
            return Err(ReadError::InvoiceNotReady);
        }
        existing |= r.try_get::<bool, _>("invoiced")?;
    }
    if existing {
        return Err(ReadError::ActiveInvoice);
    }
    let currency = text(rows.first().ok_or(BAD)?, "currency")?;
    let mut amount = 0i128;
    let mut items = Vec::new();
    for r in rows {
        if text(&r, "currency")? != currency {
            return Err(BAD);
        }
        let accepted = r
            .try_get::<Option<&str>, _>("amended")?
            .unwrap_or(r.try_get("total_amount")?);
        amount += i128::from(cents(accepted)?);
        items.push(Item {
            claim: text(&r, "id")?,
            amendment: r.try_get("amendment")?,
            interim: false,
            authority: Authority::Ordinary {
                confirmed: r.try_get::<&str, _>("status")? == "confirmed",
                reserved,
            },
        });
    }
    if amount <= 0 {
        return Err(BAD);
    }
    Ok(Invoice {
        amount,
        currency,
        due: due.to_owned(),
        items,
        credits: vec![],
        audit: json!({}),
    })
}

pub(super) async fn approved(
    db: &mut PgConnection,
    approval: &str,
    is_series: bool,
) -> Result<Invoice> {
    let lock = if is_series {
        "select c.id::text from private.submission_lock_claim c join private.submission_lock_series a on a.claim_id=c.id for update of c,a"
    } else {
        "select c.id::text from private.submission_lock_claim c join private.submission_lock_exception a on a.claim_id=c.id for update of c,a"
    };
    let claim: String = sqlx::query_scalar(lock)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let query = if is_series {
        "select id::text,currency::text,due_on::text,gross_amount::text,credit_amount::text,kind,basis::text,
 basis->>'amendment' as amendment,credited_payment_ids::text[] as credits,revoked_at is not null as revoked
 from private.series_approvals where id=$1::text::uuid and claim_id=$2::text::uuid and mine"
    } else {
        "select id::text,currency::text,due_on::text,amount::text,basis::text,basis->>'amendment' as amendment,
 revoked_at is not null as revoked from private.series_exceptions where id=$1::text::uuid and claim_id=$2::text::uuid and mine"
    };
    let row = sqlx::query(query)
        .bind(approval)
        .bind(&claim)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let facts = series::facts::load(db, &[&claim])
        .await?
        .remove(&claim)
        .ok_or(DENIED)?;
    if !facts.mine {
        return Err(DENIED);
    }
    if facts.internal {
        return Err(BAD);
    }
    let currency = text(&row, "currency")?;
    let due = text(&row, "due_on")?;
    let (amount, interim, credits, audit, authority) = if is_series {
        if !series::usable(&row, &facts)? {
            return Err(STALE);
        }
        let gross = i128::from(cents(row.try_get("gross_amount")?)?);
        let credit = i128::from(cents(row.try_get("credit_amount")?)?);
        let kind = text(&row, "kind")?;
        (
            gross - credit,
            kind == "interim",
            row.try_get::<Vec<String>, _>("credits")?,
            json!({"series_approval_id":approval,"kind":kind,"credit_amount":money(credit)?}),
            Authority::Series {
                kind,
                gross,
                credited: credit,
                currency: currency.clone(),
                due: due.clone(),
            },
        )
    } else {
        let mature = (facts.status == "cancelled"
            || (facts.status == "confirmed" && facts.released))
            && !facts.future;
        if row.try_get::<bool, _>("revoked")?
            || facts.reserved
            || facts.invoiced
            || !mature
            || !facts.current(&row)?
        {
            return Err(STALE);
        }
        let amount = i128::from(cents(row.try_get("amount")?)?);
        (
            amount,
            false,
            vec![],
            json!({"exception_approval_id":approval}),
            Authority::Exception {
                amount,
                currency: currency.clone(),
                due: due.clone(),
                reserved: facts.reserved,
            },
        )
    };
    Ok(Invoice {
        amount,
        currency,
        due,
        items: vec![Item {
            claim,
            amendment: row.try_get("amendment")?,
            interim,
            authority,
        }],
        credits,
        audit,
    })
}
