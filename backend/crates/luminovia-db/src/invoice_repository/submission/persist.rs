use super::*;
use crate::invoice_repository::invoice_item::{Activation, Authority};
pub(super) async fn previous(db: &mut PgConnection, req: &Request) -> Result<Option<String>> {
    let Some(row) = crate::invoice_repository::projection_dao::submission_previous()
        .row_optional(&mut *db)
        .await?
    else {
        return Ok(None);
    };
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
            let previous: Vec<String> =
                crate::invoice_repository::projection_dao::submission_items()
                    .scalar_all(db)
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
    let key = write_dao::create(db, req, &invoice, exception, series)
        .await
        .map_err(failure)?;
    crate::invoice_repository::invoice_item::authorise(db, &key).await?;
    let rows = write_dao::lines(db, &key, &invoice.items)
        .await
        .map_err(failure)?;
    if rows != invoice.items.len() as u64 {
        return Err(INVALID);
    }
    if !invoice.credits.is_empty() {
        let rows = dao::credits(db, &key, &invoice.credits)
            .await
            .map_err(failure)?;
        if rows != invoice.credits.len() as u64 {
            return Err(INVALID);
        }
    }
    invoice.audit["currency"] = Value::String(invoice.currency);
    invoice.audit["accepted_compensation"] = money(invoice.amount)?;
    crate::invoice_repository::journal_dao::submission_write_audit(
        db,
        &key,
        &(invoice.audit.to_string()),
    )
    .await
    .map_err(failure)?;
    Ok(Value::String(key))
}
