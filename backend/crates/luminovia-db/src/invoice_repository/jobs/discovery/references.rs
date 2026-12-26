use super::*;
use std::collections::HashSet;
mod confirmation {
    //! Generate assignment facts from one snapshot. Finance data is independently
    //! authorized and the hash covers exactly the facts available to this viewer.
    use super::*;
    use sha2::{Digest, Sha256};
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentConfirmationInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Confirmation {
        p_claim_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        p_render_lines: bool,
        p_render_locale: Option<String>,
    }

    fn optional<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
        Ok(row.try_get(name)?)
    }
    fn effective<'a>(row: &'a PgRow, key: &str, prior: &str) -> Result<&'a str> {
        Ok(optional(row, key)?.unwrap_or(row.try_get(prior)?))
    }
    pub(in crate::invoice_repository::jobs) fn accepted_fee(
        row: &PgRow,
        data: &mut Value,
    ) -> Result<()> {
        let fee = amendments::FeeOverride::read(row)?;
        for (field, new) in [
            ("amount", "revised_amount"),
            ("total_amount", "revised_total"),
        ] {
            data[field] =
                money(cents(fee.amount(optional(row, new)?, row.try_get(field)?))?.into())?;
        }
        data["currency"] = json!(effective(row, "revised_currency", "currency")?);
        data["terms"] = json!(effective(row, "revised_terms", "terms")?);
        data["rate_unit"] = json!(fee.unit(effective(row, "revised_unit", "rate_unit")?));
        Ok(())
    }
    fn fees(row: &PgRow, data: &mut Value, amended: bool) -> Result<()> {
        accepted_fee(row, data)?;
        if amended {
            return Ok(());
        }
        let snapshot = optional(row, "training_snapshot")?
            .map(serde_json::from_str::<Value>)
            .transpose()
            .map_err(|_| INVALID)?
            .unwrap_or_default();
        data["paid_teaching_minutes"] = snapshot["paid_teaching_minutes"].clone();
        data["teaching_unit_minutes"] = snapshot["configuration"]["unit_minutes"].clone();
        let mut extras = vec![];
        if let Some(lines) = snapshot["components"].as_array() {
            for item in lines {
                let amount = match &item["lecturer_amount"] {
                    Value::Number(n) => n.to_string(),
                    Value::String(raw) => raw.clone(),
                    Value::Null => continue,
                    _ => return Err(INVALID),
                };
                if !amount.starts_with('-') && cents(&amount)? > 0 {
                    extras.push(json!({"label":item["label"],"kind":item["kind"],"amount":amount}));
                }
            }
        }
        data["additional_compensation"] = Value::Array(extras);
        Ok(())
    }
    pub(in crate::invoice_repository::jobs) async fn confirmation(
        db: &mut PgConnection,
        p: Confirmation,
    ) -> Result<Value> {
        if p.p_render_locale
            .as_deref()
            .is_some_and(|locale| !p.p_render_lines || !matches!(locale, "de" | "en"))
        {
            return Err(crate::invoice_repository::ReadError::BadRequest);
        }
        let key = id(&p.p_claim_id)?;
        let amended = amendments::latest(db, amendments::ScopeFor::Confirmation(&key))
            .await?
            .remove(&key)
            .ok_or(DENIED)?;
        let r = dao::confirmation(db, &key, amended).await?.ok_or(DENIED)?;
        let mode = effective(&r, "accepted_mode", "delivery_type")?;
        let place = if matches!(mode, "onsite" | "hybrid") {
            optional(&r, "revised")?
                .or(optional(&r, "location")?)
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let mut sessions = vec![];
        let mut micros = 0i128;
        for (start, end, release) in dao::confirmation_times(db, &key).await? {
            let a = stamp(&start)?;
            let b = stamp(&end)?;
            let released = release.as_deref().map(instant).transpose()?;
            if released.is_none() {
                micros += i128::from(b.as_microsecond()) - i128::from(a.as_microsecond())
            }
            sessions.push(json!({"starts_at":utc(a),"ends_at":utc(b),"released_at":released}));
        }
        let minutes = if micros % 60_000_000 == 0 {
            json!(micros / 60_000_000)
        } else {
            json!(micros as f64 / 60_000_000.0)
        };
        let mut data = json!({"type":"assignment_confirmation","claim_id":key,"status":r.try_get::<&str,_>("status")?,
 "accepted_at":instant(r.try_get("created_at")?)?,"confirmed_at":instant(effective(&r,"amended","created_at")?)?,
 "assignment_version":amended.unwrap_or(0).checked_add(1).ok_or(INVALID)?,"lecturer_name":r.try_get::<&str,_>("display_name")?,
 "title":effective(&r,"accepted_title","title")?,"customer_name":optional(&r,"customer_name")?.unwrap_or_default(),
 "time_zone":effective(&r,"accepted_zone","time_zone")?,"delivery_type":mode,"physical_location":place,
 "instructions":Some(effective(&r,"accepted_scope","description")?).filter(|t|!t.is_empty()),"contract_version":r.try_get::<Option<i32>,_>("contract_version")?,
 "terms_version":r.try_get::<i32,_>("terms_version")?,"planned_minutes":minutes,"sessions":sessions,
 "amount":null,"total_amount":null,"currency":null,"rate_unit":null,"terms":null,
 "paid_teaching_minutes":null,"teaching_unit_minutes":null,"additional_compensation":null});
        if r.try_get::<bool, _>("fee_visible")? {
            fees(&r, &mut data, amended.is_some())?;
        }
        let hash =
            luminovia_domain::hex::encode_lower(&Sha256::digest(canonical(&data).as_bytes()));
        let lines = p.p_render_lines.then(|| {
            luminovia_domain::document_lines::assignment(&data, &hash, p.p_render_locale.as_deref())
        });
        let mut result = json!({"hash":hash});
        result["data"] = data;
        if let Some(lines) = lines {
            result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
        }
        Ok(result)
    }
}
pub(crate) use confirmation::Confirmation;
pub(in crate::invoice_repository::jobs) use confirmation::{accepted_fee, confirmation};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentJobTitlesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Titles {
    p_job_ids: Vec<String>,
}
pub(in crate::invoice_repository::jobs) async fn titles(
    db: &mut PgConnection,
    p: Titles,
) -> Result<Value> {
    if p.p_job_ids.len() > 1000 {
        return Err(BAD);
    }
    let keys = p
        .p_job_ids
        .iter()
        .map(|k| id(k))
        .collect::<Result<Vec<_>>>()?;
    let rows = dao::titles(db, &keys).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, title)| json!({"id":id,"title":title}))
            .collect(),
    ))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobSourceMetadataInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    p_job_id: String,
    p_source_id: String,
}

