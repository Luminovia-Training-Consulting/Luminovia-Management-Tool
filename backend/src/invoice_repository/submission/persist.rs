use super::*;
use crate::invoice_repository::invoice_item::{Activation, Authority};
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
    let exception = row.try_get::<Option<&str>, _>("exception_approval_id")?;
    let matches = match &req.source {
        Source::Series(id) => exception.is_none() && series == Some(id.as_str()),
        Source::Exception(id) => series.is_none() && exception == Some(id.as_str()),
        Source::Claims { ids, due } => {
            let previous: Vec<String> = sqlx::query_scalar(
                "select claim_id::text from private.submission_items order by claim_id",
            )
            .fetch_all(db)
            .await?;
            series.is_none()
                && exception.is_none()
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
    // Compare the exact values about to be written with the original
    // locked authority before creating the invoice, audit or credit rows.
    let (exception, series) = match &req.source {
        Source::Claims { ids, due }
            if due == &invoice.due
                && ids.len() == invoice.items.len()
                && !ids.is_empty()
                && ids.iter().zip(&invoice.items).all(|(id, item)| {
                    id == &item.claim && matches!(item.authority, Authority::Ordinary { .. })
                }) =>
        {
            (None, None)
        }
        Source::Exception(id)
            if matches!(
                invoice.items.as_slice(),
                [Item {
                    authority: Authority::Exception { .. },
                    ..
                }]
            ) =>
        {
            (Some(id), None)
        }
        Source::Series(id)
            if matches!(
                invoice.items.as_slice(),
                [Item {
                    authority: Authority::Series { .. },
                    ..
                }]
            ) =>
        {
            (None, Some(id))
        }
        _ => return Err(STALE),
    };
    for item in &invoice.items {
        item.authority.validate(
            Activation::Insert,
            item.interim,
            invoice.amount,
            &invoice.currency,
            &invoice.due,
        )?;
    }
    let key: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_SUBMISSION_WRITE_INVOICE,
    )
    .bind(&req.number)
    .bind(&req.issued)
    .bind(&invoice.due)
    .bind(&invoice.currency)
    .bind(decimal(invoice.amount))
    .bind(&req.version)
    .bind(&req.client)
    .bind(exception)
    .bind(series)
    .fetch_one(&mut *db)
    .await
    .map_err(failure)?;
    crate::invoice_repository::invoice_item::authorise(db, &key).await?;
    let mut claims = Vec::new();
    let mut amendments = Vec::new();
    let mut interim = Vec::new();
    for item in invoice.items {
        claims.push(item.claim);
        amendments.push(item.amendment);
        interim.push(item.interim);
    }
    let rows =
        sqlx::query(crate::invoice_repository::business_activity::CREATED_SUBMISSION_WRITE_ITEMS)
            .bind(&key)
            .bind(&claims)
            .bind(amendments)
            .bind(interim)
            .execute(&mut *db)
            .await
            .map_err(failure)?
            .rows_affected();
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
    sqlx::query(crate::admin_activity::SUBMISSION_WRITE_AUDIT)
        .bind(&key)
        .bind(invoice.audit.to_string())
        .execute(db)
        .await
        .map_err(failure)?;
    Ok(Value::String(key))
}
