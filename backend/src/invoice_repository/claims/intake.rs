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

async fn agreements(db: &mut PgConnection, item: &mut Value) -> Result<()> {
    let key = item["id"].as_str().ok_or(INVALID)?;
    let rows = match item["status"].as_str() {
        Some("pending") => {
            let rows=sqlx::query_scalar::<_,String>("select row_to_json(x)::text from (select claim_id,job_id,title,accepted_charge from private.receivable_pending where intake_id=$1::text::uuid order by claim_id) x").bind(key).fetch_all(db).await?;
            rows.iter().map(|s| parse(s)).collect::<Result<Vec<_>>>()?
        }
        Some("approved") => {
            let raw:String=sqlx::query_scalar("select claim_references::text from private.receivable_approved where id=$1::text::uuid").bind(key).fetch_one(db).await?;
            let Value::Array(mut rows) = parse(&raw)? else {
                return Err(INVALID);
            };
            for r in &mut rows {
                r.as_object_mut().ok_or(INVALID)?.remove("accepted_at");
            }
            rows.sort_by(|a, b| a["claim_id"].as_str().cmp(&b["claim_id"].as_str()));
            rows
        }
        Some("rejected") => vec![],
        _ => return Err(INVALID),
    };
    item["agreements"] = Value::Array(rows);
    Ok(())
}
async fn one(db: &mut PgConnection, key: &str) -> Result<Value> {
    let raw: String = sqlx::query_scalar(
        "select row_to_json(i)::text from private.receivable_intakes i where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut item = parse(&raw)?;
    agreements(db, &mut item).await?;
    Ok(item)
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
    let rows=sqlx::query_scalar::<_,String>("select row_to_json(i)::text from private.receivable_intakes i
 where ($1::text is null or status=$1) and ($2::text is null or (submitted_at,id)<($2::text::timestamptz,$3::text::uuid))
 order by submitted_at desc,id desc limit $4").bind(status).bind(cursor.at).bind(cursor.key).bind(limit+1).fetch_all(&mut *db).await?;
    let mut items = vec![];
    for row in rows.iter().take(limit as usize) {
        let mut item = parse(row)?;
        agreements(db, &mut item).await?;
        items.push(item)
    }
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
        "select organisation_id from private.receivable_membership for share",
    )
    .await?;
    let bill = register::Bill::parse(&p.p_payload)?;
    let size: i32 = sqlx::query_scalar("select pg_column_size($1::text::jsonb)")
        .bind(p.p_payload.to_string())
        .fetch_one(&mut *db)
        .await?;
    if size > 16000 {
        return Err(BAD);
    }
    let hash = digest(&json!({"organisation_id":org,"payload":p.p_payload}));
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('company-invoice-submitter:'||auth.uid()::text,0))").execute(&mut *db).await?;
    let previous:Option<(String,String)>=sqlx::query_as("select id::text,submission_fingerprint from private.receivable_submissions where submission_key=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?;
    if let Some((id, prior)) = previous {
        if prior != hash {
            return Err(STALE);
        }
        return one(db, &id).await;
    }
    require(db, "select id from private.receivable_company for share").await?;
    let group = ledger::group(db, &bill, Some(&org), None, true).await?;
    let (doc, _) = register::proof(db, &bill.version).await?;
    let entry:String=sqlx::query_scalar("insert into private.receivable_submissions(organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,document_id,document_version_id)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,$4,$5::text::date,$6::text::date,$7,$8::text::numeric,$9::text::numeric,$10,$11::text::uuid,$12::text::uuid) returning id::text")
 .bind(org).bind(key).bind(hash).bind(bill.number).bind(bill.issued).bind(bill.due).bind(bill.currency).bind(decimal(bill.total)).bind(decimal(group.accepted)).bind(bill.reason).bind(doc).bind(bill.version).fetch_one(&mut *db).await?;
    let count=sqlx::query("insert into private.receivable_reserve(claim_id,intake_id) select x,$1::text::uuid from unnest($2::text[]::uuid[]) x")
 .bind(&entry).bind(&bill.ids).execute(&mut *db).await?.rows_affected();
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
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('company-invoice-reviewer:'||auth.uid()::text,0))").execute(&mut *db).await?;
    let row=sqlx::query("select status,version,organisation_id::text,number,issued_on::text,due_on::text,currency,total_amount::text,accepted_amount::text,document_id::text,document_version_id::text,
 coalesce(reviewed_by=auth.uid() and review_key=$1::text::uuid,false) replay,review_fingerprint from private.receivable_review for update")
 .bind(&request).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if row.try_get::<bool, _>("replay")? {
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
        sqlx::query("select set_config('luminovia.bill_org',$1,true)")
            .bind(org)
            .execute(&mut *db)
            .await?;
        sqlx::query("select id from private.receivable_company for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(STALE)?;
        let claims: Vec<String> = sqlx::query_scalar(
            "select claim_id::text from private.receivable_release order by claim_id",
        )
        .fetch_all(&mut *db)
        .await?;
        let payload = json!({"claim_ids":claims,"number":text(&row,"number")?,"issued_on":text(&row,"issued_on")?,"due_on":text(&row,"due_on")?,
 "currency":text(&row,"currency")?,"total_amount":total,"document_version_id":text(&row,"document_version_id")?,"difference_reason":reason});
        let fresh: String = crate::invoice_repository::request_keys::fresh()?;
        if sqlx::query(
            "update private.receivable_review set status='approving' where status='pending'",
        )
        .execute(&mut *db)
        .await?
        .rows_affected()
            != 1
        {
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
    let changed = sqlx::query(
        "update private.receivable_review set status=$1,version=$9,reviewed_at=clock_timestamp(),
         reviewed_by=auth.uid(),review_key=$2::text::uuid,review_fingerprint=$3,review_reason=$4,
         invoice_id=$5::text::uuid,document_id=$6::text::uuid,document_version_id=$7::text::uuid
         where version=$8 and status=$10",
    )
    .bind(status)
    .bind(request)
    .bind(hash)
    .bind((!reason.is_empty()).then_some(reason))
    .bind(invoice)
    .bind(doc)
    .bind(version)
    .bind(p.p_expected_version)
    .bind(next_version)
    .bind(if approve { "approving" } else { "pending" })
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    sqlx::query("delete from private.receivable_release where intake_id=$1::text::uuid")
        .bind(&intake)
        .execute(&mut *db)
        .await?;
    audit(db, &format!("accounting.company_invoice_{status}"), &intake).await?;
    one(db, &intake).await
}