// The current job, not a catalog identifier supplied by a caller, establishes
// the link. Return no storage URL or permissions to the download adapter.
pub(in crate::invoice_repository::jobs) async fn source(
    db: &mut PgConnection,
    p: Source,
) -> Result<Value> {
    let row = dao::attachment(db, &id(&p.p_job_id)?, &id(&p.p_source_id)?)
        .await?
        .ok_or(DENIED)?;
    if !(row.manager || row.assigned) || !(row.courses || (row.teacher && !row.client)) {
        return Err(DENIED);
    }
    let digest = row.digest;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(DENIED);
    }
    Ok(json!({
        "file_name":row.name,
        "sha256":digest,
        "max_bytes":10 * 1024 * 1024
    }))
}

pub(in crate::invoice_repository::jobs) async fn block(
    db: &mut PgConnection,
    p: Job,
) -> Result<Value> {
    let (template, block, source) = dao::source(db, &id(&p.p_job_id)?).await?.ok_or(DENIED)?;
    let Some(block) = block else {
        return Ok(Value::Null);
    };
    Ok(json!({"template_id":template.ok_or(INVALID)?,"building_block_id":block,"source_id":source}))
}
pub(in crate::invoice_repository::jobs) async fn offers(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, true).await?;
    let mut out = vec![];
    for (key, mut j) in load(db, None, false, false).await? {
        j.quote(&actor)?;
        let Value::Object(mut object) = j.render(false, Value::Null)? else {
            return Err(INVALID);
        };
        for field in [
            "customer_hidden",
            "delivery_summary",
            "customer_reveal_at",
            "confirmed_count",
            "open_positions",
        ] {
            object.remove(field);
        }
        object.insert(
            "lifecycle_version".into(),
            json!(j.job.try_get::<i32, _>("lifecycle_version")?),
        );
        if j.flag("company_internal")? && j.optional("pricing_mode")? != Some("role_split") {
            for field in ["amount", "total_amount"] {
                object.insert(field.to_owned(), money(cents(j.text(field)?)?.into())?);
            }
        }
        if j.flag("released")? {
            for field in ["course_run_id", "created_by"] {
                object.insert(field.to_owned(), json!(j.optional(field)?));
            }
            for (slot, row) in object
                .get_mut("job_sessions")
                .and_then(Value::as_array_mut)
                .ok_or(INVALID)?
                .iter_mut()
                .zip(&j.slots)
            {
                slot["course_session_id"] =
                    json!(row.try_get::<Option<&str>, _>("course_session_id")?);
            }
        }
        out.push((
            std::cmp::Reverse(stamp(j.text("created_at")?)?),
            key,
            Value::Object(object),
        ));
    }
    out.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(Value::Array(out.into_iter().map(|p| p.2).collect()))
}

