use super::*;
use crate::invoice_repository::jobs::activity_dao as writes;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateJobInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Plain {
    p_payload: Value,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_request_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateCapacityJobInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Capacity {
    p_payload: Value,
    p_capacity: i32,
    p_request_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_organisation_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue", optional))]
    p_platform_percent: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateCommissionJobInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Commission {
    p_payload: Value,
    p_client_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_organisation_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue", optional))]
    p_platform_percent: Value,
}

pub(in crate::invoice_repository::jobs) async fn plain(
    db: &mut PgConnection,
    p: Plain,
) -> Result<Value> {
    let access = Access::load(db).await?;
    if !p.p_payload.is_object() {
        return Err(BAD);
    }
    let org = p
        .p_payload
        .get("organisation_id")
        .map(|v| id(v.as_str().ok_or(BAD)?))
        .transpose()?;
    if let Some(raw) = p.p_request_id.as_deref() {
        let req = id(raw)?;
        let receipt = json!({"action":"create_job","payload":p.p_payload,"organisation_id":org});
        crate::invoice_repository::context_dao::Lock::actor("job-request:", &req)
            .acquire(&mut *db)
            .await?;
        if let Some((previous, job)) =
            crate::invoice_repository::projection_dao::market_write_actions_for_request_id(&req)
                .record_optional::<(String, String)>(&mut *db)
                .await?
        {
            if serde_json::from_str::<Value>(&previous).map_err(|_| INVALID)? != receipt {
                return Err(STALE);
            }
            return Ok(json!(job));
        }
        let result = create(db, &access, p.p_payload, org, None, Value::Null, false).await?;
        let job = result.as_str().ok_or(INVALID)?;
        crate::invoice_repository::insert_dao::market_write_actions(
            &mut *db,
            &req,
            &receipt.to_string(),
            job,
        )
        .await?;
        return Ok(result);
    }
    create(db, &access, p.p_payload, org, None, Value::Null, false).await
}
pub(in crate::invoice_repository::jobs) async fn commission(
    db: &mut PgConnection,
    p: Commission,
) -> Result<Value> {
    let access = Access::load(db).await?;
    let client = id(&p.p_client_id)?;
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    create(
        db,
        &access,
        p.p_payload,
        org,
        Some(client),
        p.p_platform_percent,
        false,
    )
    .await
}
pub(in crate::invoice_repository::jobs) async fn capacity(
    db: &mut PgConnection,
    p: Capacity,
) -> Result<Value> {
    let access = Access::load(db).await?;
    if p.p_capacity != 1 || !p.p_payload.is_object() {
        return Err(BAD);
    }
    let req = id(&p.p_request_id)?;
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    let receipt = json!({"action":"create_capacity_job","payload":p.p_payload,"capacity":1,"organisation_id":org,"platform_percent":p.p_platform_percent});
    crate::invoice_repository::context_dao::Lock::actor("job-request:", &req)
        .acquire(&mut *db)
        .await?;
    if let Some((previous, job)) =
        crate::invoice_repository::projection_dao::market_write_actions_for_request_id(&req)
            .record_optional::<(String, String)>(&mut *db)
            .await?
    {
        if serde_json::from_str::<Value>(&previous).map_err(|_| INVALID)? != receipt {
            return Err(STALE);
        }
        return Ok(json!(job));
    }
    let paid = ["gross_amount", "gross_total_amount", DAILY, FIXED]
        .iter()
        .any(|k| p.p_payload.get(*k).is_some());
    if !paid && !p.p_platform_percent.is_null() {
        return Err(DENIED);
    }
    let result = create(
        db,
        &access,
        p.p_payload,
        org,
        paid.then(|| req.clone()),
        p.p_platform_percent,
        true,
    )
    .await?;
    let job = result.as_str().ok_or(INVALID)?;
    crate::invoice_repository::insert_dao::market_write_actions(
        &mut *db,
        &req,
        &receipt.to_string(),
        job,
    )
    .await?;
    audit(
        db,
        job,
        "job.capacity_created",
        json!({"positions":1,"basis":"per_position"}),
    )
    .await?;
    Ok(result)
}

async fn create(
    db: &mut PgConnection,
    access: &Access,
    mut p: Value,
    org: Option<String>,
    client: Option<String>,
    mut percent: Value,
    per_position: bool,
) -> Result<Value> {
    fields(
        &p,
        &[
            "organisation_id",
            "title",
            "description",
            "customer_name",
            "delivery_type",
            "location",
            "time_zone",
            "terms",
            "requires_contract",
            "status",
            "claim_deadline",
            "sessions",
            "topic_ids",
            "own_lecturers_only",
            "currency",
            "rate_unit",
            "gross_amount",
            "gross_total_amount",
            "amount",
            "total_amount",
            DAILY,
            FIXED,
        ],
    )?;
    let internal = boolean(&p, "own_lecturers_only", false)?;
    let options = json!({"payload":p,"organisation_id":org,"platform_percent":percent});
    let model = if let Some(req) = &client {
        if !access.allowed(&p, &percent) {
            return Err(DENIED);
        }
        if p.get("amount").is_some() || p.get("total_amount").is_some() {
            return Err(BAD);
        }
        client_lock(db).await?;
        if let Some((prior, job)) =
            crate::invoice_repository::projection_dao::create_job_requests_for_client_id(req)
                .record_optional::<(Option<String>, Option<String>)>(&mut *db)
                .await?
        {
            if serde_json::from_str::<Value>(&prior.ok_or(STALE)?).map_err(|_| INVALID)? != options
            {
                return Err(STALE);
            }
            return Ok(json!(job.ok_or(STALE)?));
        }
        if crate::invoice_repository::row_dao::create_job_links(req)
            .optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(STALE);
        }
        if internal {
            if p.get(DAILY).is_some() || p.get(FIXED).is_some() {
                return Err(BAD);
            }
            for k in [
                "amount",
                "total_amount",
                "gross_amount",
                "gross_total_amount",
            ] {
                p[k] = json!(0);
            }
            percent = Value::Null;
            p["currency"] = json!("EUR");
            p["rate_unit"] = json!("fixed_total");
            p["requires_contract"] = json!(false);
            Model::Internal
        } else {
            Model::Gross
        }
    } else {
        if internal || p.get("gross_amount").is_some() || p.get("gross_total_amount").is_some() {
            return Err(BAD);
        }
        Model::Net
    };
    let zone = string(&p, "time_zone", "Europe/Berlin", 128)?.to_owned();
    crate::invoice_repository::period::arm_zone(db, &zone).await?;
    let location = string(&p, "location", "", 500)?.to_owned();
    let (org, name) = if let Some(org) = org {
        let name: String =
            crate::invoice_repository::projection_dao::create_job_companies_for_id_locked(&org)
                .scalar_optional(&mut *db)
                .await?
                .ok_or(BAD)?;
        (org, name)
    } else {
        let name = string(&p, "customer_name", "", 200)?.trim();
        if name.is_empty() {
            return Err(BAD);
        }
        let org = writes::company(name, &zone).save(db).await?;
        (org, name.to_owned())
    };
    if internal
        && crate::invoice_repository::projection_dao::create_job_roster_for_organisation_id(&org)
            .row_optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(BAD);
    }
    let mut facts = p.clone();
    facts["customer_name"] = json!(name);
    facts["organisation_id"] = json!(org);
    facts["time_zone"] = json!(zone);
    facts["location"] = json!(location);
    let plan = Plan::new(facts, p, percent, model, false)?;
    let run = save_course(db, &plan, &org, client.is_some(), internal).await?;
    let key = plan.save(db, &run, per_position, None).await?;
    if let Some(client) = client {
        plan.receipt(db, access, &client, &key, options, false)
            .await?
    } else {
        audit(db, &key, &format!("job.created.{}", plan.status), json!({})).await?
    }
    Ok(json!(key))
}

