use super::*;
use std::cmp::Ordering;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobDiscoveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    #[serde(default = "default_filters")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Filters>", optional))]
    p_filters: Filters,
    #[serde(default = "page_size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
    p_cursor: Option<Cursor>,
    #[serde(default, deserialize_with = "card")]
    #[cfg_attr(feature = "ts-bindings", ts(type = "'card'", optional))]
    p_projection: bool,
}
fn default_filters() -> Filters {
    Filters {
        zone: "Europe/Berlin".into(),
        sort: "soonest".into(),
        ..Default::default()
    }
}
fn page_size() -> usize {
    50
}
fn card<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    match String::deserialize(d)?.as_str() {
        "card" => Ok(true),
        _ => Err(serde::de::Error::custom("projection")),
    }
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobDiscoveryCursor"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Cursor {
    id: String,
    number: String,
    text: String,
    fingerprint: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    urgent: bool,
}
struct Key {
    id: String,
    micros: i128,
    text: String,
    urgent: bool,
}
const SCALE: i128 = 1_000_000;
const MISSING: i128 = 100_000_000_000_000_000_000 * SCALE;
fn descending(sort: &str) -> bool {
    matches!(sort, "newest" | "rate_desc" | "total_desc")
}
impl Key {
    fn parse(raw: Cursor, context: &str) -> Result<Self> {
        if raw.fingerprint != context || raw.text.chars().count() > 400 || raw.text.contains('\0') {
            return Err(BAD);
        }
        let n = raw.number.strip_prefix('-').unwrap_or(&raw.number);
        let (whole, frac) = n.split_once('.').unwrap_or((n, "0"));
        if whole.is_empty()
            || whole.len() > 21
            || frac.is_empty()
            || frac.len() > 6
            || !whole
                .bytes()
                .chain(frac.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(BAD);
        }
        let value = whole.parse::<i128>().map_err(|_| BAD)? * SCALE
            + frac.parse::<i128>().map_err(|_| BAD)? * 10i128.pow(6 - frac.len() as u32);
        Ok(Self {
            id: id(&raw.id)?,
            micros: if raw.number.starts_with('-') {
                -value
            } else {
                value
            },
            text: raw.text,
            urgent: raw.urgent,
        })
    }
    fn compare(&self, other: &Self, sort: &str) -> Ordering {
        other.urgent.cmp(&self.urgent).then_with(|| match sort {
            "title" | "customer_asc" | "topic_de_asc" | "topic_en_asc" => {
                (&self.text, &self.id).cmp(&(&other.text, &other.id))
            }
            _ if descending(sort) => (other.micros, &other.id).cmp(&(self.micros, &self.id)),
            _ => (self.micros, &self.id).cmp(&(other.micros, &other.id)),
        })
    }
    fn emit(&self, context: &str) -> Value {
        let value = self.micros.abs();
        let sign = if self.micros < 0 { "-" } else { "" };
        json!({"id":self.id,"number":format!("{sign}{}.{:06}",value/SCALE,value%SCALE),"text":self.text,"urgent":self.urgent,"fingerprint":context})
    }
}

