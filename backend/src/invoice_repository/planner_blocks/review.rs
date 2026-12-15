use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offers {
    p_job_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    p_job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_job_id: String,
    p_expected_version: i32,
    p_action: String,
    p_details: Value,
}
#[derive(Default)]
struct Slots {
    count: usize,
    items: Vec<Value>,
    micros: i128,
    first: Option<Timestamp>,
    last: Option<Timestamp>,
}
impl Slots {
    fn add(&mut self, starts: &str, ends: &str, detail: bool) -> Result<()> {
        let a = stamp(starts)?;
        let b = stamp(ends)?;
        self.first = Some(self.first.map_or(a, |t| t.min(a)));
        self.last = Some(self.last.map_or(b, |t| t.max(b)));
        self.micros += i128::from(b.as_microsecond()) - i128::from(a.as_microsecond());
        self.count += 1;
        if detail {
            self.items
                .push(json!({"starts_at":utc(a),"ends_at":utc(b)}));
        }
        Ok(())
    }
    fn minutes(&self) -> Value {
        if self.micros % 60_000_000 == 0 {
            json!(self.micros / 60_000_000)
        } else {
            json!(self.micros as f64 / 60_000_000.0)
        }
    }
}
async fn sessions(
    db: &mut PgConnection,
    keys: &[String],
    detail: bool,
) -> Result<HashMap<String, Slots>> {
    let mut result = HashMap::<String, Slots>::new();
    if keys.is_empty() {
        return Ok(result);
    }
    // Summaries only need the time bounds and duration. Keep the chronological
    // order for details, where the actual sessions are returned to the caller.
    let query = if detail {
        "select job_id::text,starts_at::text,ends_at::text from private.block_slots s
         where job_id=any($1::text[]::uuid[]) order by s.starts_at,s.id limit $2"
    } else {
        "select job_id::text,starts_at::text,ends_at::text from private.block_slots s
         where job_id=any($1::text[]::uuid[]) limit $2"
    };
    let mut times = sqlx::query(query)
        .bind(keys)
        .bind(super::super::MAX_PAYMENTS as i64 + 1)
        .fetch(db);
    let mut seen = 0;
    while let Some(row) = std::future::poll_fn(|cx| times.as_mut().poll_next(cx)).await {
        let row = row?;
        seen += 1;
        if seen > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        result
            .entry(row.try_get(0)?)
            .or_default()
            .add(row.try_get(1)?, row.try_get(2)?, detail)?;
    }
    Ok(result)
}
// Only serialize fields shared by public offers and staff listings. A new
// column on an underlying view must never silently appear in an offer.
fn summary(row: &PgRow, staff_list: bool) -> Result<Value> {
    let code = row.try_get::<Option<&str>, _>("code")?;
    // An explicitly empty staff review clears the source code. Only a
    // missing review permits the staff list to fall back to the original.
    let code = if !staff_list {
        code.filter(|s| !s.is_empty())
    } else {
        code
    };
    Ok(json!({
        "job_id": row.try_get::<&str,_>("job_id")?,
        "code": code,
        "department": row.try_get::<Option<&str>,_>("department")?,
        "status": row.try_get::<&str,_>("status")?,
        "provisional": row.try_get::<bool,_>("provisional")?,
    }))
}
async fn list(db: &mut PgConnection, rows: Vec<PgRow>, staff: bool) -> Result<Value> {
    let keys = rows
        .iter()
        .map(|r| r.try_get::<String, _>("job_id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut times = sessions(db, &keys, false).await?;
    let mut items = Vec::with_capacity(rows.len());
    for (r, key) in rows.iter().zip(keys) {
        let slots = times.remove(&key).unwrap_or_default();
        let mut item = summary(r, staff)?;
        if staff {
            item["external_id"] = json!(r.try_get::<&str, _>("external_id")?);
            item["title"] = json!(
                r.try_get::<Option<&str>, _>("reviewed_title")?
                    .unwrap_or(r.try_get("title")?)
            );
            if item["code"].is_null() {
                item["code"] = json!(r.try_get::<Option<&str>, _>("original_code")?);
            }
        }
        item["session_count"] = json!(slots.count);
        item["scheduled_minutes"] = slots.minutes();
        item["starts_at"] = json!(slots.first.map(utc));
        item["ends_at"] = json!(slots.last.map(utc));
        let order = text(&item, if staff { "external_id" } else { "job_id" })?.to_string();
        items.push((slots.first.is_none(), slots.first, order, item));
    }
    items.sort_by(|x, y| (x.0, x.1, &x.2).cmp(&(y.0, y.1, &y.2)));
    Ok(Value::Array(items.into_iter().map(|x| x.3).collect()))
}
pub(super) async fn imports(db: &mut PgConnection, p: Company) -> Result<Value> {
    manager(db).await?;
    let org = id(&p.p_organisation_id)?;
    let data = rows(
        db,
        "select b.job_id::text,b.external_id,b.reviewed->>'title' reviewed_title,j.title,
                b.reviewed->>'code' code,b.source->>'code' original_code,
                b.source->>'department' department,j.status,b.provisional
         from private.block_originals b join private.block_jobs j on j.job_id=b.job_id
         where b.organisation_id=$1::text::uuid limit 50001",
        &org,
    )
    .await?;
    list(db, data, true).await
}
pub(super) async fn offers(db: &mut PgConnection, p: Offers) -> Result<Value> {
    actor(db).await?;
    if p.p_job_ids.len() > 100 {
        return Err(BAD);
    }
    let keys = p
        .p_job_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    let data = sqlx::query(
        "select x.job_id::text,x.code,x.department,x.status,x.provisional
         from private.block_offers x where x.job_id=any($1::text[]::uuid[])",
    )
    .bind(keys)
    .fetch_all(&mut *db)
    .await?;
    list(db, data, false).await
}

const WARNING: &str = "Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich";
fn ready(reviewed: &Value, provisional: bool, first: Option<Timestamp>, now: Timestamp) -> bool {
    let field = |k: &str| reviewed[k].as_str().unwrap_or_default().trim_matches(' ');
    !field("title").is_empty()
        && !field("description").is_empty()
        && (!provisional
            || field("title").contains(WARNING) && field("description").contains(WARNING))
        && !field("terms").is_empty()
        && reviewed["lecturer_fee_cents"]
            .as_u64()
            .is_some_and(|x| x > 0)
        && matches!(field("delivery_type"), "online" | "onsite")
        && (!field("code").is_empty() || reviewed["code_reviewed_unknown"] == true)
        && first.is_some_and(|t| t > now)
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    detail(db, &id(&p.p_job_id)?).await
}
pub(super) async fn detail(db: &mut PgConnection, key: &str) -> Result<Value> {
    let (_, manager, _) = actor(db).await?;
    target(db, key).await?;
    let entry = sqlx::query(
        "select j.job_id::text,j.version,j.status,j.title,j.code,j.department,j.description,
                j.terms,j.provisional,j.total_amount::text,j.currency,j.rate_unit,j.response,
                j.delivery_type,j.location
         from private.block_jobs j where job_id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?;
    let Some(row) = entry else {
        return Ok(Value::Null);
    };
    let mut value = summary(&row, false)?;
    for name in [
        "title",
        "description",
        "terms",
        "currency",
        "rate_unit",
        "delivery_type",
        "location",
    ] {
        value[name] = json!(row.try_get::<Option<&str>, _>(name)?);
    }
    value["version"] = json!(row.try_get::<i32, _>("version")?);
    value["response"] = json!(
        row.try_get::<Option<&str>, _>("response")?
            .unwrap_or("none")
    );
    let mut times = sessions(db, &[key.to_owned()], true).await?;
    let slots = times.remove(key).unwrap_or_default();
    value["scheduled_minutes"] = slots.minutes();
    value["sessions"] = Value::Array(slots.items);
    value["eligibility"] = json!(assignment::eligibility(db, key).await?);
    value["management"] = json!(manager);
    value["contact"] = json!("Luminovia Management");
    value["course_assistance"] = Value::Null;
    if manager {
        let b=sqlx::query("select external_id,source_version,module_key,source::text,reviewed::text from private.block_originals where job_id=$1::text::uuid").bind(key).fetch_one(&mut *db).await?;
        let source = decode(b.try_get(3)?)?;
        let reviewed = decode(b.try_get(4)?)?;
        for field in ["external_id", "source_version", "module_key"] {
            value[field] = json!(b.try_get::<&str, _>(field)?)
        }
        for field in [
            "document_status",
            "provisional_code",
            "customer_fee_cents",
            "target_margin_cents",
            "lecturer_budget_cents",
            "standard_fee_cents",
        ] {
            value[field] = source[field].clone()
        }
        for field in ["terms", "location", "delivery_type", "lecturer_fee_cents"] {
            value[field] = reviewed[field].clone()
        }
        if !reviewed["title"].is_null() {
            value["title"] = reviewed["title"].clone()
        }
        value["code"] = if reviewed["code"].is_null() {
            source["code"].clone()
        } else {
            reviewed["code"].clone()
        };
        value["description"] = json!(
            reviewed["description"]
                .as_str()
                .or_else(|| source["description"].as_str())
                .unwrap_or_default()
        );
        value["code_reviewed_unknown"] = json!(reviewed["code_reviewed_unknown"] == true);
        value["review_flags"] = json!(array(&source, "review_flags")?);
        value["source_notes"] = source
            .get("source_notes")
            .cloned()
            .unwrap_or_else(|| json!({}));
        value["publication_ready"] = json!(ready(
            &reviewed,
            value["provisional"] == true,
            slots.first,
            Timestamp::now()
        ));
        value["documents"] = Value::Array(documents::files(db, key, Some(&source)).await?);
        let mut responses = Vec::new();
        for row in rows(db,"select lecturer_id::text,name,response from private.block_answers where job_id=$1::text::uuid order by changed_at,lecturer_id limit 50001",key).await?{
 responses.push(json!({"lecturer_id":row.try_get::<&str,_>(0)?,"name":row.try_get::<&str,_>(1)?,"response":row.try_get::<&str,_>(2)?}));
 }
        value["responses"] = Value::Array(responses);
    } else {
        let docs = documents::files(db, key, None).await?;
        value["document_status"] = json!(if docs.is_empty() {
            "unavailable"
        } else {
            "released"
        });
        value["documents"] = Value::Array(docs);
        value["lecturer_fee_cents"] = json!(cents(row.try_get("total_amount")?)?);
    }
    Ok(value)
}
fn apply(
    details: &Value,
    draft: bool,
    reason: &str,
    reviewed: &mut Value,
    provisional: &mut bool,
) -> Result<()> {
    for (name, input) in details.as_object().ok_or(BAD)? {
        let k = name.as_str();
        if matches!(k, "reason" | "document_links") {
            continue;
        }
        if !draft {
            return Err(BAD);
        }
        match k {
            "title" | "code" | "description" | "terms" | "location" => {
                let max = match k {
                    "title" => 200,
                    "code" => 80,
                    "location" => 500,
                    _ => 12000,
                };
                let s = input.as_str().ok_or(BAD)?;
                if s.chars().count() > max
                    || matches!(k, "title" | "description" | "terms")
                        && s.trim_matches(' ').is_empty()
                {
                    return Err(BAD);
                }
                reviewed[k] = json!(s.trim_matches(' '));
            }
            "lecturer_fee_cents" if matches!(input.as_u64(), Some(1..=999_999_999_999)) => {
                reviewed[k] = input.clone()
            }
            "delivery_type" if matches!(input.as_str(), Some("online" | "onsite")) => {
                reviewed[k] = input.clone()
            }
            "code_reviewed_unknown" if input.is_boolean() => reviewed[k] = input.clone(),
            "clear_provisional" => {
                if input.as_bool().ok_or(BAD)? {
                    if reason.chars().count() < 5 {
                        return Err(BAD);
                    }
                    *provisional = false;
                }
            }
            _ => return Err(BAD),
        }
    }
    Ok(())
}
async fn lifecycle(db: &mut PgConnection, key: &str, action: &str, values: Value) -> Result<()> {
    let version: i32 = sqlx::query_scalar(
        "select lifecycle_version from private.block_edit_jobs where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_one(&mut *db)
    .await?;
    let request = crate::invoice_repository::request_keys::fresh()?;
    jobs::block_lifecycle(db,json!({"p_job_id":key,"p_expected_version":version,"p_action":action,"p_request_id":request,"p_payload":values})).await?;
    Ok(())
}
async fn publish(db: &mut PgConnection, key: &str, data: &Value, provisional: bool) -> Result<()> {
    let starts:Option<String>=sqlx::query_scalar(
        "select starts_at::text from private.block_slots s where job_id=$1::text::uuid order by s.starts_at limit 1"
    ).bind(key).fetch_optional(&mut *db).await?;
    if !ready(
        data,
        provisional,
        starts.as_deref().map(stamp).transpose()?,
        Timestamp::now(),
    ) {
        return Err(BAD);
    }
    let fee_cents =
        i64::try_from(data["lecturer_fee_cents"].as_u64().ok_or(BAD)?).map_err(|_| BAD)?;
    let fee = fixed(i128::from(fee_cents))?;
    let (version,terms,amount,total):(i32,String,String,String)=sqlx::query_as("select terms_version,terms,amount::text,total_amount::text from private.block_edit_jobs where id=$1::text::uuid for update").bind(key).fetch_one(&mut *db).await?;
    let next = if terms != text(data, "terms")?
        || cents(&amount)? != fee_cents
        || cents(&total)? != fee_cents
    {
        version.checked_add(1).ok_or(STALE)?
    } else {
        version
    };
    sqlx::query("update private.block_edit_imports set authorized_publication=true where job_id=$1::text::uuid").bind(key).execute(&mut *db).await?;
    let (title, description, kind, venue): (String, String, String, Option<String>) =
        sqlx::query_as(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_BLOCK_EDIT_JOBS,
        )
        .bind(key)
        .bind(text(data, "title")?)
        .bind(text(data, "description")?)
        .bind(text(data, "terms")?)
        .bind(fee)
        .bind(text(data, "delivery_type")?)
        .bind(data["location"].as_str())
        .bind(next)
        .bind(
            crate::invoice_repository::single_capacity::Source::Training
                .capacity(db, key)
                .await?,
        )
        .fetch_one(&mut *db)
        .await?;
    use crate::invoice_repository::schedule_webhooks as webhooks;
    let existing: Option<(String, String)> =
        sqlx::query_as("select id::text,title from private.block_edit_templates for update")
            .fetch_optional(&mut *db)
            .await?;
    let renamed = existing
        .filter(|(_, prior)| prior != &title)
        .map(|(key, _)| key);
    if renamed.is_some() {
        webhooks::arm(db, webhooks::Write::Template).await?;
    }
    let saved = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_BLOCK_EDIT_TEMPLATES,
    )
    .bind(title)
    .bind(description)
    .execute(&mut *db)
    .await?;
    if let Some(template) = renamed {
        webhooks::finish_one(
            db,
            &template,
            (saved.rows_affected() == 1).then_some(webhooks::Notice::TemplateTitle),
        )
        .await?;
    }
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_BLOCK_EDIT_RUNS)
        .bind(kind)
        .bind(venue)
        .execute(&mut *db)
        .await?;
    lifecycle(db, key, "published", json!({})).await
}
pub(super) async fn edit(db: &mut PgConnection, p: Edit) -> Result<Value> {
    manager(db).await?;
    let key = id(&p.p_job_id)?;
    target(db, &key).await?;
    let action = p.p_action.as_str();
    let details = &p.p_details;
    let reason = details["reason"]
        .as_str()
        .unwrap_or_default()
        .trim_matches(' ');
    if !matches!(action, "review" | "withdraw" | "publish")
        || !details.is_object()
        || canonical(details).len() > 40000
        || reason.chars().count() > 1000
    {
        return Err(BAD);
    }
    let status: String = sqlx::query_scalar(
        "select status from private.block_edit_jobs where id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let (version,raw,mut provisional,source):(i32,String,bool,String)=sqlx::query_as("select version,reviewed::text,provisional,source::text from private.block_edit_imports where job_id=$1::text::uuid for update").bind(&key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let next_version = version.checked_add(1).ok_or(STALE)?;
    let mut reviewed = decode(&raw)?;
    if action == "withdraw" {
        if status != "published"
            || reason.chars().count() < 5
            || details.as_object().ok_or(BAD)?.len() != 1
        {
            return Err(BAD);
        }
        lifecycle(db, &key, "draft", json!({"reason":reason})).await?;
    } else {
        apply(
            details,
            status == "draft",
            reason,
            &mut reviewed,
            &mut provisional,
        )?;
        if let Some(links) = details.get("document_links") {
            documents::attach(db, &key, &decode(&source)?, links).await?
        }
        sqlx::query("update private.block_edit_imports set reviewed=$2::text::jsonb,provisional=$3 where job_id=$1::text::uuid").bind(&key).bind(reviewed.to_string()).bind(provisional).execute(&mut *db).await?;
        if action == "publish" {
            if status != "draft" {
                return Err(BAD);
            }
            publish(db, &key, &reviewed, provisional).await?;
        }
    }
    let updated = sqlx::query(
        "update private.block_edit_imports set version=$2 where job_id=$1::text::uuid and version=$3",
    )
    .bind(&key)
    .bind(next_version)
    .bind(version)
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(db,&key,action,json!({"previous_version":version,"reason":reason,"lecturer_fee_cents":reviewed["lecturer_fee_cents"],"provisional":provisional})).await?;
    detail(db, &key).await
}