pub(in crate::invoice_repository::jobs) async fn recommended(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, true).await?;
    if !actor.row.try_get::<bool, _>("teacher")? {
        return Ok(json!([]));
    }
    use crate::invoice_repository::contracts::Prerequisites;
    let requirements = if actor.row.try_get::<bool, _>("admin")? {
        Prerequisites::Exempt
    } else {
        Prerequisites::current(db).await?
    };
    if requirements == Prerequisites::MissingCv {
        return Ok(json!([]));
    }
    let busy = ranking::occupied(db).await?;
    let mut entries = HashMap::new();
    let open_rows = dao::jobs_filtered(
        db,
        &dao::JobPreFilter {
            key: None,
            active: true,
            exclude_own: true,
            now: Some(actor.now),
            status: None,
            currency: None,
            rate_unit: None,
            cap: dao::RECOMMENDED_HYDRATION_CAP,
        },
    )
    .await?;
    for (key, j) in hydrate_entries(db, open_rows).await? {
        if !j.open(actor.now)? || ranking::conflicts(&busy, &j.times) {
            continue;
        }
        entries.insert(key, j);
    }
    let matching = dashboard::recommendations(db, &entries, requirements).await?;
    if matching.is_empty() {
        return Ok(json!([]));
    }
    let mut topic_favs = HashSet::new();
    let mut company_favs = HashSet::new();
    for (kind, key) in dao::favourites(db).await? {
        if kind == "topic" {
            topic_favs.insert(key);
        } else {
            company_favs.insert(key);
        }
    }
    let topics: HashSet<_> = dao::credentials(db).await?.into_iter().collect();
    let mut out = vec![];
    let companies: HashMap<_, _> = dao::organisations(db, &matching.iter().collect::<Vec<_>>())
        .await?
        .into_iter()
        .collect();
    for key in matching {
        let j = entries.remove(&key).ok_or(INVALID)?;
        let matches = j.subjects.iter().filter(|s| topics.contains(&s.id)).count();
        let topic = j.subjects.iter().any(|s| topic_favs.contains(&s.id));
        let customer = companies
            .get(&key)
            .is_some_and(|k| company_favs.contains(k));
        let score = matches + 2 * usize::from(topic) + 2 * usize::from(customer);
        let first = j.times[0].0;
        let item = json!({"id":key,"title":j.text("title")?,"customer":j.optional("customer_name")?.unwrap_or_default(),"starts_at":utc(first),"time_zone":j.text("time_zone")?,
 "topic_matches":matches,"favourite_topic":topic,"favourite_customer":customer});
        out.push((std::cmp::Reverse(score), first, key, item));
    }
    out.sort_unstable_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    Ok(Value::Array(
        out.into_iter().take(20).map(|p| p.3).collect(),
    ))
}