async fn save_course(
    db: &mut PgConnection,
    plan: &Plan,
    org: &str,
    company: bool,
    own: bool,
) -> Result<String> {
    let template = writes::template(
        plan.source["title"].as_str().ok_or(BAD)?,
        plan.source["description"].as_str().ok_or(BAD)?,
        company.then_some(org),
    )
    .save(db)
    .await?;
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    crate::invoice_repository::taxonomy::arm(
        db,
        crate::invoice_repository::JobCommand::Run.signature(),
    )
    .await?;
    let run = crate::invoice_repository::jobs::author_dao::run(
        &template,
        org,
        [
            plan.source["time_zone"].as_str().ok_or(BAD)?,
            plan.source["delivery_type"].as_str().ok_or(BAD)?,
            plan.source["location"].as_str().ok_or(BAD)?,
        ],
        company && plan.status == "published",
        own,
        origin,
    )
    .save(db)
    .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&run]).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    crate::invoice_repository::jobs::job_revision_dao::schedule(&run, &plan.sessions)
        .apply(db)
        .await?;
    if company && !plan.topics.is_empty() {
        crate::invoice_repository::jobs::author_dao::Topic::Template
            .save(db, &template, &plan.topics)
            .await?;
    }

    Ok(run)
}

// A submitted company request already has a client key. Materialise its
// template and order without manufacturing another request or receipt.
pub(in crate::invoice_repository) async fn publish_request(
    db: &mut PgConnection,
    org: &str,
    mut facts: Value,
    mut price: Value,
    internal: bool,
) -> Result<String> {
    let access = Access::load(db).await?;
    let percent = price["platform_percent"].take();
    if !access.allowed(&price, &percent) {
        return Err(DENIED);
    }
    let name: String =
        crate::invoice_repository::projection_dao::create_job_companies_for_id_locked(org)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let own = facts["own_lecturers_only"] == true;
    if own
        && crate::invoice_repository::projection_dao::create_job_roster_for_organisation_id(org)
            .row_optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(BAD);
    }
    facts["customer_name"] = json!(name);
    facts["organisation_id"] = json!(org);
    for field in [
        "rate_unit",
        "currency",
        "gross_amount",
        "gross_total_amount",
    ] {
        price[field] = facts[field].clone();
    }
    let model = if internal {
        price["amount"] = json!(0);
        price["total_amount"] = json!(0);
        Model::Internal
    } else {
        Model::Gross
    };
    let plan = Plan::new(facts, price, percent, model, false)?;
    let run = save_course(db, &plan, org, true, own).await?;
    plan.save(db, &run, false, None).await
}
