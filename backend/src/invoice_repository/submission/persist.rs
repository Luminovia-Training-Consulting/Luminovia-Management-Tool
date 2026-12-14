use super::*;
pub(super) async fn previous(db: &mut PgConnection, req: &Request) -> Result<Option<String>> {
    let Some(row)=sqlx::query("select id::text,number,document_version_id::text,issued_on::text,due_on::text,series_approval_id::text,exception_approval_id::text from private.submission_previous")
 .fetch_optional(&mut *db).await? else{return Ok(None)};
    let key = text(&row, "id")?;
    if text(&row, "number")? != req.number
        || text(&row, "document_version_id")? != req.version
        || text(&row, "issued_on")? != req.issued
    {
        return Err(BAD);
    }
    let series = row.try_get::<Option<&str>, _>("series_approval_id")?;
    let matches = match &req.source {
        Source::Series(id) => series == Some(id.as_str()),
        Source::Exception(id) => {
            row.try_get::<Option<&str>, _>("exception_approval_id")? == Some(id.as_str())
        }
        Source::Claims { ids, due } => {
            let previous: Vec<String> = sqlx::query_scalar(
                "select claim_id::text from private.submission_items order by claim_id",
            )
            .fetch_all(db)
            .await?;
            series.is_none()
                && row.try_get::<&str, _>("due_on")? == due.as_str()
                && previous.as_slice() == ids.as_slice()
        }
    };
    if !matches {
        return Err(BAD);
    }
    Ok(Some(key))
}

fn failure(error: sqlx::Error) -> ReadError {
    if let Some(db) = error.as_database_error() {
        if db.message() == "invoice_correction_same_number"
            || db.constraint() == Some("invoices_user_id_number_key")
        {
            return ReadError::InvoiceNumberConflict;
        }
        if db.constraint() == Some("one_active_invoice_per_claim")
            || db.message().contains("active invoice")
        {
            return ReadError::ActiveInvoice;
        }
        if db.code().as_deref() == Some("PT409") {
            return STALE;
        }
    }
    error.into()
}

pub(super) async fn insert(
    db: &mut PgConnection,
    req: &Request,
    mut invoice: Invoice,
) -> Result<Value> {
    let (exception, series) = match &req.source {
        Source::Claims { .. } => (None, None),
        Source::Exception(id) => (Some(id), None),
        Source::Series(id) => (None, Some(id)),
    };
    let key:String=sqlx::query_scalar("insert into private.submission_write_invoice(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id)
 values(auth.uid(),$1,$2::text::date,$3::text::date,$4,$5::text::numeric,$6::text::uuid,$7::text::uuid,$8::text::uuid,$9::text::uuid)
 returning id::text")
 .bind(&req.number).bind(&req.issued).bind(&invoice.due).bind(&invoice.currency)
 .bind(decimal(invoice.amount)).bind(&req.version).bind(&req.client).bind(exception).bind(series)
 .fetch_one(&mut *db).await.map_err(failure)?;
    let mut claims = Vec::new();
    let mut amendments = Vec::new();
    let mut interim = Vec::new();
    for item in invoice.items {
        claims.push(item.claim);
        amendments.push(item.amendment);
        interim.push(item.interim);
    }
    let rows=sqlx::query("insert into private.submission_write_items(invoice_id,claim_id,amendment_id,interim)
 select $1::text::uuid,x.claim::uuid,x.amendment::uuid,x.interim from unnest($2::text[],$3::text[],$4::boolean[]) as x(claim,amendment,interim)")
 .bind(&key).bind(&claims).bind(amendments).bind(interim).execute(&mut *db).await.map_err(failure)?.rows_affected();
    if rows != claims.len() as u64 {
        return Err(INVALID);
    }
    if !invoice.credits.is_empty() {
        let rows = sqlx::query(
            "insert into private.submission_write_credits(invoice_id,payment_id)
 select $1::text::uuid,payment::uuid from unnest($2::text[]) as x(payment)",
        )
        .bind(&key)
        .bind(&invoice.credits)
        .execute(&mut *db)
        .await
        .map_err(failure)?
        .rows_affected();
        if rows != invoice.credits.len() as u64 {
            return Err(INVALID);
        }
    }
    invoice.audit["currency"] = Value::String(invoice.currency);
    invoice.audit["accepted_compensation"] = money(invoice.amount)?;
    sqlx::query(
        "insert into private.submission_write_audit(actor_id,action,resource_id,details)
 values(auth.uid(),'invoice.submitted',$1::text::uuid,$2::text::jsonb)",
    )
    .bind(&key)
    .bind(invoice.audit.to_string())
    .execute(db)
    .await
    .map_err(failure)?;
    Ok(Value::String(key))
}