// Merge overlapping busy periods once. Boundary-touching sessions are free.
type Interval = (Timestamp, Timestamp);
pub(super) async fn occupied(db: &mut PgConnection) -> Result<Vec<Interval>> {
    let mut periods: Vec<Interval> = vec![];
    dao::busy(db, |start, end| {
        let span = (stamp(start)?, stamp(end)?);
        if let Some(last) = periods.last_mut().filter(|last| last.1 >= span.0) {
            last.1 = last.1.max(span.1);
        } else {
            periods.push(span)
        }
        Ok(())
    })
    .await?;
    Ok(periods)
}
struct Criteria {
    f: Filters,
    start: Option<Timestamp>,
    end: Option<Timestamp>,
    busy: Vec<Interval>,
    open: bool,
}
impl Criteria {
    async fn new(db: &mut PgConnection, mut f: Filters) -> Result<Self> {
        let zone = TimeZone::get(&f.zone).map_err(|_| BAD)?;
        let boundary = |s: &str, next: bool| -> Result<Option<Timestamp>> {
            if s.is_empty() {
                return Ok(None);
            }
            let d = s.parse::<Date>().map_err(|_| BAD)?;
            Ok(Some(midnight(
                if next {
                    d.tomorrow().map_err(|_| BAD)?
                } else {
                    d
                },
                &zone,
            )?))
        };
        let busy = if f.available_only {
            occupied(db).await?
        } else {
            vec![]
        };
        f.q = f.q.to_lowercase();
        f.customer = f.customer.to_lowercase();
        Ok(Self {
            start: boundary(&f.from, false)?,
            end: boundary(&f.to, true)?,
            busy,
            open: f.available_only || !f.include_history,
            f,
        })
    }
    fn matches(&self, j: &Entry, now: Timestamp) -> Result<bool> {
        let f = &self.f;
        if self.open && !j.open(now)? {
            return Ok(false);
        }
        for (field, expected) in [
            ("currency", &f.currency),
            ("status", &f.status),
            ("rate_unit", &f.unit),
        ] {
            if !expected.is_empty() && expected != j.text(field)? {
                return Ok(false);
            }
        }
        if !f.delivery.is_empty() {
            let mut mode = None;
            for r in &j.slots {
                let base: Option<&str> = r.try_get("mode")?;
                let current = if r.try_get::<Option<bool>, _>("overrides_enabled")? == Some(true) {
                    r.try_get::<Option<&str>, _>("override_mode")?.or(base)
                } else {
                    base
                };
                if let Some(v) = current {
                    if mode.is_some_and(|s| s != v) {
                        mode = Some("mixed");
                        break;
                    }
                    mode = Some(v)
                }
            }
            if mode.unwrap_or(j.text("delivery_type")?) != f.delivery {
                return Ok(false);
            }
        }
        if !f.topic_ids.is_empty() && !j.subjects.iter().any(|t| f.topic_ids.contains(&t.id)) {
            return Ok(false);
        }
        if (self.start.is_some() || self.end.is_some())
            && !j
                .times
                .iter()
                .any(|&(a, b)| self.start.is_none_or(|s| b > s) && self.end.is_none_or(|e| a < e))
        {
            return Ok(false);
        }
        if conflicts(&self.busy, &j.times) {
            return Ok(false);
        }
        let customer = j.optional("customer_name")?;
        if !f.customer.is_empty()
            && !customer.is_some_and(|c| c.to_lowercase().contains(&f.customer))
        {
            return Ok(false);
        }
        if !f.q.is_empty() {
            let mut hay = format!("{} {}", j.text("title")?, j.text("description")?);
            if let Some(c) = customer {
                hay.push_str(&format!(
                    " {c} {}",
                    j.optional("location")?.unwrap_or_default()
                ))
            }
            if !hay.to_lowercase().contains(&f.q)
                && !j.subjects.iter().any(|t| {
                    format!("{} {} {}", t.de, t.en, t.aliases.join(" "))
                        .to_lowercase()
                        .contains(&f.q)
                })
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn rank(&self, j: &Entry) -> Result<Option<Key>> {
        let f = &self.f;
        let duration: i128 = j
            .times
            .iter()
            .map(|(a, b)| i128::from(b.as_microsecond()) - i128::from(a.as_microsecond()))
            .sum();
        let rate = j.fee.map(|b| b.rate);
        let total = j.fee.map(|b| b.total);
        for (value, min, max) in [
            (rate.map(|n| n as f64 / 100.0), f.min_rate, f.max_rate),
            (total.map(|n| n as f64 / 100.0), f.min_total, f.max_total),
            (
                Some(duration as f64 / 3_600_000_000.0),
                f.min_hours,
                f.max_hours,
            ),
        ] {
            if min.is_some_and(|lo| value.is_none_or(|n| n < lo))
                || max.is_some_and(|hi| value.is_none_or(|n| n > hi))
            {
                return Ok(None);
            }
        }
        let price = |n: Option<i64>| {
            n.map(|v| i128::from(v) * 10_000)
                .unwrap_or(if descending(&f.sort) {
                    -MISSING
                } else {
                    MISSING
                })
        };
        let micros = match f.sort.as_str() {
            "oldest" | "newest" => i128::from(stamp(j.text("created_at")?)?.as_microsecond()),
            "soonest" => j
                .times
                .first()
                .map_or(MISSING, |(t, _)| i128::from(t.as_microsecond())),
            "duration_asc" => duration,
            "rate_asc" | "rate_desc" => price(rate),
            "total_asc" | "total_desc" => price(total),
            _ => 0,
        };
        let text = match f.sort.as_str() {
            "customer_asc" => j
                .optional("customer_name")?
                .unwrap_or_default()
                .to_lowercase(),
            "topic_de_asc" | "topic_en_asc" => j
                .subjects
                .iter()
                .map(|s| {
                    if f.sort == "topic_de_asc" {
                        s.de.to_lowercase()
                    } else {
                        s.en.to_lowercase()
                    }
                })
                .min()
                .unwrap_or_default(),
            _ => j.text("title")?.to_lowercase(),
        };
        Ok(Some(Key {
            id: j.key()?.into(),
            micros,
            text,
            urgent: j.text("status")? == "published" && j.optional("urgent_reopened_at")?.is_some(),
        }))
    }
}

pub(in crate::invoice_repository::jobs) async fn search(
    db: &mut PgConnection,
    p: Search,
) -> Result<Value> {
    if !(1..=100).contains(&p.p_limit) {
        return Err(BAD);
    }
    let actor = Viewer::load(db, false).await?;
    let f = p.p_filters.normalized()?;
    let mut filters = json!(&f);
    if let Value::Object(map) = &mut filters {
        for v in map.values_mut() {
            if let Some(n) = v.as_f64().filter(|x| x.fract() == 0.0) {
                *v = json!(n as i64)
            }
        }
    }
    let context = actor.context(&filters)?;
    let after = p.p_cursor.map(|c| Key::parse(c, &context)).transpose()?;
    let criteria = Criteria::new(db, f).await?;
    let sort = &criteria.f.sort;
    let mut ranked = Vec::new();
    for mut j in load(db, None, criteria.open, true).await?.into_values() {
        if !criteria.matches(&j, actor.now)? {
            continue;
        }
        j.quote(&actor)?;
        if let Some(key) = criteria.rank(&j)?
            && after.as_ref().is_none_or(|k| key.compare(k, sort).is_gt())
        {
            ranked.push((key, j))
        }
    }
    let more = ranked.len() > p.p_limit;
    let compare = |a: &(Key, Entry), b: &(Key, Entry)| a.0.compare(&b.0, sort);
    if more {
        ranked.select_nth_unstable_by(p.p_limit, compare);
        ranked.truncate(p.p_limit)
    }
    ranked.sort_unstable_by(compare);
    let cursor = ranked.last().filter(|_| more).map(|p| p.0.emit(&context));
    let keys: Vec<_> = ranked.iter().map(|(k, _)| k.id.clone()).collect();
    let mut delivery = summaries(db, &keys).await?;
    let mut items = Vec::with_capacity(keys.len());
    for (k, j) in ranked {
        items.push(j.render(p.p_projection, delivery.remove(&k.id).ok_or(DENIED)?)?)
    }
    Ok(
        json!({"items":items,"next_cursor":cursor,"has_more":more,"as_of":utc(actor.now),"filters":filters}),
    )
}

pub(super) fn conflicts(busy: &[Interval], times: &[Interval]) -> bool {
    !busy.is_empty()
        && times.iter().any(|&(start, end)| {
            let i = busy.partition_point(|p| p.1 <= start);
            busy.get(i).is_some_and(|p| p.0 < end)
        })
}
