//! Batch all related evidence. The immutable approval basis is compared to
//! typed dates and integer amounts, independent of JSON decimal formatting.
use super::*;
pub(super) struct Invoice {
    pub id: String,
    pub number: String,
    pub status: String,
}
pub(in crate::invoice_repository) struct Facts {
    pub title: String,
    pub currency: String,
    pub status: String,
    pub mine: bool,
    pub internal: bool,
    pub contract: Option<String>,
    pub created: Timestamp,
    pub ceiling: i128,
    pub invoiced: bool,
    pub reserved: bool,
    pub pending: bool,
    pub released: bool,
    pub future: bool,
    pub credited: i128,
    pub paid: Vec<String>,
    pub(super) invoices: BTreeMap<String, Invoice>,
    elapsed: bool,
    correction: bool,
    blocked: bool,
    amendment: Option<String>,
    sessions: Vec<Value>,
    payments: Vec<Value>,
}
impl Facts {
    pub fn basis(&self) -> Result<Value> {
        Ok(
            json!({"status":self.status,"contract_id":self.contract,"amendment":self.amendment,"maximum_amount":money(self.ceiling)?,"currency":self.currency,"sessions":self.sessions}),
        )
    }
    pub fn current(&self, r: &PgRow) -> Result<bool> {
        let basis: Value = serde_json::from_str(text(r, "basis")?).map_err(|_| INVALID)?;
        let Some(amount) = basis["maximum_amount"].as_number() else {
            return Ok(false);
        };
        Ok(basis["status"] == self.status
            && basis["contract_id"] == json!(self.contract)
            && basis["amendment"] == json!(self.amendment)
            && i128::from(cents(&amount.to_string())?) == self.ceiling
            && basis["currency"] == self.currency
            && basis["sessions"].as_array() == Some(&self.sessions))
    }
    pub fn final_ready(&self) -> bool {
        !self.internal
            && !self.blocked
            && matches!(self.status.as_str(), "cancelled" | "confirmed")
            && !self.paid.is_empty()
            && !self.future
    }
    pub fn gate(&self, kind: &str) -> bool {
        !self.correction
            && match kind {
                "final" => self.final_ready(),
                "interim" => {
                    !self.internal
                        && !self.blocked
                        && self.status == "confirmed"
                        && self.elapsed
                        && self.future
                }
                _ => false,
            }
    }
    pub fn credits(&self, ids: &[String]) -> Vec<&Value> {
        let ids = ids.iter().map(String::as_str).collect::<BTreeSet<_>>();
        self.payments
            .iter()
            .filter(|v| v["payment_id"].as_str().is_some_and(|k| ids.contains(k)))
            .collect()
    }
}
pub(in crate::invoice_repository) async fn load(
    db: &mut PgConnection,
    claims: &[&str],
) -> Result<BTreeMap<String, Facts>> {
    let mut result = BTreeMap::new();
    if claims.is_empty() {
        return Ok(result);
    }
    let now = Timestamp::now();
    let rows=bounded(sqlx::query("select c.id::text,c.title,c.status,c.currency,c.mine,c.company_internal,c.total_amount::text,c.invoiced,
        c.contract_id::text,c.created_at::text,c.amendment::text,c.amended,
        exists(select from private.series_exceptions e where e.claim_id=c.id and e.revoked_at is null) as exception,
        exists(select from private.series_corrections a where a.claim_id=c.id and a.withdrawn_at is null) as correction
        from private.series_claims_v2 c where c.id=any($1::text[]::uuid[]) limit $2").bind(claims).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for r in rows {
        let ceiling = i128::from(cents(
            optional(&r, "amended")?.unwrap_or(text(&r, "total_amount")?),
        )?);
        result.insert(
            r.try_get("id")?,
            Facts {
                title: r.try_get("title")?,
                currency: r.try_get("currency")?,
                status: r.try_get("status")?,
                mine: flag(&r, "mine")?,
                internal: flag(&r, "company_internal")?,
                contract: r.try_get("contract_id")?,
                created: stamp(text(&r, "created_at")?)?,
                ceiling,
                invoiced: flag(&r, "invoiced")?,
                reserved: false,
                pending: false,
                released: false,
                future: false,
                elapsed: false,
                credited: 0,
                paid: vec![],
                invoices: BTreeMap::new(),
                correction: flag(&r, "correction")?,
                blocked: flag(&r, "exception")?,
                amendment: r.try_get("amendment")?,
                sessions: vec![],
                payments: vec![],
            },
        );
    }
    let slots=bounded(sqlx::query("select claim_id::text,id::text,starts_at::text,ends_at::text,released_at::text
        from private.case_sessions where claim_id=any($1::text[]::uuid[]) and not superseded order by claim_id,id limit $2")
        .bind(claims).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for slot in slots {
        let f = result.get_mut(text(&slot, "claim_id")?).ok_or(INVALID)?;
        let end = stamp(text(&slot, "ends_at")?)?;
        let released = date(&slot, "released_at")?;
        if released.is_some() {
            f.released = true
        } else if end > now {
            f.future = true
        } else {
            f.elapsed = true
        }
        f.sessions.push(json!([
            text(&slot, "id")?,
            date(&slot, "starts_at")?,
            date(&slot, "ends_at")?,
            released
        ]));
    }
    let items = bounded(
        sqlx::query(
            "select claim_id::text,id::text,interim,number,status,series_approval_id::text
        from private.series_items where claim_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(claims)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    for item in items {
        let f = result.get_mut(text(&item, "claim_id")?).ok_or(INVALID)?;
        f.blocked |= !flag(&item, "interim")? || text(&item, "status")? != "paid";
        if let Some(id) = optional(&item, "series_approval_id")? {
            f.invoices.insert(
                id.into(),
                Invoice {
                    id: item.try_get("id")?,
                    number: item.try_get("number")?,
                    status: item.try_get("status")?,
                },
            );
        }
    }
    let reserved = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select claim_id::text,id::text from private.series_approvals
        where claim_id=any($1::text[]::uuid[]) and revoked_at is null limit $2",
        )
        .bind(claims)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    for (claim, approval) in reserved {
        let f = result.get_mut(&claim).ok_or(INVALID)?;
        f.reserved = true;
        f.pending |= f.invoices.get(&approval).is_none_or(|i| i.status != "paid");
    }
    let payments = bounded(
        sqlx::query(
            "select claim_id::text,id::text,invoice_id::text,number,amount::text,paid_at::text,
        voided_at is not null as voided,active,interim from private.series_payments p
        where claim_id=any($1::text[]::uuid[]) order by p.paid_at,p.id limit $2",
        )
        .bind(claims)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )?;
    let mut seen = BTreeSet::new();
    for p in payments {
        let claim = text(&p, "claim_id")?;
        let f = result.get_mut(claim).ok_or(INVALID)?;
        let id = text(&p, "id")?;
        let amount = cash(&p, "amount")?;
        if flag(&p, "active")? && flag(&p, "interim")? && !flag(&p, "voided")? {
            f.credited += amount;
            f.paid.push(id.into());
        }
        if seen.insert((claim.to_owned(), id.to_owned())) {
            f.payments.push(json!({"payment_id":id,"invoice_id":text(&p,"invoice_id")?,"invoice_number":text(&p,"number")?,
                "amount":money(amount)?,"paid_at":date(&p,"paid_at")?}));
        }
    }
    for f in result.values_mut() {
        f.paid.sort_unstable()
    }
    Ok(result)
}
