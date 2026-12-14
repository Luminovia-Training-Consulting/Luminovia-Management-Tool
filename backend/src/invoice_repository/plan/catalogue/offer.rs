use super::*;
use jiff::Timestamp;
mod components;
mod finish;
mod recorded;
pub(super) async fn linked(
    db: &mut PgConnection,
    dest: &str,
    key: &str,
    publish: bool,
    v: &Value,
    a: &PgRow,
) -> Result<String> {
    if !a.try_get::<bool, _>("courses")? {
        return Err(DENIED);
    }
    let run = uuid(&v["run_id"])?;
    let rev = v["run_revision"].as_str().ok_or(BAD)?;
    let offer = &v["offer"];
    if rev.len() != 64
        || !rev
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || offer["linked_course"] != true
    {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('client-request:'||auth.uid()::text,0)),set_config('luminovia.plan_company',$1,true),set_config('luminovia.plan_run',$2,true)").bind(dest).bind(&run).execute(&mut *db).await?;
    let t: String =
        sqlx::query_scalar("select template_id::text from private.plan_cat_runs for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    template(db, &json!(t)).await?;
    company(db, &json!(dest)).await?;
    let s = call(
        db,
        "course_catalogue_json_read",
        json!({"p_kind":"course_run","p_id":run}),
    )
    .await?;
    if s["revision"] != rev
        || sqlx::query("select course_run_id from private.plan_cat_busy")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
    {
        return Err(STALE);
    }
    let ids = topics(db, offer.get("topics")).await?;
    Offer {
        dest,
        key,
        publish,
        run: Some(&run),
        offer,
        ids,
    }
    .save(db, Value::Null)
    .await
}
pub(super) struct Offer<'a> {
    pub dest: &'a str,
    pub key: &'a str,
    pub publish: bool,
    pub run: Option<&'a str>,
    pub offer: &'a Value,
    pub ids: Vec<String>,
}
impl Offer<'_> {
    pub(super) async fn save(self, db: &mut PgConnection, mut schedule: Value) -> Result<String> {
        if self.offer["publication"] == "recorded" {
            return recorded::save(db, self).await;
        }
        let Self {
            dest,
            key,
            publish,
            run,
            offer: v,
            ids,
        } = self;
        keys(
            v,
            "linked_course title description audience publication terms requires_contract claim_deadline pricing assignee topics location training_components",
        )?;
        let own = v["audience"] == "company";
        if (!own && v["audience"] != "marketplace")
            || v["linked_course"] != run.is_some()
            || v.get("publication")
                .is_some_and(|p| !matches!(p.as_str(), Some("draft" | "published")))
            || ["title", "description", "terms"]
                .iter()
                .any(|k| v.get(*k).is_some_and(|x| !x.is_string()))
            || v.get("requires_contract").is_some_and(|x| !x.is_boolean())
            || v["description"]
                .as_str()
                .is_some_and(|s| s.chars().count() > 12000)
        {
            return Err(BAD);
        }
        let title = v["title"]
            .as_str()
            .or_else(|| schedule["title"].as_str())
            .map(|s| s.trim_matches(' '));
        let terms = v["terms"]
            .as_str()
            .unwrap_or("Accepted lecturer assignment terms.");
        if title.is_some_and(|s| !(1..=200).contains(&s.chars().count()))
            || terms.trim_matches(' ').is_empty()
            || terms.chars().count() > 12000
            || !own && v.get("terms").is_none()
        {
            return Err(BAD);
        }
        let lecturer = finish::assignee(db, v, publish).await?;
        let direct = own && v["assignee"].get("account_id").is_some();
        if direct {
            recorded::staff(db, run.ok_or(BAD)?, lecturer.as_deref().ok_or(BAD)?).await?
        }
        let mut p = json!({"status":"draft","terms":terms});
        let mut edit = json!({});
        if let Some(t) = title {
            p["title"] = json!(t)
        }
        if let Some(d) = v.get("description") {
            p["description"] = d.clone()
        }
        if let Some(run) = run {
            schedule = call(
                db,
                "course_run_job_defaults",
                json!({"p_course_run_id":run}),
            )
            .await?;
            p["source_revision"] = schedule["source_revision"].clone();
            if let Some(loc) = v.get("location") {
                if schedule["delivery_type"] != "onsite"
                    || !exchange::portable::location(loc.as_str().ok_or(BAD)?)
                {
                    return Err(BAD);
                }
                if loc != &schedule["location"] {
                    edit["location"] = loc.clone()
                }
            }
            if terms.chars().count() > 10000 {
                p["terms"] = json!(
                    terms
                        .trim_matches(' ')
                        .chars()
                        .take(10000)
                        .collect::<String>()
                );
                edit["terms"] = json!(terms);
            }
            if v.get("topics").is_some() {
                edit["topic_ids"] = json!(ids)
            }
            for s in schedule["sessions"].as_array_mut().ok_or(BAD)? {
                *s = json!({"starts_at":s["starts_at"],"ends_at":s["ends_at"]});
            }
        } else {
            if v.get("location").is_some() || title.is_none() {
                return Err(BAD);
            }
            for k in ["time_zone", "delivery_type", "sessions"] {
                p[k] = schedule[k].clone()
            }
            p["location"] = json!(schedule["venue"].as_str().unwrap_or_default());
            p["description"] = json!(
                v["description"]
                    .as_str()
                    .or_else(|| schedule["description"].as_str())
                    .unwrap_or_default()
            );
            p["topic_ids"] = json!(ids);
        }
        let first = exchange::schedule(&schedule["sessions"], true)?
            .into_iter()
            .map(|(a, _)| a)
            .min()
            .ok_or(BAD)?;
        let now = Timestamp::now().as_microsecond();
        if first <= now {
            return Err(BAD);
        }
        if !v["claim_deadline"].is_null() {
            let deadline = import_orders::package::instant(&v["claim_deadline"], false)?;
            let due = deadline
                .parse::<Timestamp>()
                .map_err(|_| BAD)?
                .as_microsecond();
            if due <= now || due > first {
                return Err(BAD);
            }
            p["claim_deadline"] = json!(deadline)
        }
        let percent = price(v, &schedule, &mut p, own)?;
        let result = if let Some(run) = run {
            let net = v["pricing"]["basis"] == "net";
            if net {
                sqlx::query("select set_config('luminovia.plan_net','yes',true)")
                    .execute(&mut *db)
                    .await?;
            }
            let job=call(db,"create_course_run_job",json!({"p_course_run_id":run,"p_payload":p,"p_client_id":key,"p_platform_percent":percent})).await?;
            if net {
                sqlx::query("select set_config('luminovia.plan_net','',true)")
                    .execute(&mut *db)
                    .await?;
            }
            job
        } else {
            call(db,"create_capacity_job",json!({"p_payload":p,"p_capacity":1,"p_request_id":key,"p_organisation_id":dest,"p_platform_percent":percent})).await?
        };
        let job = uuid(&result)?;
        finish::complete(db, &job, key, edit, publish, lecturer, v).await?;
        if direct {
            recorded::clear(db).await?
        }
        Ok(job)
    }
}
fn price(v: &Value, schedule: &Value, p: &mut Value, own: bool) -> Result<Value> {
    let x = &v["pricing"];
    if own {
        if !x.is_null() || v["requires_contract"] == true {
            return Err(BAD);
        }
        p["own_lecturers_only"] = json!(true);
        return Ok(Value::Null);
    }
    keys(
        x,
        "basis amount total_amount currency rate_unit platform_percent platform_share_per_teaching_day platform_share_fixed_total",
    )?;
    let gross = x["basis"] == "gross";
    let percent = &x["platform_percent"];
    let fixed = "platform_share_fixed_total";
    let daily = "platform_share_per_teaching_day";
    if !gross && x["basis"] != "net"
        || !x["amount"].is_number()
        || !matches!(x["currency"].as_str(), Some("EUR" | "AUD" | "USD" | "CHF"))
        || !matches!(
            x["rate_unit"].as_str(),
            Some("per_day" | "per_hour" | "per_teaching_unit" | "fixed_total")
        )
        || ["platform_percent", fixed, daily]
            .iter()
            .any(|k| x.get(*k).is_some_and(|x| !gross || !x.is_number()))
        || ["platform_percent", fixed, daily]
            .iter()
            .filter(|k| x.get(**k).is_some())
            .count()
            > 1
    {
        return Err(BAD);
    }
    let total = components::total(x, schedule, &v["training_components"])?;
    p["requires_contract"] = json!(v["requires_contract"].as_bool().unwrap_or(gross));
    for k in ["currency", "rate_unit", fixed, daily] {
        if let Some(value) = x.get(k) {
            p[k] = value.clone()
        }
    }
    p[if gross { "gross_amount" } else { "amount" }] = x["amount"].clone();
    p[if gross {
        "gross_total_amount"
    } else {
        "total_amount"
    }] = total;
    Ok(percent.clone())
}
