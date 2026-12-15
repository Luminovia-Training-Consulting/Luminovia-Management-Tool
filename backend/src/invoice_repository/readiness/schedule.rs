//! Reproduce the change detectors recorded by earlier course checklists.
use super::*;
type Schedule = BTreeMap<String, String>;
pub(super) type Days = BTreeMap<String, Schedule>;
pub(super) async fn days(db: &mut PgConnection, run: &str) -> Result<Days> {
    days_with(&mut Batch::single(db), run, Facts::Account).await
}
pub(super) async fn days_with(batch: &mut Batch<'_>, run: &str, scope: Facts) -> Result<Days> {
    let mut slots = BTreeMap::<(String, String), BTreeMap<String, String>>::new();
    let mut count = 0;
    for r in batch.rows(
        facts_query!(
            scope,
            "select lecturer_id::text,id::text,starts_at::text,ends_at::text,time_zone,run_id::text as batch_id from ",
            "start_allocations where run_id=any($1::text[]::uuid[]) order by id limit $2"
        ),
        run,
    )
    .await?
    {
        let who: &str = r.try_get(0)?;
        let slot: &str = r.try_get(1)?;
        let start = stamp(r.try_get(2)?)?;
        let end = stamp(r.try_get(3)?)?;
        let zone = TimeZone::get(r.try_get(4)?).map_err(|_| INVALID)?;
        let (mut day, until) =
            crate::invoice_repository::period::teaching_dates(&zone, start, end)?;
        let label = format!("{slot}:{}:{}", epoch(start), epoch(end));
        while day <= until {
            count += 1;
            if count > crate::invoice_repository::MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            slots
                .entry((who.into(), day.to_string()))
                .or_default()
                .insert(slot.into(), label.clone());
            if day == until {
                break;
            }
            day = day.tomorrow().map_err(|_| INVALID)?;
        }
    }
    let mut result = Days::new();
    for ((person, day), labels) in slots {
        result.entry(person).or_default().insert(
            day,
            fingerprint(&labels.into_values().collect::<Vec<_>>().join(",")),
        );
    }
    Ok(result)
}
pub(super) fn access_key(delivery: &Value, days: &Schedule) -> Option<String> {
    if days.is_empty() || delivery["ready"] != true {
        return None;
    }
    let days = days
        .iter()
        .map(|(day, key)| format!("{day}:{key}"))
        .collect::<Vec<_>>()
        .join(",");
    Some(fingerprint(&format!("{}:{days}", canonical(delivery))))
}
pub(super) async fn delivery(db: &mut PgConnection, run: &str) -> Result<Value> {
    delivery_with(&mut Batch::single(db), run, Facts::Account).await
}
pub(super) async fn delivery_with(batch: &mut Batch<'_>, run: &str, scope: Facts) -> Result<Value> {
    let r=batch.one(facts_query!(scope, "select time_zone,delivery_type,venue,meeting_url,url,company_platform,defaults::text,overrides_enabled,run_id::text as batch_id from ", "start_delivery where run_id=any($1::text[]::uuid[]) limit $2"),run).await?.ok_or(DENIED)?;
    let zone: &str = r.try_get(0)?;
    let mode: &str = r.try_get(1)?;
    let venue: Option<&str> = r.try_get(2)?;
    let custom = r.try_get::<Option<&str>, _>(3)?.unwrap_or_default();
    let meeting = r.try_get::<Option<&str>, _>(4)?.unwrap_or_default();
    let company = r.try_get::<Option<bool>, _>(5)?.unwrap_or_default();
    let mut sessions = Vec::new();
    let ready = if let Some(raw) = r.try_get::<Option<&str>, _>(6)? {
        let defaults = decode(raw)?;
        let enabled: bool = r.try_get(7)?;
        let mut complete = true;
        for row in batch
            .rows(
                facts_query!(
                    scope,
                    "select id::text,config::text,run_id::text as batch_id from ",
                    "start_delivery_slots where run_id=any($1::text[]::uuid[]) order by id limit $2"
                ),
                run,
            )
            .await?
        {
            let mut config = defaults.clone();
            let fields = config.as_object_mut().ok_or(INVALID)?;
            if enabled && let Some(data) = row.try_get::<Option<&str>, _>(1)? {
                let Value::Object(delta) = decode(data)? else {
                    return Err(INVALID);
                };
                fields.extend(delta);
            }
            if company {
                for k in ["meeting_url", "meeting_id", "meeting_access"] {
                    fields.remove(k);
                }
                fields.insert("meeting_platform".into(), json!("company"));
            }
            let mode = config["mode"].as_str();
            complete &= (!matches!(mode, Some("onsite" | "hybrid")) || config["venue"].is_object())
                && (!matches!(mode, Some("online" | "hybrid"))
                    || config["meeting_platform"] == "company"
                    || config["meeting_url"].as_str().is_some_and(secure_url));
            sessions.push(json!([row.try_get::<&str, _>(0)?, config]));
        }
        complete
    } else if mode == "online" {
        company || secure_url(custom) || secure_url(meeting) || venue.is_some_and(secure_url)
    } else {
        venue.is_some_and(|s| !s.trim_matches(' ').is_empty())
    };
    Ok(
        json!({"zone":zone,"mode":mode,"venue":venue,"readiness_link":custom,"meeting_link":meeting,"company_platform":company,"ready":ready,"sessions":sessions}),
    )
}
pub(super) async fn staffing(
    batch: &mut Batch<'_>,
    run: &str,
    settings: &Value,
    scope: Facts,
) -> Result<(bool, bool)> {
    let mut times = Vec::new();
    let mut assignments = BTreeMap::<String, BTreeSet<String>>::new();
    for row in batch.rows(facts_query!(scope, "select s.id::text,s.starts_at::text,s.ends_at::text,a.lecturer_id::text,s.run_id::text as batch_id from ", "training_slots s
 left join ", "training_staff_slots l on l.run_id=s.run_id and (l.course_session_id is null or l.course_session_id=s.id) and (l.starts_at,l.ends_at)=(s.starts_at,s.ends_at)
 left join ", "training_allocations a on a.job_id=l.job_id and (a.starts_at,a.ends_at)=(s.starts_at,s.ends_at)
 where s.run_id=any($1::text[]::uuid[]) order by s.id limit $2"),run).await?{
 let key:&str=row.try_get(0)?;
 if !assignments.contains_key(key){times.push(format!("{key}:{}:{}",row.try_get::<&str,_>(1)?,row.try_get::<&str,_>(2)?))}
 let people=assignments.entry(key.to_string()).or_default();
 if let Some(person)=row.try_get::<Option<String>,_>(3)?{people.insert(person);}
 }
    if assignments.is_empty() || assignments.values().any(BTreeSet::is_empty) {
        return Ok((false, false));
    }
    let labels = assignments
        .into_iter()
        .map(|(key, ids)| {
            format!(
                "{key}:{{{}}}",
                ids.into_iter().collect::<Vec<_>>().join(",")
            )
        })
        .collect::<Vec<_>>();
    Ok((
        true,
        settings["confirmed_schedule"] == fingerprint(&times.join("|"))
            && settings["confirmed_staffing"] == fingerprint(&labels.join("|")),
    ))
}

pub(super) fn contact_ready(v: &Value) -> bool {
    let field = |name: &str| v[name].as_str().unwrap_or_default();
    reachable(field("name"), field("email"), field("phone"))
}
#[derive(Default)]
struct ContactChoice {
    count: usize,
    own: Option<Value>,
    configured: bool,
    selected: Option<Value>,
    available: Option<Value>,
    ambiguous: bool,
}

impl ContactChoice {
    fn add(&mut self, r: &PgRow) -> Result<()> {
        self.count += 1;
        if self.count > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        if self.own.is_some() {
            return Ok(());
        }
        let key: Option<&str> = r.try_get(0)?;
        let data = json!({"name":r.try_get::<Option<&str>,_>(1)?,"email":r.try_get::<Option<&str>,_>(2)?,"phone":r.try_get::<Option<&str>,_>(3)?});
        if key == r.try_get::<Option<&str>, _>(4)? {
            self.own = Some(data);
        } else if r.try_get::<Option<&str>, _>(5)?.is_some() {
            self.configured = true;
            if key == r.try_get::<Option<&str>, _>(6)? {
                self.selected = Some(data);
            }
        } else if contact_ready(&data) && self.available.replace(data).is_some() {
            self.ambiguous = true;
        }
        Ok(())
    }
    fn resolve(self) -> Value {
        if let Some(data) = self.own {
            data
        } else if self.configured {
            self.selected.unwrap_or_default()
        } else if self.ambiguous {
            Value::Null
        } else {
            self.available.unwrap_or_default()
        }
    }
}

pub(super) async fn contacts(
    db: &mut PgConnection,
    runs: &[&str],
) -> Result<HashMap<String, Value>> {
    let mut choices = HashMap::<String, ContactChoice>::with_capacity(runs.len());
    if !runs.is_empty() {
        let mut stream = sqlx::query("select id::text,name,email,phone,own_id::text,configured::text,default_id::text,run_id::text
            from private.start_contacts where run_id=any($1::text[]::uuid[])").bind(runs).fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let row = row?;
            choices.entry(row.try_get(7)?).or_default().add(&row)?;
        }
    }
    Ok(choices
        .into_iter()
        .map(|(key, choice)| (key, choice.resolve()))
        .collect())
}

pub(super) async fn contact_with(batch: &mut Batch<'_>, run: &str, scope: Facts) -> Result<Value> {
    let mut choice = ContactChoice::default();
    for r in batch.rows(
        facts_query!(
            scope,
            "select id::text,name,email,phone,own_id::text,configured::text,default_id::text,run_id::text as batch_id from ",
            "start_contacts where run_id=any($1::text[]::uuid[]) limit $2"
        ),
        run,
    )
    .await?
    {
        choice.add(&r)?;
    }
    Ok(choice.resolve())
}
