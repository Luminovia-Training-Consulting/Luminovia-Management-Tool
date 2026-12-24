use super::*;
// Batch evidence for only the returned keys, never for the look-ahead row.
mod dao;
struct Evidence {
    invoice: dao::Invoice,
    links: Vec<Value>,
    payments: Vec<Value>,
    paid: i128,
}
impl Evidence {
    fn link(&mut self, row: &dao::Link) {
        let name = row
            .name
            .as_deref()
            .or(self.invoice.name.as_deref())
            .unwrap_or("");
        self.links.push(json!({"claim_id":row.claim,"job_id":row.job,"title":row.title,"customer_name":name,"active_invoice_item":row.active}));
    }
    fn payment(&mut self, row: &dao::Payment) -> Result<()> {
        if row.currency != self.invoice.currency {
            return Err(INVALID);
        }
        let n = i128::from(cents(&row.amount)?);
        let voided = row.voided.as_deref().map(instant).transpose()?;
        if voided.is_none() {
            self.paid += if row.reversal.is_some() { -n } else { n };
        }
        self.payments.push(json!({"id":row.id,"amount":fixed(n)?,"currency":row.currency,"paid_at":instant(&row.paid)?,"reference":row.reference,"voided_at":voided,"void_reason":row.reason,"reverses_id":row.reversal}));
        Ok(())
    }
    fn render(self, customer: bool, dates: bool) -> Result<Value> {
        let invoice = self.invoice;
        let total = i128::from(cents(invoice.amount.as_str())?);
        let hash = invoice.hash.as_str();
        if self.paid < 0
            || self.paid > total
            || invoice.number.as_str().trim().is_empty()
            || hash.len() != 64
            || !hash.bytes().all(|c| matches!(c,b'a'..=b'f'|b'0'..=b'9'))
            || customer && invoice.due.as_str() < invoice.issued.as_str()
        {
            return Err(INVALID);
        }
        let status = if !customer {
            invoice.status.as_deref().ok_or(INVALID)?
        } else if self.paid == total && !self.payments.is_empty() {
            "paid"
        } else if self.paid > 0 {
            "partially_paid"
        } else {
            "registered"
        };
        let mut out = json!({"id":invoice.id.as_str(),"kind":if customer{"customer_invoice"}else{"lecturer_invoice"},"number":invoice.number.as_str(),
   "issued_on":invoice.issued.as_str(),"due_on":invoice.due.as_str(),"currency":invoice.currency.as_str(),"recorded_total":fixed(total)?,"paid_total":fixed(self.paid)?,"outstanding_total":fixed(total-self.paid)?,
   "status":status,"document_id":invoice.document.as_str(),"document_version_id":invoice.version.as_str(),"document_sha256":hash,
   "organisation_id":invoice.organisation,"organisation_name":invoice.name,"accepted_charge_total":invoice.charge,"difference_reason":invoice.reason,
   "assignments":self.links,"payments":self.payments,"credit_note_reference":null,"tax":{"status":"not_recorded","net":null,"gross":null,"vat_amount":null,"vat_rate":null}});
        if dates {
            out["created_at"] = json!(instant(invoice.created.as_str())?);
        }
        Ok(out)
    }
}
pub(super) async fn load(
    db: &mut PgConnection,
    source: Source,
    keys: &[String],
    dates: bool,
) -> Result<Vec<Value>> {
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let customer = source.customer();
    let mut entries = BTreeMap::<String, Evidence>::new();
    let mut link_keys = Vec::with_capacity(keys.len());
    let mut link_count = 0;
    for invoice in dao::invoices(db, customer, keys).await? {
        let snapshot = invoice.snapshot.as_deref();
        let links = if let Some(raw) = snapshot {
            if source != Source::Customer {
                return Err(DENIED);
            }
            customer_links::issued(
                raw,
                invoice.name.as_deref().ok_or(INVALID)?,
                &mut link_count,
            )?
        } else {
            link_keys.push(invoice.id.clone());
            vec![]
        };
        entries.insert(
            invoice.id.clone(),
            Evidence {
                invoice,
                links,
                payments: vec![],
                paid: 0,
            },
        );
    }
    if entries.len() != keys.len() {
        return Err(DENIED);
    }
    let budget = (LIMIT as usize)
        .checked_sub(link_count)
        .ok_or(ReadError::TooLarge)?;
    let links = dao::links(db, customer, &link_keys, budget as u64).await?;
    if links.len() >= budget {
        return Err(ReadError::TooLarge);
    }
    for link in links {
        entries.get_mut(&link.invoice).ok_or(INVALID)?.link(&link);
    }
    for payment in dao::payments(db, customer, keys, LIMIT as u64).await? {
        entries
            .get_mut(&payment.invoice)
            .ok_or(INVALID)?
            .payment(&payment)?;
    }
    keys.iter()
        .map(|key| entries.remove(key).ok_or(INVALID)?.render(customer, dates))
        .collect()
}
