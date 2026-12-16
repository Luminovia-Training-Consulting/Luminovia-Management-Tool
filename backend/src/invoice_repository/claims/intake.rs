use super::*;
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum List {
    Page {
        p_organisation_id: Value,
        p_status: Value,
        p_before_submitted_at: Value,
        p_before_id: Value,
    },
    Legacy {
        p_organisation_id: Option<String>,
        p_status: Option<String>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Submit {
    p_organisation_id: String,
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    p_intake_id: String,
    p_expected_version: i32,
    p_action: String,
    p_reason: String,
    p_request_id: String,
}

mod dao;

// Batch the two distinct sources for a page. An approved receipt is immutable.
// Never substitute current prices when the original agreement record is missing.
async fn assemble(db: &mut PgConnection, rows: &[PgRow]) -> Result<Vec<Value>> {
    let mut pending = Vec::new();
    let mut approved = Vec::new();
    let mut items = Vec::with_capacity(rows.len());
    let mut positions = std::collections::HashMap::with_capacity(rows.len());
    for r in rows {
        let key = r.try_get::<&str, _>("id")?;
        if positions.insert(key, items.len()).is_some() {
            return Err(INVALID);
        }
        let state = r.try_get::<&str, _>("status")?;
        match state {
            "pending" => pending.push(key.to_owned()),
            "approved" => approved.push(key.to_owned()),
            "rejected" => (),
            _ => return Err(INVALID),
        }
        let mut item = json!({"id":key,"status":state,"version":r.try_get::<i32,_>("version")?,"agreements":[],
            "submitted_at":instant(r.try_get("submitted_at")?)?,
            "reviewed_at":r.try_get::<Option<&str>,_>("reviewed_at")?.map(instant).transpose()?});
        for name in [
            "organisation_id",
            "organisation_name",
            "number",
            "issued_on",
            "due_on",
            "currency",
            "total_amount",
            "accepted_amount",
            "difference_reason",
            "review_reason",
            "document_id",
            "document_version_id",
            "pdf_name",
            "invoice_id",
        ] {
            item[name] = json!(r.try_get::<Option<&str>, _>(name)?);
        }
        items.push(item);
    }
    if !pending.is_empty() {
        let refs = dao::pending(db, &pending).await?;
        for r in refs {
            let pos = *positions
                .get(r.try_get::<&str, _>("intake_id")?)
                .ok_or(INVALID)?;
            items[pos]["agreements"].as_array_mut().ok_or(INVALID)?.push(json!({
                "claim_id":r.try_get::<&str,_>("claim_id")?,"job_id":r.try_get::<&str,_>("job_id")?,
                "title":r.try_get::<&str,_>("title")?,"accepted_charge":r.try_get::<&str,_>("accepted_charge")?}));
        }
    }
    if !approved.is_empty() {
        let refs = dao::approved(db, &approved).await?;
        if refs.len() != approved.len() {
            return Err(INVALID);
        }
        for (key, raw) in refs {
            let pos = positions.remove(key.as_str()).ok_or(INVALID)?;
            let Value::Array(mut entries) = parse(&raw)? else {
                return Err(INVALID);
            };
            for r in &mut entries {
                r.as_object_mut().ok_or(INVALID)?.remove("accepted_at");
            }
            entries.sort_by(|a, b| a["claim_id"].as_str().cmp(&b["claim_id"].as_str()));
            items[pos]["agreements"] = Value::Array(entries);
        }
    }
    Ok(items)
}
async fn one(db: &mut PgConnection, key: &str) -> Result<Value> {
    let row = dao::one(db, key).await?.ok_or(DENIED)?;
    assemble(db, &[row]).await?.pop().ok_or(INVALID)
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let (org, status, at, key, legacy) = match p {
        List::Legacy {
            p_organisation_id,
            p_status,
        } => (p_organisation_id, p_status, None, None, true),
        List::Page {
            p_organisation_id,
            p_status,
            p_before_submitted_at,
            p_before_id,
        } => (
            ledger::optional(p_organisation_id)?,
            ledger::optional(p_status)?,
            ledger::optional(p_before_submitted_at)?,
            ledger::optional(p_before_id)?,
            false,
        ),
    };
    let org = org.as_deref().map(id).transpose()?;
    scope(db, org.as_deref(), None, false).await?;
    if !matches!(
        status.as_deref(),
        None | Some("pending" | "approved" | "rejected")
    ) {
        return Err(BAD);
    }
    let limit = if legacy { 100 } else { 25 };
    let cursor = Cursor::new(at, key, limit, 100)?;
    let rows = dao::page(db, status, cursor).await?;
    let items = assemble(db, &rows[..rows.len().min(limit as usize)]).await?;
    if legacy {
        return Ok(Value::Array(items));
    }
    let next = if rows.len() > limit as usize {
        let last = items.last().ok_or(INVALID)?;
        json!({"submitted_at":last["submitted_at"],"id":last["id"]})
    } else {
        Value::Null
    };
    Ok(json!({"items":items,"next_cursor":next}))
}
pub(super) async fn submit(db: &mut PgConnection, p: Submit) -> Result<Value> {
    let org = id(&p.p_organisation_id)?;
    let key = id(&p.p_request_id)?;
    scope(db, Some(&org), None, true).await?;
    require(
        db,
        crate::invoice_repository::row_dao::receivable_membership(),
    )
    .await?;
    let bill = register::Bill::parse(&p.p_payload)?;
    if !crate::invoice_repository::json_budget::fits(&p.p_payload, 16_000) {
        return Err(BAD);
    }
    let hash = digest(&json!({"organisation_id":org,"payload":p.p_payload}));
    crate::invoice_repository::context_dao::Lock::actor("company-invoice-submitter:", "")
        .acquire(&mut *db)
        .await?;
    let previous = dao::prior(db, &key).await?;
    if let Some((id, prior)) = previous {
        if prior != hash {
            return Err(STALE);
        }
        return one(db, &id).await;
    }
    require(db, crate::invoice_repository::row_dao::receivable_company()).await?;
    let group = ledger::group(db, &bill, Some(&org), None, true).await?;
    let (doc, _) = register::proof(db, &bill.version).await?;
    let entry = dao::submit(db, &org, &key, hash, &bill, group.accepted, &doc).await?;
    let count = dao::reserve(db, &entry, &bill.ids).await?;
    if count != bill.ids.len() as u64 {
        return Err(STALE);
    }
    audit(db, "accounting.company_invoice_submitted", &entry).await?;
    one(db, &entry).await
}
pub(super) async fn review(db: &mut PgConnection, p: Review) -> Result<Value> {
    let intake = id(&p.p_intake_id)?;
    let request = id(&p.p_request_id)?;
    scope(db, None, Some(&intake), true).await?;
    let approve = match p.p_action.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return Err(BAD),
    };
    let reason = p.p_reason.trim_matches(' ');
    if p.p_expected_version < 1 || !valid(reason, 0, 1000) {
        return Err(BAD);
    }
    let hash = digest(&json!({"version":p.p_expected_version,"action":p.p_action,"reason":reason}));
    crate::invoice_repository::context_dao::Lock::actor("company-invoice-reviewer:", "")
        .acquire(&mut *db)
        .await?;
    let row = dao::review(db).await?.ok_or(DENIED)?;
    let reviewer: &str = row.try_get("reviewer")?;
    if row.try_get::<Option<&str>, _>("reviewed_by")? == Some(reviewer)
        && row.try_get::<Option<&str>, _>("review_key")? == Some(request.as_str())
    {
        if text(&row, "review_fingerprint")? != hash {
            return Err(STALE);
        }
        return one(db, &intake).await;
    }
    if text(&row, "status")? != "pending"
        || row.try_get::<i32, _>("version")? != p.p_expected_version
    {
        return Err(STALE);
    }
    let next_version = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let total = text(&row, "total_amount")?;
    if (!approve || cents(total)? != cents(text(&row, "accepted_amount")?)?)
        && reason.chars().count() < 5
    {
        return Err(BAD);
    }
    let (status, invoice) = if approve {
        let org = text(&row, "organisation_id")?;
        local_context!(&mut *db, "bill_org" => org).await?;
        crate::invoice_repository::row_dao::receivable_company()
            .optional(&mut *db)
            .await?
            .ok_or(STALE)?;
        let claims = dao::claims(db).await?;
        let payload = json!({"claim_ids":claims,"number":text(&row,"number")?,"issued_on":text(&row,"issued_on")?,"due_on":text(&row,"due_on")?,
 "currency":text(&row,"currency")?,"total_amount":total,"document_version_id":text(&row,"document_version_id")?,"difference_reason":reason});
        let fresh: String = crate::invoice_repository::request_keys::fresh()?;
        if !dao::approving(db).await? {
            return Err(STALE);
        }
        let result = register::register(
            db,
            payload,
            fresh,
            Some((&intake, org, text(&row, "document_id")?)),
        )
        .await?;
        (
            "approved",
            Some(result["id"].as_str().ok_or(INVALID)?.to_owned()),
        )
    } else {
        ("rejected", None)
    };
    let doc = if approve {
        Some(text(&row, "document_id")?)
    } else {
        None
    };
    let version = if approve {
        Some(text(&row, "document_version_id")?)
    } else {
        None
    };
    let reviewed_at = jiff::Timestamp::now().to_string();
    if !dao::finish(
        db,
        dao::Decision {
            status,
            expected: p.p_expected_version,
            next: next_version,
            at: reviewed_at,
            request,
            hash,
            reason: (!reason.is_empty()).then_some(reason),
            invoice,
            document: doc,
            version,
            prior: if approve { "approving" } else { "pending" },
        },
    )
    .await?
    {
        return Err(STALE);
    }
    dao::release(db, &intake).await?;
    audit(db, &format!("accounting.company_invoice_{status}"), &intake).await?;
    one(db, &intake).await
}
