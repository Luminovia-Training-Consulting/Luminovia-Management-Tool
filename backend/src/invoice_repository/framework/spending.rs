//! Currency-specific totals in minor units. A request represents one course,
//! even if several lecturers have accepted positions on the same job.
use super::{
    super::{
        pricing::money,
        records::{cents, instant},
    },
    commercial::Window,
    *,
};
use jiff::ToSpan;

#[derive(Default)]
struct Totals {
    requested: usize,
    published: usize,
    assigned: usize,
    gross: i128,
    accepted: i128,
    teachers: BTreeMap<String, String>,
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<&'a str> {
    Ok(row.try_get(name)?)
}
fn amount(row: &PgRow, key: &str) -> Result<Option<i128>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(|s| cents(s).map(i128::from))
        .transpose()
}
fn internal(row: &PgRow) -> Result<bool> {
    Ok(row.try_get::<bool, _>("internal")? && amount(row, "requested")? == Some(0))
}
fn price(row: &PgRow) -> Result<Option<i128>> {
    let capacity = row.try_get::<Option<i32>, _>("capacity")?.unwrap_or(1);
    let price = match amount(row, "gross_total_amount")? {
        Some(fee) => Some(fee),
        None => amount(row, "requested")?,
    };
    Ok(price.map(|n| n * i128::from(capacity)))
}
pub(super) async fn summary(db: &mut PgConnection) -> Result<Value> {
    let companies = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select id::text,name from private.spend_companies order by name,id limit $1",
        )
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let claims=bounded(sqlx::query("select organisation_id::text,currency,job_id::text,gross_total_amount::text,teacher::text,display_name
        from private.spend_claims limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut accepted = BTreeMap::<(&str, &str, &str), i128>::new();
    let mut groups = BTreeMap::<&str, BTreeMap<&str, Totals>>::new();
    for claim in &claims {
        let org = text(claim, "organisation_id")?;
        let currency = text(claim, "currency")?;
        *accepted
            .entry((org, currency, text(claim, "job_id")?))
            .or_default() += i128::from(cents(text(claim, "gross_total_amount")?)?);
        groups
            .entry(org)
            .or_default()
            .entry(currency)
            .or_default()
            .teachers
            .insert(
                text(claim, "teacher")?.into(),
                text(claim, "display_name")?.into(),
            );
    }
    let entries=bounded(sqlx::query("select organisation_id::text,currency,job_id::text,status::text,job_status::text,
        internal,requested,gross_total_amount::text,capacity::int from private.spend_requests
        union all select organisation_id::text,currency,job_id::text,null,status::text,false,null,gross_total_amount::text,capacity::int
        from private.spend_offers limit $1").bind(LIMIT).fetch_all(db).await?)?;
    for entry in &entries {
        let status = entry.try_get::<Option<&str>, _>("status")?;
        if status == Some("cancelled") || internal(entry)? {
            continue;
        }
        let org = text(entry, "organisation_id")?;
        let currency = text(entry, "currency")?;
        let group = groups.entry(org).or_default().entry(currency).or_default();
        group.requested += 1;
        group.gross += price(entry)?.unwrap_or_default();
        let job = entry.try_get::<Option<&str>, _>("job_id")?;
        let state = if job.is_some() {
            entry.try_get::<Option<&str>, _>("job_status")?
        } else {
            status
        };
        if matches!(state, Some("published" | "filled")) {
            group.published += 1
        }
        if let Some(total) = job.and_then(|key| accepted.get(&(org, currency, key))) {
            group.assigned += 1;
            group.accepted += total;
        }
    }
    let mut output = Vec::new();
    for (id, name) in companies {
        for (currency, t) in groups.remove(id.as_str()).unwrap_or_default() {
            if t.requested == 0 {
                continue;
            }
            let teachers = t
                .teachers
                .into_iter()
                .map(|(key, label)| json!({"id":key,"display_name":label}))
                .collect::<Vec<_>>();
            output.push(json!({"organisation_id":id,"organisation_name":name,"currency":currency,
                "request_count":t.requested,"published_count":t.published,"assigned_count":t.assigned,
                "gross_total_amount":money(t.gross)?,"gross_assigned_amount":money(t.accepted)?,"teachers":teachers}));
        }
    }
    Ok(Value::Array(output))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Period {
    p_organisation_id: Option<String>,
    p_as_of: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    p_organisation_id: Option<String>,
    p_request_id: Option<String>,
}
struct Calendar {
    zone: TimeZone,
    first: Date,
    after: Date,
    months: BTreeMap<(String, Date), (i128, usize)>,
}
pub(super) async fn monthly(db: &mut PgConnection, period: Period, page: Window) -> Result<Value> {
    let at = period.p_as_of.parse::<Timestamp>().map_err(|_| BAD)?;
    if !(1900..2200).contains(&TimeZone::UTC.to_datetime(at).year()) {
        return Err(BAD);
    }
    if let Some(ref id) = period.p_organisation_id {
        parse_uuid_bytes(id).map_err(|_| BAD)?;
    }
    let members = bounded(
        sqlx::query_as::<_, (String, String, String)>(
            "select id::text,name,time_zone from private.spend_members
        where $1::text is null or id=$1::text::uuid order by name,id limit $2",
        )
        .bind(period.p_organisation_id)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    if members.is_empty() {
        return Err(DENIED);
    }
    let mut calendars = BTreeMap::new();
    let mut start = Date::MAX;
    let mut end = Date::MIN;
    for (id, _, name) in &members {
        let zone = TimeZone::get(name).map_err(|_| ReadError::Invalid)?;
        let current = zone.to_datetime(at).date().first_of_month();
        let first = current.checked_sub(11.months()).map_err(|_| BAD)?;
        let after = current.checked_add(1.month()).map_err(|_| BAD)?;
        start = start.min(first);
        end = end.max(after);
        calendars.insert(
            id.as_str(),
            Calendar {
                zone,
                first,
                after,
                months: BTreeMap::new(),
            },
        );
    }
    // A one-day margin covers both UTC offset directions. Only the local
    // calendar decides inclusion, including a skipped or repeated midnight.
    let rows=bounded(sqlx::query("select organisation_id::text,currency,accepted_at::text,gross_total_amount::text
        from private.spend_ledger where organisation_id=any($1::text[]::uuid[]) and accepted_at >= $2::text::timestamptz
        and accepted_at < $3::text::timestamptz limit $4")
        .bind(calendars.keys().copied().collect::<Vec<_>>())
        .bind(format!("{}T00:00:00Z",start.yesterday().map_err(|_|BAD)?))
        .bind(format!("{}T00:00:00Z",end.tomorrow().map_err(|_|BAD)?)).bind(LIMIT).fetch_all(db).await?)?;
    for row in rows {
        let calendar = calendars
            .get_mut(text(&row, "organisation_id")?)
            .ok_or(DENIED)?;
        let month = calendar
            .zone
            .to_datetime(stamp(text(&row, "accepted_at")?)?)
            .date()
            .first_of_month();
        if month < calendar.first || month >= calendar.after {
            continue;
        }
        let total = calendar
            .months
            .entry((row.try_get("currency")?, month))
            .or_default();
        total.0 += i128::from(cents(text(&row, "gross_total_amount")?)?);
        total.1 += 1;
    }
    let mut output = Vec::new();
    let mut skip = page.offset;
    for (id, name, zone) in &members {
        let calendar = calendars.remove(id.as_str()).ok_or(DENIED)?;
        for ((currency, month), (gross, count)) in calendar.months {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            output.push(json!({"organisation_id":id,"organisation_name":name,"time_zone":zone,
                "currency":currency,"month_start":month.to_string(),"gross_amount":money(gross)?,"claim_count":count}));
            if output.len() as i64 == page.limit {
                return Ok(Value::Array(output));
            }
        }
    }
    Ok(Value::Array(output))
}
pub(super) async fn requests(db: &mut PgConnection, filter: Filter) -> Result<Value> {
    for key in [&filter.p_organisation_id, &filter.p_request_id]
        .into_iter()
        .flatten()
    {
        parse_uuid_bytes(key).map_err(|_| BAD)?;
    }
    let rows=sqlx::query("select r.id::text,r.organisation_id::text,o.name,r.payload::text,r.status::text,r.job_id::text,
        r.job_status::text,r.internal,r.requested,r.gross_amount::text,r.gross_total_amount::text,r.capacity::int,r.created_at::text
        from private.spend_requests r join private.spend_companies o on o.id=r.organisation_id
        where ($1::text is null or r.organisation_id=$1::text::uuid) and ($2::text is null or r.id=$2::text::uuid)
        order by r.created_at desc,r.id limit 500").bind(filter.p_organisation_id).bind(filter.p_request_id).fetch_all(&mut *db).await?;
    let mut jobs = Vec::new();
    for row in &rows {
        if let Some(id) = row.try_get::<Option<&str>, _>("job_id")? {
            jobs.push(id)
        }
    }
    let mut teachers = BTreeMap::<String, Vec<(String, String)>>::new();
    if !jobs.is_empty() {
        let people = bounded(
            sqlx::query_as::<_, (String, String, String)>(
                "select job_id::text,teacher::text,display_name from private.spend_teachers
            where job_id=any($1::text[]::uuid[]) order by job_id,created_at,id limit $2",
            )
            .bind(jobs)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
        )?;
        for (job, id, name) in people {
            teachers.entry(job).or_default().push((name, id));
        }
    }
    let mut values = Vec::with_capacity(rows.len());
    for r in rows {
        let payload: Value =
            serde_json::from_str(text(&r, "payload")?).map_err(|_| ReadError::Invalid)?;
        let job = r.try_get::<Option<&str>, _>("job_id")?;
        let mut assigned = job
            .and_then(|id| teachers.get(id))
            .map(|list| list.iter().collect::<Vec<_>>())
            .unwrap_or_default();
        let first = assigned.first().copied();
        let status = if first.is_some() {
            "assigned"
        } else if r.try_get::<Option<&str>, _>("job_status")? == Some("draft") {
            "submitted"
        } else {
            text(&r, "status")?
        };
        assigned.sort_unstable();
        let people = assigned
            .into_iter()
            .map(|(name, id)| json!({"id":id,"display_name":name}))
            .collect::<Vec<_>>();
        let mut item = json!({"id":text(&r,"id")?,"organisation_id":text(&r,"organisation_id")?,"organisation_name":text(&r,"name")?,
            "status":status,"job_id":job,"assigned_lecturer_id":first.map(|p|&p.1),"assigned_lecturer_name":first.map(|p|&p.0),
            "assigned_lecturers":people,"created_at":instant(text(&r,"created_at")?)?,"gross_amount":null,"gross_total_amount":null});
        for key in [
            "title",
            "description",
            "delivery_type",
            "location",
            "time_zone",
            "currency",
            "rate_unit",
            "sessions",
            "topic_ids",
        ] {
            item[key] = payload[key].clone()
        }
        if !internal(&r)? {
            item["gross_amount"] = match amount(&r, "gross_amount")? {
                Some(fee) => money(fee)?,
                None => match &payload["gross_amount"] {
                    Value::String(s) => money(i128::from(cents(s)?))?,
                    Value::Number(_) | Value::Null => payload["gross_amount"].clone(),
                    _ => return Err(ReadError::Invalid),
                },
            };
            item["gross_total_amount"] = price(&r)?.map(money).transpose()?.unwrap_or(Value::Null);
        }
        values.push(item);
    }
    Ok(Value::Array(values))
}
