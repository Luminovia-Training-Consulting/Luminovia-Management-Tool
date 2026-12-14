//! Portable projections are constructed using allowlists. No local account or
//! session IDs survive outside the download manifest consumed by the browser.
use super::{BAD, ReadError, Result, parse_uuid_bytes};
use crate::course_price_import::{
    Decimal, ExportInput, ExportPrice, Permissions, Property, Publication, export_price,
};
use crate::invoice_repository::{
    pricing,
    records::{cents, instant},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::BTreeSet;

const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_template_id: Option<String>,
    p_run_id: Option<String>,
    p_job_id: Option<String>,
    #[serde(default)]
    p_include_budget: bool,
    #[serde(default)]
    p_include_materials: bool,
    #[serde(default)]
    p_include_assignee: bool,
}
fn txt<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn opt<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
fn amount(row: &PgRow, key: &str) -> Result<Value> {
    pricing::money(cents(txt(row, key)?)?.into())
}
pub(in crate::invoice_repository) fn location(s: &str) -> bool {
    if s.trim().is_empty() || s.chars().count() > 500 {
        return false;
    }
    let folded = s.to_lowercase();
    let compact: String = folded
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .collect();
    ![
        "://",
        "www.",
        "http:",
        "https:",
        "ftp:",
        "file:",
        "data:",
        "mailto:",
        "tel:",
        "password",
        "passwort",
        "kennwort",
        "passcode",
        "zugangscode",
        "accesscode",
        "meetingid",
        "apikey",
        "token",
        "pin:",
        "pin=",
    ]
    .iter()
    .any(|k| compact.contains(k))
        && !compact
            .split("pin")
            .skip(1)
            .any(|s| s.starts_with(|c: char| c.is_ascii_digit()))
}
fn config(row: &PgRow) -> Result<Value> {
    let mut v = json!({});
    if let Some(mode) = opt(row, "mode")? {
        v["mode"] = json!(mode)
    }
    if let Some(platform) = opt(row, "platform")? {
        v["meeting_platform"] = json!(platform)
    }
    if row.try_get::<Option<bool>, _>("has_venue")? == Some(true) {
        v["venue_name"] = json!(
            opt(row, "venue_name")?
                .map(str::trim)
                .filter(|s| location(s))
        );
    }
    Ok(v)
}
fn interval(row: &PgRow) -> Result<Value> {
    Ok(json!({"starts_at":instant(txt(row,"starts_at")?)?,"ends_at":instant(txt(row,"ends_at")?)?}))
}
fn ordered(slots: &[Value]) -> Vec<(&str, &str)> {
    let mut pairs = slots
        .iter()
        .map(|s| {
            (
                s["starts_at"].as_str().unwrap_or_default(),
                s["ends_at"].as_str().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();
    pairs.sort_unstable();
    pairs
}
async fn intervals(
    db: &mut PgConnection,
    job: Option<&str>,
    claim: Option<&str>,
) -> Result<Vec<Value>> {
    sqlx::query("select starts_at::text,ends_at::text from private.portable_intervals where job_id=$1::text::uuid or claim_id=$2::text::uuid order by starts_at,id limit 61")
        .bind(job).bind(claim).fetch_all(db).await?.iter().map(interval).collect()
}
async fn topics(
    db: &mut PgConnection,
    template: Option<&str>,
    job: Option<&str>,
) -> Result<(BTreeSet<String>, Vec<Value>)> {
    let data=sqlx::query("select id::text,kind,label_de,label_en from private.portable_topics
        where template_id=$1::text::uuid or job_id=$2::text::uuid order by kind,label_de,label_en,id limit 51")
        .bind(template).bind(job).fetch_all(db).await?;
    if data.len() > 50 {
        return Err(BAD);
    }
    let mut keys = BTreeSet::new();
    let mut out = Vec::new();
    for row in data {
        if keys.insert(row.try_get("id")?) {
            out.push(json!({"kind":txt(&row,"kind")?,"label_de":txt(&row,"label_de")?,"label_en":txt(&row,"label_en")?}));
        }
    }
    Ok((keys, out))
}
async fn course_run(db: &mut PgConnection, r: &PgRow) -> Result<Value> {
    let rows=sqlx::query("select starts_at::text,ends_at::text,mode,platform,has_venue,venue_name from private.portable_course_slots
        where course_run_id=$1::text::uuid order by starts_at,id limit 61").bind(txt(r,"id")?).fetch_all(db).await?;
    if !(1..=60).contains(&rows.len()) {
        return Err(BAD);
    }
    let mut run = json!({"time_zone":txt(r,"time_zone")?,"delivery_type":txt(r,"delivery_type")?,
        "teaching_language":opt(r,"teaching_language")?,"exam_required":r.try_get::<Option<bool>,_>("required")?.unwrap_or(false),
        "sessions":rows.iter().map(interval).collect::<Result<Vec<_>>>()?});
    if run["delivery_type"] == "onsite"
        && let Some(s) = opt(r, "venue")?.filter(|s| location(s))
    {
        run["venue"] = json!(s)
    }
    if let Some(enabled) = r.try_get::<Option<bool>, _>("overrides_enabled")? {
        let mut overrides = Vec::new();
        for row in &rows {
            let portable = config(row)?;
            if portable != json!({}) {
                let mut v = interval(row)?;
                v["config"] = portable;
                overrides.push(v);
            }
        }
        run["delivery"] =
            json!({"defaults":config(r)?,"overrides_enabled":enabled,"overrides":overrides});
    }
    Ok(run)
}

fn settings(slots: &[Value], data: &Value, key: &str) -> Result<Value> {
    let map = data.as_object().ok_or(INVALID)?;
    let mut items = Vec::new();
    for s in slots {
        let Some(v) = map.get(s["id"].as_str().ok_or(INVALID)?) else {
            continue;
        };
        let mut entry = json!({"starts_at":s["starts_at"],"ends_at":s["ends_at"]});
        entry[key] = if key == "minutes" {
            let n = if let Some(s) = v.as_str() {
                s.parse::<u64>().map_err(|_| INVALID)?
            } else {
                v.as_u64().ok_or(INVALID)?
            };
            if n > 999_999 {
                return Err(INVALID);
            }
            json!(n)
        } else {
            json!(v.as_str().ok_or(INVALID)?)
        };
        items.push(entry)
    }
    if items.len() != map.len() {
        return Err(BAD);
    }
    Ok(json!(items))
}
async fn extras(db: &mut PgConnection, id: &str, linked: bool, onsite: bool) -> Result<Value> {
    let raw = sqlx::query_scalar::<_, String>(
        "select training_components::text from private.pricing_jobs where id=$1::text::uuid",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut plan: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if plan.as_object().ok_or(INVALID)?.len() != 2 {
        return Err(INVALID);
    }
    pricing::validate_configuration(&plan["configuration"])?;
    let slots = pricing::schedule(db, id, onsite).await?;
    if slots.len() > 60 || (!linked && slots.iter().any(|s| s["physical"] != onsite)) {
        return Err(BAD);
    }
    let physical = slots
        .iter()
        .filter(|s| s["physical"] == true)
        .map(|s| json!({"starts_at":s["starts_at"],"ends_at":s["ends_at"]}))
        .collect::<Vec<_>>();
    for component in plan["configuration"]["components"]
        .as_array_mut()
        .ok_or(INVALID)?
    {
        if let Some(v) = component.get_mut("session_rates") {
            *v = settings(&slots, v, "rate")?;
        }
    }
    plan["unpaid_breaks"] = settings(&slots, &plan["unpaid_breaks"], "minutes")?;
    plan["physical_sessions"] = json!(physical);
    Ok(plan)
}

async fn price(db: &mut PgConnection, j: &PgRow) -> Result<Value> {
    if j.try_get::<bool, _>("company_internal")? {
        return Ok(Value::Null);
    }
    let unit = txt(j, "rate_unit")?;
    if !j.try_get::<bool, _>("quoted")? {
        return Ok(
            json!({"basis":"net","currency":txt(j,"currency")?,"amount":amount(j,"amount")?,
            "total_amount":amount(j,"total_amount")?,"rate_unit":unit}),
        );
    }
    let row=sqlx::query("select gross,policy_version,pricing_mode,gross_amount::text,gross_total_amount::text,currency,
        platform_share_fixed_total::text,platform_share_per_teaching_day::text,platform_percent_override::text,platform_percent::text
        from private.pricing_visible_policy where id=$1::text::uuid")
        .bind(txt(j,"id")?).fetch_optional(db).await?.ok_or(DENIED)?;
    let split = txt(&row, "pricing_mode")? == "role_split";
    if !row.try_get::<bool, _>("gross")?
        && (!split || row.try_get::<Option<i32>, _>("policy_version")?.is_none())
    {
        return Err(DENIED);
    }
    let mut p = json!({"basis":"gross","currency":txt(&row,"currency")?,"amount":amount(&row,"gross_amount")?,
        "total_amount":amount(&row,"gross_total_amount")?,"rate_unit":unit});
    for field in [
        "platform_share_fixed_total",
        "platform_share_per_teaching_day",
        "platform_percent_override",
    ] {
        if opt(&row, field)?.is_some() {
            let name = if field == "platform_percent_override" {
                "platform_percent"
            } else {
                field
            };
            p[name] = amount(&row, field)?;
            return Ok(p);
        }
    }
    if !split {
        p["platform_percent"] = amount(&row, "platform_percent")?;
    }
    Ok(p)
}
async fn assignment(
    db: &mut PgConnection,
    j: &PgRow,
    offer: &mut Value,
    slots: &[Value],
) -> Result<()> {
    let id = txt(j, "id")?;
    let claims=sqlx::query("select id::text,display_name,recorded from private.portable_claims where job_id=$1::text::uuid limit 2")
        .bind(id).fetch_all(&mut *db).await?;
    let [c] = claims.as_slice() else {
        return Ok(());
    };
    let Some(name) = opt(c, "display_name")?
        .map(str::trim)
        .filter(|x| (1..=200).contains(&x.chars().count()))
    else {
        return Ok(());
    };
    if ordered(slots) != ordered(&intervals(db, None, Some(txt(c, "id")?)).await?) {
        return Ok(());
    }
    offer["assignee"] = json!({"display_name":name});
    if c.try_get::<bool, _>("recorded")? {
        let obj = offer.as_object_mut().ok_or(INVALID)?;
        for k in [
            "claim_deadline",
            "requires_contract",
            "pricing",
            "location",
            "training_components",
        ] {
            obj.remove(k);
        }
        offer["publication"] = json!("recorded");
    }
    if !j.try_get::<bool, _>("company_internal")? {
        return Ok(());
    }
    // pricing_internal enforces both finance permissions and per-job visibility.
    let Some(value)=sqlx::query_scalar::<_,String>("select amount::text from private.pricing_internal where id=$1::text::uuid and amount is not null")
        .bind(id).fetch_optional(db).await? else{return Ok(())};
    let publication = match offer["publication"].as_str() {
        Some("published") => Publication::Published,
        Some("recorded") => Publication::Recorded,
        _ => Publication::Other,
    };
    let projected = export_price(ExportInput {
        linked_course: offer["linked_course"] == true,
        internal_company_job: true,
        currency_eur: txt(j, "currency")? == "EUR",
        assignee_property_present: true,
        publication,
        permissions: Permissions {
            finance_manage: true,
            finance_gross_read: true,
        },
        can_read_job: true,
        stored_amount: Property::Value(Decimal::parse_json_numeric(&value).map_err(|_| INVALID)?),
    })
    .map_err(|_| BAD)?;
    if let ExportPrice::Include { amount_cents } = projected {
        offer["internal_customer_price"] = pricing::money(amount_cents.into())?
    }
    Ok(())
}

async fn files(db: &mut PgConnection, run: Option<&str>, job: Option<&str>) -> Result<Vec<Value>> {
    let mut files = Vec::new();
    let mut total = 0;
    for (target,sql) in [
        (run,"select id::text,null::text as version_id,original_name,sha256,size_bytes::bigint,audience,category from private.portable_course_files where run_id=$1::text::uuid order by id limit 11"),
        (job,"select f.id::text,f.version_id::text,f.original_name,f.sha256,f.size_bytes::bigint,f.scope as audience,'material' as category
            from private.portable_job_files f join public.documents d on d.id=f.id where f.job_id=$1::text::uuid order by f.id limit 11")
    ]{
        let Some(id)=target else{continue};
        for r in sqlx::query(sql).bind(id).fetch_all(&mut *db).await?{
            let size=r.try_get::<i64,_>("size_bytes")?;
            let hash=txt(&r,"sha256")?;
            let name=txt(&r,"original_name")?;
            if !(1..=10_485_760).contains(&size) || files.len()>=10 || !(1..=160).contains(&name.chars().count())
                || name.chars().any(|c|c=='/' || c=='\\' || c.is_control())
                || hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)){return Err(BAD)}
            total+=size;
            if total>25_165_824{return Err(BAD)}
            let mut item=json!({"id":txt(&r,"id")?,"name":name,"size_bytes":size,"sha256":hash,
                "audience":txt(&r,"audience")?,"category":txt(&r,"category")?});
            if let Some(version)=opt(&r,"version_id")?{item["version_id"]=json!(version)}
            files.push(item)
        }
    }
    Ok(files)
}

pub(super) async fn export(db: &mut PgConnection, args: Request) -> Result<Value> {
    {
        let mut sources = [
            args.p_template_id.as_deref(),
            args.p_run_id.as_deref(),
            args.p_job_id.as_deref(),
        ]
        .into_iter()
        .flatten();
        parse_uuid_bytes(sources.next().ok_or(BAD)?).map_err(|_| BAD)?;
        if sources.next().is_some() {
            return Err(BAD);
        }
    }
    let job_id = args.p_job_id.as_deref();
    let mut run_id = args.p_run_id;
    let mut template_id = args.p_template_id;
    let mut offer = Value::Null;
    let mut course = Value::Null;
    let mut run = Value::Null;
    let mut company = None;
    let mut linked = true;
    let mut job_slots = Vec::new();
    let mut offer_topics = None;
    if let Some(id) = job_id {
        let j=sqlx::query("select id::text,course_run_id::text,title,description,customer_name,delivery_type,time_zone,location,
            terms,requires_contract,claim_deadline::text,status,currency,rate_unit,amount::text,total_amount::text,
            company_internal,own_lecturers_only,capacity_source,standalone,quoted,has_components from private.portable_jobs where id=$1::text::uuid")
            .bind(id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        run_id = j.try_get("course_run_id")?;
        linked = run_id.is_some()
            && !j.try_get::<bool, _>("capacity_source")?
            && !j.try_get::<bool, _>("standalone")?;
        let internal = j.try_get::<bool, _>("company_internal")?;
        if !internal && j.try_get::<Option<bool>, _>("own_lecturers_only")? == Some(true) {
            return Err(BAD);
        }
        job_slots = intervals(db, Some(id), None).await?;
        if !(1..=60).contains(&job_slots.len()) {
            return Err(BAD);
        }
        let (keys, labels) = topics(db, None, Some(id)).await?;
        let onsite = txt(&j, "delivery_type")? == "onsite";
        let place = opt(&j, "location")?.filter(|s| onsite && location(s));
        let status = if matches!(txt(&j, "status")?, "published" | "filled") {
            "published"
        } else {
            "draft"
        };
        offer = json!({"linked_course":linked,"title":txt(&j,"title")?,"description":txt(&j,"description")?,
            "terms":txt(&j,"terms")?,"requires_contract":j.try_get::<bool,_>("requires_contract")?,
            "audience":if internal{"company"}else{"marketplace"},"publication":status,"pricing":price(db,&j).await?,
            "claim_deadline":opt(&j,"claim_deadline")?.map(instant).transpose()?});
        if linked {
            if let Some(s) = place {
                offer["location"] = json!(s)
            }
            offer_topics = Some((keys, labels));
        } else {
            course = json!({"title":txt(&j,"title")?,"description":txt(&j,"description")?,"topics":labels});
            company = opt(&j, "customer_name")?
                .map(str::trim)
                .filter(|s| (1..=200).contains(&s.chars().count()))
                .map(str::to_owned);
            run = json!({"time_zone":txt(&j,"time_zone")?,"delivery_type":txt(&j,"delivery_type")?,"sessions":job_slots});
            if let Some(s) = place {
                run["venue"] = json!(s)
            }
        }
        if j.try_get::<bool, _>("has_components")? {
            offer["training_components"] = extras(db, id, linked, onsite).await?;
        }
        if args.p_include_assignee {
            assignment(db, &j, &mut offer, &job_slots).await?;
        }
    }
    if let Some(id) = run_id.as_deref() {
        let r=sqlx::query("select id::text,template_id::text,venue,delivery_type,time_zone,teaching_language,required,name,overrides_enabled,
            mode,platform,has_venue,venue_name from private.portable_runs where id=$1::text::uuid")
            .bind(id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        company = r.try_get::<Option<String>, _>("name")?.or(company);
        if linked {
            template_id = Some(r.try_get("template_id")?);
            run = course_run(db, &r).await?;
            if job_id.is_some()
                && ordered(&job_slots) != ordered(run["sessions"].as_array().ok_or(INVALID)?)
            {
                return Err(BAD);
            }
        }
    }
    if let Some(id) = template_id.as_deref() {
        let r=sqlx::query("select title,description,syllabus,prerequisites,exam_required,name,amount::text,currency,rate_unit from private.portable_templates where id=$1::text::uuid")
            .bind(id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if run_id.is_none() {
            company = r.try_get("name")?;
        }
        let (keys, labels) = topics(db, Some(id), None).await?;
        if let Some((job_keys, job_labels)) = offer_topics
            && keys != job_keys
        {
            offer["topics"] = json!(job_labels)
        }
        course = json!({"title":txt(&r,"title")?,"description":txt(&r,"description")?,"syllabus":opt(&r,"syllabus")?,
            "prerequisites":opt(&r,"prerequisites")?,"exam_required":r.try_get::<bool,_>("exam_required")?,"topics":labels});
        if args.p_include_budget && opt(&r, "amount")?.is_some() {
            let mut budget = json!({"amount":amount(&r,"amount")?,"currency":txt(&r,"currency")?});
            let unit = txt(&r, "rate_unit")?;
            if unit != "fixed_total" {
                budget["rate_unit"] = json!(unit)
            }
            course["planning_budget"] = budget;
        }
    }
    let materials = if args.p_include_materials {
        files(db, run_id.as_deref().filter(|_| linked), job_id).await?
    } else {
        Vec::new()
    };
    let mut out = json!({"format":"luminovia.course","version":1,"course":course,"run":run,"offer":offer,"materials":materials});
    if let Some(name) = company {
        out["organisation_name"] = json!(name)
    }
    Ok(out)
}
