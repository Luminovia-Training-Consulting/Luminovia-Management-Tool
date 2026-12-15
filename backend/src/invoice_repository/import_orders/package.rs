use super::*;
use jiff::Timestamp;
pub(super) fn keys(v: &Value, allowed: &str) -> Result<()> {
    if v.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !allowed.split_whitespace().any(|field| field == k))
    {
        return Err(BAD);
    }
    Ok(())
}
pub(super) fn envelope(p: &Value) -> Result<()> {
    keys(
        p,
        "format version organisation_name course run offer materials",
    )?;
    keys(
        &p["course"],
        "title description syllabus prerequisites exam_required topics planning_budget",
    )?;
    if p["format"] != "luminovia.course"
        || p["version"].as_f64() != Some(1.0)
        || !p["course"]["title"].is_string()
        || !matches!(&p["organisation_name"], Value::Null | Value::String(_))
        || p.get("materials")
            .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
    {
        return Err(BAD);
    }
    Ok(())
}
pub(in crate::invoice_repository) fn location(v: &Value) -> Result<()> {
    let s = v.as_str().ok_or(BAD)?;
    if s.chars().count() > 500
        || s.to_lowercase().contains("www.")
        || s.match_indices("://").any(|(i, _)| {
            s[..i]
                .chars()
                .rev()
                .take_while(|c| c.is_alphanumeric() || matches!(*c, '+' | '.' | '-'))
                .any(char::is_alphabetic)
        })
    {
        return Err(BAD);
    }
    Ok(())
}
// Match the legacy RPC's timestamp grammar. The request service stores
// microseconds, so reject finer precision when inferring a rate quantity.
pub(in crate::invoice_repository) fn instant(v: &Value, strict: bool) -> Result<String> {
    let raw = v.as_str().ok_or(BAD)?;
    if !raw.is_ascii() || raw.len() < 17 || raw.as_bytes()[10] != b'T' {
        return Err(BAD);
    }
    let end = if raw.ends_with('Z') {
        raw.len() - 1
    } else {
        let n = raw.len() - 6;
        if !matches!(raw.as_bytes()[n], b'+' | b'-') || raw.as_bytes()[n + 3] != b':' {
            return Err(BAD);
        }
        n
    };
    if !matches!(end, 16 | 19)
        && (end < 21
            || raw.as_bytes()[19] != b'.'
            || !raw[20..end].bytes().all(|b| b.is_ascii_digit())
            || strict && end > 26)
    {
        return Err(BAD);
    }
    let expanded = if end == 16 {
        format!("{}:00{}", &raw[..16], &raw[16..])
    } else {
        raw.to_owned()
    };
    let t = expanded.parse::<Timestamp>().map_err(|_| BAD)?;
    let ns = t.as_nanosecond();
    let us = ns.div_euclid(1000);
    let tail = ns.rem_euclid(1000);
    let rounded = i64::try_from(us + i128::from(tail > 500 || (tail == 500 && us % 2 != 0)))
        .map_err(|_| BAD)?;
    Ok(utc(Timestamp::from_microsecond(rounded).map_err(|_| BAD)?))
}
pub(super) fn validate(p: &mut Value) -> Result<()> {
    let course = &p["course"];
    if ["description", "syllabus", "prerequisites"]
        .iter()
        .any(|k| course.get(*k).is_some_and(|v| !v.is_string()))
        || course.get("exam_required").is_some_and(|v| !v.is_boolean())
        || !matches!(&course["planning_budget"], Value::Null | Value::Object(_))
    {
        return Err(BAD);
    }
    let inferred = !p["offer"].is_null() && p["offer"]["pricing"].get("total_amount").is_none();
    let r = &mut p["run"];
    if r.is_null() {
        return Ok(());
    }
    keys(
        r,
        "time_zone delivery_type venue teaching_language exam_required sessions",
    )?;
    if !r["time_zone"].is_string()
        || !matches!(r["delivery_type"].as_str(), Some("online" | "onsite"))
        || r.get("exam_required").is_some_and(|v| !v.is_boolean())
        || (!r["teaching_language"].is_null()
            && !matches!(r["teaching_language"].as_str(), Some("de" | "en")))
    {
        return Err(BAD);
    }
    if let Some(v) = r.get("venue") {
        location(v)?;
    }
    let slots = r["sessions"].as_array_mut().ok_or(BAD)?;
    if !(1..=60).contains(&slots.len()) {
        return Err(BAD);
    }
    for s in slots {
        keys(s, "starts_at ends_at")?;
        for k in ["starts_at", "ends_at"] {
            s[k] = json!(instant(&s[k], inferred)?);
        }
    }
    exchange::schedule(&r["sessions"], true)?;
    Ok(())
}
// The previous writer serialized [start, end) ranges in ISO UTC. PostgreSQL
// quotes the endpoints and omits trailing zeroes from fractional seconds.
// Keep the old lock namespace so an in-flight legacy writer still conflicts.
fn lock_time(micros: i64) -> Result<String> {
    let stamp = Timestamp::from_microsecond(micros).map_err(|_| BAD)?;
    let text = stamp.to_string();
    let text = text.strip_suffix('Z').ok_or(INVALID)?.replace('T', " ");
    if let Some(rest) = text.strip_prefix("0000-") {
        return Ok(format!("0001-{rest}+00 BC"));
    }
    Ok(format!("{text}+00"))
}

