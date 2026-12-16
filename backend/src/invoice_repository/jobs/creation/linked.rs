use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Linked {
    p_course_run_id: String,
    p_payload: Value,
    p_client_id: String,
    #[serde(default)]
    p_platform_percent: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Preset {
    p_course_run_id: String,
    p_payload: Value,
    p_client_id: String,
    p_platform_percent: Value,
    p_preset_id: String,
    p_preset_revision: i32,
}
pub(in crate::invoice_repository::jobs) async fn preset(
    db: &mut PgConnection,
    p: Preset,
) -> Result<Value> {
    let origin = json!({"id":id(&p.p_preset_id)?,"revision":p.p_preset_revision});
    Linked {
        p_course_run_id: p.p_course_run_id,
        p_payload: p.p_payload,
        p_client_id: p.p_client_id,
        p_platform_percent: p.p_platform_percent,
    }
    .create(db, Some(origin))
    .await
}
pub(in crate::invoice_repository) async fn linked(
    db: &mut PgConnection,
    p: Linked,
) -> Result<Value> {
    p.create(db, None).await
}

async fn lock_source(db: &mut PgConnection, key: &str) -> Result<Value> {
    let (template, org) = crate::invoice_repository::projection_dao::create_job_runs_for_id(&key)
        .record_optional::<(String, Option<String>)>(&mut *db)
        .await?
        .ok_or(BAD)?;
    if crate::invoice_repository::row_dao::create_job_drafts(key)
        .optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(STALE);
    }
    crate::invoice_repository::row_dao::create_job_templates(&template)
        .optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    crate::invoice_repository::projection_dao::create_job_companies_for_id(&org.ok_or(BAD)?)
        .row_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    if crate::invoice_repository::projection_dao::create_job_courses_for_course_run_id(&key)
        .row_all(&mut *db)
        .await?
        .len()
        > 60
    {
        return Err(BAD);
    }
    source(db, key).await
}
impl Linked {
    async fn create(self, db: &mut PgConnection, preset: Option<Value>) -> Result<Value> {
        let access = Access::load(db).await?;
        if !access.course || (preset.is_some() && !access.gross) {
            return Err(DENIED);
        }
        let key = id(&self.p_course_run_id)?;
        let client = id(&self.p_client_id)?;
        let mut p = self.p_payload;
        let percent = self.p_platform_percent;
        fields(
            &p,
            &[
                "amount",
                "total_amount",
                "gross_amount",
                "gross_total_amount",
                "currency",
                "rate_unit",
                "terms",
                "requires_contract",
                "status",
                "claim_deadline",
                "source_revision",
                "capacity",
                "title",
                "description",
                "own_lecturers_only",
                DAILY,
                FIXED,
            ],
        )?;
        if p.get("capacity").is_some_and(|v| v != 1) {
            return Err(BAD);
        }
        let internal = boolean(&p, "own_lecturers_only", false)?;
        let price = p.get("gross_amount").is_some() || p.get("gross_total_amount").is_some();
        let model = if internal {
            if !percent.is_null()
                || [
                    "amount",
                    "total_amount",
                    "gross_amount",
                    "gross_total_amount",
                    "currency",
                    "rate_unit",
                    "requires_contract",
                    DAILY,
                    FIXED,
                ]
                .iter()
                .any(|k| p.get(*k).is_some())
            {
                return Err(BAD);
            }
            p["amount"] = json!(0);
            p["total_amount"] = json!(0);
            p["currency"] = json!("EUR");
            p["rate_unit"] = json!("fixed_total");
            p["requires_contract"] = json!(false);
            Model::Internal
        } else if access.gross
            && !(p.get("amount").is_some()
                && p.get("total_amount").is_some()
                && !price
                && sqlx::query_scalar::<_, bool>(
                    "select current_setting('luminovia.plan_net',true) is not distinct from 'yes'",
                )
                .fetch_one(&mut *db)
                .await?)
            || price && access.allowed(&p, &percent)
        {
            if p.get("amount").is_some() || p.get("total_amount").is_some() {
                return Err(BAD);
            }
            Model::Gross
        } else {
            if price || !percent.is_null() && amount(&percent, 10000)? != 5000 {
                return Err(DENIED);
            }
            Model::Net
        };
        if preset.is_some() && model != Model::Gross {
            return Err(BAD);
        }
        let options = json!({"course_run_id":key,"payload":p,"platform_percent":percent,"pricing_model":model.name()});
        client_lock(db).await?;
        if let Some((parameters, job)) =
            crate::invoice_repository::projection_dao::create_job_links_for_client_id(&client)
                .record_optional::<(String, String)>(&mut *db)
                .await?
        {
            if serde_json::from_str::<Value>(&parameters).map_err(|_| INVALID)? != options {
                return Err(STALE);
            }
            if let Some(origin) = preset {
                let stored =
                    crate::invoice_repository::projection_dao::create_job_sources_for_job_id(&job)
                        .scalar_optional::<Option<String>>(&mut *db)
                        .await?
                        .flatten()
                        .ok_or(STALE)?;
                if serde_json::from_str::<Value>(&stored).map_err(|_| INVALID)? != origin {
                    return Err(STALE);
                }
            }
            return Ok(json!(job));
        }
        if crate::invoice_repository::row_dao::create_job_requests(&client)
            .optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(STALE);
        }
        let facts = lock_source(db, &key).await?;
        if facts["source_revision"] != p["source_revision"] {
            return Err(STALE);
        }
        if internal && facts["has_company_lecturers"] != true
            || !internal && facts["company_only_course"] == true
        {
            return Err(BAD);
        }
        let preset = if let Some(origin) = preset {
            let config=sqlx::query_scalar::<_,String>("select configuration::text from private.create_job_presets where id=$1::text::uuid and revision=$2 and organisation_id=$3::text::uuid and currency=$4 for share")
 .bind(origin["id"].as_str().ok_or(BAD)?).bind(origin["revision"].as_i64().ok_or(BAD)?).bind(facts["organisation_id"].as_str().ok_or(BAD)?).bind(p["currency"].as_str().ok_or(BAD)?)
 .fetch_optional(&mut *db).await?.ok_or(STALE)?;
            Some((origin, serde_json::from_str(&config).map_err(|_| INVALID)?))
        } else {
            None
        };
        let mut plan = Plan::new(facts.clone(), p, percent, model, true)?;
        let job = plan.save(db, &key, false, preset).await?;
        if model == Model::Gross {
            // The customer request represents the template, including where staff
            // customized the public facing title for this vacancy.
            plan.source = facts.clone();
            let creation = json!({"platform_percent":plan.percent,"kind":"course_run_job","course_run_id":key});
            plan.receipt(db, &access, &client, &job, creation, true)
                .await?;
        }
        sqlx::query("insert into private.create_job_links(actor_id,client_id,course_run_id,parameters,job_id) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::uuid)")
 .bind(client).bind(&key).bind(options.to_string()).bind(&job).execute(&mut *db).await?;
        audit(db,&job,"course.run_offer_created",json!({"course_run_id":key,"template_id":facts["template_id"],"building_block_id":facts["building_block_id"],"source_id":facts["building_block_source_id"]})).await?;
        Ok(json!(job))
    }
}
