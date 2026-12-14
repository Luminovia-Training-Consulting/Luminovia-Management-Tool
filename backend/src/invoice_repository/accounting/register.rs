use super::*;
// Batch evidence for only the returned keys, never for the look-ahead row.
const LECTURER: &str = "select id::text,number,issued_on::text,due_on::text,currency,total_amount::text,document_id::text,document_version_id::text,document_sha256,created_at::text,status::text,null::text,null::text,null::text,null::text from private.register_lecturer where id=any($1::text[]::uuid[])";
const CUSTOMER: &str = "select id::text,number,issued_on::text,due_on::text,currency,total_amount::text,document_id::text,document_version_id::text,document_sha256,created_at::text,null::text,organisation_id::text,organisation_name,accepted_charge_total::text,difference_reason,claim_references::text from private.register_customer where id=any($1::text[]::uuid[])";
const PERSONAL_LINKS: &str = "select invoice_id::text,claim_id::text,job_id::text,title,customer_name,active from private.register_lecturer_links where invoice_id=any($1::text[]::uuid[]) order by invoice_id,claim_id limit $2";
const CUSTOMER_LINKS: &str = "select invoice_id::text,claim_id,job_id,title,null::text,true from private.register_customer_links where invoice_id=any($1::text[]::uuid[]) order by invoice_id,pos limit $2";
const PERSONAL_PAID: &str = "select invoice_id::text,id::text,amount::text,currency,paid_at::text,reference,voided_at::text,void_reason,null::text from private.register_lecturer_paid where invoice_id=any($1::text[]::uuid[]) order by invoice_id,created_at,id limit $2";
const CUSTOMER_PAID: &str = "select invoice_id::text,id::text,amount::text,currency,paid_at::text,reference,null::text,null::text,reverses_id::text from private.register_customer_paid where invoice_id=any($1::text[]::uuid[]) order by invoice_id,created_at,id limit $2";
struct Evidence {
    invoice: PgRow,
    links: Vec<Value>,
    payments: Vec<Value>,
    paid: i128,
}
impl Evidence {
    fn link(&mut self, row: &PgRow) -> Result<()> {
        let opt = |i: usize| row.try_get::<Option<&str>, _>(i);
        let name = opt(4)?
            .or(self.invoice.try_get::<Option<&str>, _>(12)?)
            .unwrap_or("");
        self.links.push(json!({"claim_id":opt(1)?,"job_id":row.try_get::<&str,_>(2)?,"title":row.try_get::<&str,_>(3)?,"customer_name":name,"active_invoice_item":row.try_get::<bool,_>(5)?}));
        Ok(())
    }
    fn payment(&mut self, row: &PgRow) -> Result<()> {
        let text = |i: usize| row.try_get::<&str, _>(i);
        let opt = |i: usize| row.try_get::<Option<&str>, _>(i);
        if text(3)? != self.invoice.try_get::<&str, _>(4)? {
            return Err(INVALID);
        }
        let n = i128::from(cents(text(2)?)?);
        let voided = opt(6)?.map(instant).transpose()?;
        let reverses = opt(8)?;
        if voided.is_none() {
            self.paid += if reverses.is_some() { -n } else { n };
        }
        self.payments.push(json!({"id":text(1)?,"amount":fixed(n)?,"currency":text(3)?,"paid_at":instant(text(4)?)?,"reference":text(5)?,"voided_at":voided,"void_reason":opt(7)?,"reverses_id":reverses}));
        Ok(())
    }
    fn render(self, customer: bool, dates: bool) -> Result<Value> {
        let text = |i: usize| self.invoice.try_get::<&str, _>(i);
        let opt = |i: usize| self.invoice.try_get::<Option<&str>, _>(i);
        let total = i128::from(cents(text(5)?)?);
        let hash = text(8)?;
        if self.paid < 0
            || self.paid > total
            || text(1)?.trim().is_empty()
            || hash.len() != 64
            || !hash.bytes().all(|c| matches!(c,b'a'..=b'f'|b'0'..=b'9'))
            || customer && text(3)? < text(2)?
        {
            return Err(INVALID);
        }
        let status = if !customer {
            text(10)?
        } else if self.paid == total && !self.payments.is_empty() {
            "paid"
        } else if self.paid > 0 {
            "partially_paid"
        } else {
            "registered"
        };
        let mut out = json!({"id":text(0)?,"kind":if customer{"customer_invoice"}else{"lecturer_invoice"},"number":text(1)?,
   "issued_on":text(2)?,"due_on":text(3)?,"currency":text(4)?,"recorded_total":fixed(total)?,"paid_total":fixed(self.paid)?,"outstanding_total":fixed(total-self.paid)?,
   "status":status,"document_id":text(6)?,"document_version_id":text(7)?,"document_sha256":hash,
   "organisation_id":opt(11)?,"organisation_name":opt(12)?,"accepted_charge_total":opt(13)?,"difference_reason":opt(14)?,
   "assignments":self.links,"payments":self.payments,"credit_note_reference":null,"tax":{"status":"not_recorded","net":null,"gross":null,"vat_amount":null,"vat_rate":null}});
        if dates {
            out["created_at"] = json!(instant(text(9)?)?);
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
    let (head, links, paid) = if customer {
        (CUSTOMER, CUSTOMER_LINKS, CUSTOMER_PAID)
    } else {
        (LECTURER, PERSONAL_LINKS, PERSONAL_PAID)
    };
    let mut entries = BTreeMap::<String, Evidence>::new();
    let mut link_keys = Vec::with_capacity(keys.len());
    let mut link_count = 0;
    for invoice in sqlx::query(head).bind(keys).fetch_all(&mut *db).await? {
        let snapshot = if customer {
            invoice.try_get::<Option<&str>, _>("claim_references")?
        } else {
            None
        };
        let links = if let Some(raw) = snapshot {
            if source != Source::Customer {
                return Err(DENIED);
            }
            customer_links::issued(raw, invoice.try_get("organisation_name")?, &mut link_count)?
        } else {
            link_keys.push(invoice.try_get::<String, _>(0)?);
            vec![]
        };
        entries.insert(
            invoice.try_get(0)?,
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
    for (query, payment, ids, budget) in [
        (
            links,
            false,
            link_keys.as_slice(),
            LIMIT - link_count as i64,
        ),
        (paid, true, keys, LIMIT),
    ] {
        if ids.is_empty() {
            continue;
        }
        for row in bounded(
            sqlx::query(query)
                .bind(ids)
                .bind(budget)
                .fetch_all(&mut *db)
                .await?,
        )? {
            let entry = entries.get_mut(row.try_get::<&str, _>(0)?).ok_or(INVALID)?;
            if payment {
                entry.payment(&row)?;
            } else {
                link_count += 1;
                if link_count > MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
                entry.link(&row)?;
            }
        }
    }
    keys.iter()
        .map(|key| entries.remove(key).ok_or(INVALID)?.render(customer, dates))
        .collect()
}