pub(in crate::invoice_repository) fn batch_key(
    company: Option<&str>,
    kind: &str,
    title: &str,
    slots: &[(i64, i64)],
) -> Result<String> {
    let ranges = slots
        .iter()
        .map(|&(start, end)| {
            Ok(format!(
                r#"["{}","{}")"#,
                lock_time(start)?,
                lock_time(end)?
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let identity = canonical(&json!([company, kind, title, ranges]));
    Ok(format!("course-json-batch:{identity}"))
}

pub(super) async fn batch_lock(db: &mut PgConnection, company: &str, p: &Value) -> Result<Value> {
    let course = &p["course"];
    let offer = &p["offer"];
    let run = &p["run"];
    let kind = if !offer.is_null() {
        "job"
    } else if run.is_null() {
        "course_template"
    } else {
        "course_run"
    };
    let title = offer
        .get("title")
        .unwrap_or(&course["title"])
        .as_str()
        .ok_or(BAD)?;
    let sessions = if run.is_null() {
        json!([])
    } else {
        run["sessions"].clone()
    };
    let slots = exchange::schedule(&sessions, true)?;
    if !(1..=200).contains(&title.trim().chars().count())
        || (kind == "course_template") != slots.is_empty()
    {
        return Err(BAD);
    }
    // schedule() already produced sorted microsecond pairs. Do not normalize
    // the request or its receipt digest when deriving this separate lock key.
    let policy = super::super::text_case::Case::load(db).await?;
    let normalized = policy.lower(title.trim_matches(' '));
    let key = batch_key(Some(company), kind, &normalized, &slots)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text,0))")
        .bind(key)
        .execute(db)
        .await?;
    Ok(
        json!({"key":"item","kind":kind,"organisation_id":company,"title":title,"sessions":sessions}),
    )
}
pub(in crate::invoice_repository) enum TopicScope {
    Company,
    Catalogue,
}

pub(in crate::invoice_repository) async fn topics(
    db: &mut PgConnection,
    items: Option<&Value>,
    scope: TopicScope,
) -> Result<Vec<String>> {
    let Some(items) = items else {
        return Ok(vec![]);
    };
    let list = items.as_array().ok_or(BAD)?;
    if list.len() > 50 {
        return Err(BAD);
    }
    let mut labels = Vec::with_capacity(list.len());
    for item in list {
        keys(item, "kind label_de label_en")?;
        let field = |k: &str, n: usize| -> Result<&str> {
            let text = item[k].as_str().ok_or(BAD)?.trim_matches(' ');
            if !(1..=n).contains(&text.chars().count()) {
                return Err(BAD);
            }
            Ok(text)
        };
        labels.push((
            field("kind", 80)?,
            field("label_de", 200)?,
            field("label_en", 200)?,
        ));
    }
    labels.sort_unstable();
    if labels.is_empty() {
        return Ok(Vec::new());
    }
    if labels.windows(2).any(|w| w[0] == w[1]) {
        return Err(BAD);
    }
    let mut kinds = Vec::with_capacity(labels.len());
    let mut de = Vec::with_capacity(labels.len());
    let mut en = Vec::with_capacity(labels.len());
    for &(kind, german, english) in &labels {
        kinds.push(kind);
        de.push(german);
        en.push(english);
    }
    // One extra row detects overflow. Consecutive ordinals prove every
    // requested topic matched exactly once, including the last entry.
    macro_rules! lookup {
        ($view:literal) => {
            concat!(r#"select i.ord,t.id::text
                from unnest($1::text[],$2::text[],$3::text[]) with ordinality as i(kind,de,en,ord)
                join private."#, $view, r#" t on t.kind collate "C"=i.kind
                and t.label_de collate "C"=i.de and t.label_en collate "C"=i.en
                order by i.ord,t.id limit 51 for share of t"#)
        }
    }
    let statement = match scope {
        TopicScope::Company => lookup!("order_import_topics"),
        TopicScope::Catalogue => lookup!("plan_cat_topics"),
    };
    let found = sqlx::query_as::<_, (i64, String)>(statement)
        .bind(kinds)
        .bind(de)
        .bind(en)
        .fetch_all(db)
        .await?;
    if found.len() != labels.len() {
        return Err(BAD);
    }
    let mut ids = Vec::with_capacity(found.len());
    for (ord, id) in found {
        if ord != ids.len() as i64 + 1 || ids.contains(&id) {
            return Err(BAD);
        }
        ids.push(id);
    }
    Ok(ids)
}
