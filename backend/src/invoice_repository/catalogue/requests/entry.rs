//! One idempotency key binds the original schedule and first brief, even
//! after a company member has revised or published the course.
use super::*;
use crate::invoice_repository::pricing::money;
use jiff::SignedDuration;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Input {
    p_organisation_id: String,
    p_payload: Value,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Full {
    p_organisation_id: String,
    p_payload: Value,
    p_client_id: String,
    p_brief: Brief,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Repeat {
    p_request_id: String,
    p_sessions: Value,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    title: String,
    #[serde(default)]
    description: String,
    delivery_type: String,
    #[serde(default)]
    location: String,
    time_zone: Option<String>,
    sessions: Vec<Slot>,
    #[serde(default)]
    topic_ids: Vec<String>,
    #[serde(default)]
    gross_amount: Value,
    #[serde(default)]
    gross_total_amount: Value,
    currency: Option<String>,
    rate_unit: Option<String>,
    #[serde(default)]
    own_lecturers_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    starts_at: String,
    ends_at: String,
}
fn instant(raw: &str, old: &Value) -> Result<Timestamp> {
    if raw.len() > 48 || !raw.is_ascii() || raw.contains(['[', ']']) {
        return Err(BAD);
    }
    if let Ok(t) = raw.parse::<Timestamp>() {
        if t.as_nanosecond() % 1000 != 0 {
            return Err(BAD);
        }
        return Ok(t);
    }
    // An offset-free civil time is accepted only when replaying the
    // same pre-offset request. Never reinterpret it in the server zone.
    let previous = old
        .as_str()
        .ok_or(BAD)?
        .parse::<Timestamp>()
        .map_err(|_| INVALID)?;
    if raw.parse::<jiff::civil::DateTime>().map_err(|_| BAD)? != TimeZone::UTC.to_datetime(previous)
    {
        return Err(BAD);
    }
    Ok(previous)
}
fn cost(v: &Value) -> Result<i128> {
    let n = crate::dashboard::cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(1..=999_999_999_999).contains(&n) {
        return Err(BAD);
    }
    Ok(i128::from(n))
}
fn normalized(p: Payload, old: Option<&Value>) -> Result<Value> {
    let title = p.title.trim();
    let zone = p.time_zone.as_deref().unwrap_or("Europe/Berlin");
    if title.is_empty()
        || title.chars().count() > 200
        || p.description.chars().count() > 12000
        || p.location.chars().count() > 500
        || [title, &p.description, &p.location]
            .iter()
            .any(|s| s.contains('\0'))
        || !matches!(p.delivery_type.as_str(), "online" | "onsite")
        || TimeZone::get(zone).is_err()
        || !(1..=60).contains(&p.sessions.len())
        || p.topic_ids.len() > 100
    {
        return Err(BAD);
    }
    let (amount, total, currency, unit) = if p.own_lecturers_only
        && old.is_none_or(|o| o["gross_total_amount"].as_f64() == Some(0.0))
    {
        (0, 0, "EUR", "fixed_total")
    } else {
        let gross = cost(&p.gross_amount)?;
        let total = cost(&p.gross_total_amount)?;
        let currency = p.currency.as_deref().ok_or(BAD)?;
        let unit = p.rate_unit.as_deref().ok_or(BAD)?;
        if !matches!(currency, "EUR" | "AUD" | "USD" | "CHF")
            || !matches!(
                unit,
                "per_hour" | "per_day" | "per_teaching_unit" | "fixed_total"
            )
            || unit == "fixed_total" && total != gross
        {
            return Err(BAD);
        }
        (gross, total, currency, unit)
    };
    let mut sessions = vec![];
    let mut times = vec![];
    let now = Timestamp::now();
    for (i, s) in p.sessions.into_iter().enumerate() {
        let prior = old.map(|o| &o["sessions"][i]).unwrap_or(&Value::Null);
        let a = instant(&s.starts_at, &prior["starts_at"])?;
        let b = instant(&s.ends_at, &prior["ends_at"])?;
        if b <= a || old.is_none() && a <= now {
            return Err(BAD);
        }
        sessions.push(json!({"starts_at":utc(a),"ends_at":utc(b)}));
        times.push((a, b));
    }
    times.sort_unstable();
    if times.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(BAD);
    }
    let topics = p
        .topic_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<BTreeSet<_>>>()?;
    let mut payload = json!({"title":title,"description":p.description,"delivery_type":p.delivery_type,"location":p.location,"time_zone":zone,
 "sessions":sessions,"topic_ids":topics,"gross_amount":money(amount)?,"gross_total_amount":money(total)?,"currency":currency,"rate_unit":unit});
    if p.own_lecturers_only {
        payload["own_lecturers_only"] = json!(true);
    }
    Ok(payload)
}
impl Request {
    pub(super) async fn content(&self, db: &mut PgConnection) -> Result<bool> {
        if self.payload["description"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
            || self.brief["instructions"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            || self.brief["required_documents"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        {
            return Ok(true);
        }
        let keys: Vec<_> = self.brief["documents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["category"] == "material")
            .filter_map(|v| v["version_id"].as_str())
            .collect();
        if keys.is_empty() {
            return Ok(false);
        }
        let hashes:Vec<Option<String>>=sqlx::query_scalar("select sha256 from private.request_materials where id=any($1::text[]::uuid[]) and scope='personal'").bind(keys).fetch_all(db).await?;
        Ok(hashes.iter().flatten().any(|s| valid_hash(s)))
    }
}
async fn submit(db: &mut PgConnection, args: Input, brief: Option<Brief>) -> Result<Value> {
    let company = id(&args.p_organisation_id)?;
    let client = id(&args.p_client_id)?;
    let body: Payload = serde_json::from_value(args.p_payload).map_err(|_| BAD)?;
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('client-request:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("select id from private.request_write_companies where id=$1::text::uuid for share")
        .bind(&company)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let prior: Option<String> = sqlx::query_scalar(
        "select id::text from private.request_write_recent where client_id=$1::text::uuid",
    )
    .bind(&client)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(key) = prior {
        let mut request = Request::select(db, &key, true).await?;
        let same = sqlx::query(
            "select id from private.request_selection where organisation_id=$1::text::uuid",
        )
        .bind(&company)
        .fetch_optional(&mut *db)
        .await?
        .is_some();
        if !same {
            return Err(STALE);
        }
        let payload = normalized(body, Some(&request.payload))?;
        // Normalize old calendar offsets and decimal scale before comparing.
        let previous: Payload =
            serde_json::from_value(request.payload.clone()).map_err(|_| STALE)?;
        if payload != normalized(previous, Some(&request.payload))? {
            return Err(STALE);
        }
        if let Some(input) = brief {
            let value = request.normalize(db, input).await?;
            if request.version == 0 {
                request.store(db, value).await?;
            } else {
                let mut history =
                    sqlx::query("select id from private.request_history where event='brief_saved'")
                        .fetch(&mut *db);
                let mut earliest: Option<i64> = None;
                while let Some(row) =
                    std::future::poll_fn(|cx| history.as_mut().poll_next(cx)).await
                {
                    let id: i64 = row?.try_get("id")?;
                    if earliest.as_ref().is_none_or(|old| id < *old) {
                        earliest = Some(id);
                    }
                }
                drop(history);
                let first:String=sqlx::query_scalar("select snapshot::text from private.request_history where event='brief_saved' and id=$1")
                    .bind(earliest.ok_or(STALE)?).fetch_optional(&mut *db).await?.ok_or(STALE)?;
                let revision = parse(&first)?;
                if revision["brief_version"] != 1 || revision["brief"] != value {
                    return Err(STALE);
                }
            }
        }
        return Ok(json!(key));
    }
    let payload = normalized(body, None)?;
    let topics = payload["topic_ids"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|x| x.as_str().ok_or(INVALID))
        .collect::<Result<Vec<_>>>()?;
    if !topics.is_empty()
        && sqlx::query(
            "select id from private.request_write_topics where id=any($1::text[]::uuid[])",
        )
        .bind(&topics)
        .fetch_all(&mut *db)
        .await?
        .len()
            != topics.len()
    {
        return Err(BAD);
    }
    if payload["own_lecturers_only"]==true&&sqlx::query("select organisation_id from private.request_write_roster where organisation_id=$1::text::uuid limit 1").bind(&company).fetch_optional(&mut *db).await?.is_none(){return Err(BAD);}
    let high = sqlx::query(
        "select id from private.catalogue_actor where (admin or management) and jobs and courses",
    )
    .fetch_optional(&mut *db)
    .await?
    .is_some();
    let limit = if high { 120 } else { 20 };
    let since = Timestamp::now()
        .checked_sub(SignedDuration::from_secs(3600))
        .map_err(|_| INVALID)?;
    if crate::invoice_repository::quota::reached(db, sqlx::query("select 1 from private.request_write_recent where created_at>$1::text::timestamptz limit 1 offset $2").bind(utc(since)), limit).await?{return Err(ReadError::TooLarge);}
    orders::begin(db).await?;
    let key: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_REQUEST_WRITE_SUBMISSIONS,
    )
    .bind(&company)
    .bind(&client)
    .bind(payload.to_string())
    .fetch_one(&mut *db)
    .await?;
    orders::revision(db, &key, &payload, None).await?;
    let mut request = Request::select(db, &key, true).await?;
    if let Some(b) = brief {
        let value = request.normalize(db, b).await?;
        request.store(db, value).await?;
    }
    if !request.content(db).await? {
        return Err(BAD);
    }
    sqlx::query(crate::admin_activity::REQUEST_WRITE_AUDIT_CLIENT_REQUEST_SUBMITTED)
        .bind(&key)
        .execute(db)
        .await?;
    Ok(json!(key))
}
pub(in crate::invoice_repository::catalogue) async fn create(
    db: &mut PgConnection,
    args: Input,
) -> Result<Value> {
    submit(db, args, None).await
}
pub(in crate::invoice_repository::catalogue) async fn full(
    db: &mut PgConnection,
    a: Full,
) -> Result<Value> {
    submit(
        db,
        Input {
            p_organisation_id: a.p_organisation_id,
            p_payload: a.p_payload,
            p_client_id: a.p_client_id,
        },
        Some(a.p_brief),
    )
    .await
}
pub(in crate::invoice_repository::catalogue) async fn repeat(
    db: &mut PgConnection,
    a: Repeat,
) -> Result<Value> {
    let source = Request::select(db, &a.p_request_id, false).await?;
    let company=sqlx::query_scalar("select organisation_id::text from private.request_selection where member and job_id is not null").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let last = crate::invoice_repository::period::final_end(
        db,
        sqlx::query("select ends_at::text from private.request_write_slots"),
    )
    .await?;
    if last.ok_or(DENIED)? > Timestamp::now() {
        return Err(DENIED);
    }
    let mut payload = source.payload;
    payload["sessions"] = a.p_sessions;
    let mut brief = source.brief;
    let copied = if brief.is_null() {
        None
    } else {
        brief["documents"] = json!([]);
        Some(serde_json::from_value(brief).map_err(|_| INVALID)?)
    };
    submit(
        db,
        Input {
            p_organisation_id: company,
            p_payload: payload,
            p_client_id: a.p_client_id,
        },
        copied,
    )
    .await
}
