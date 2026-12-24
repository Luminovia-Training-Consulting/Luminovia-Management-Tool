//! Course JSON review. Fetch authorised metadata once per entity kind and
//! load schedules only for the matching titles. Parallel groups stay distinct.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
pub const BATCH: &str = "/rest/v1/rpc/course_json_batch_existing";
mod dao;
pub(crate) mod intake;
mod portable_dao;
mod publication_dao;
pub use intake::{filled_job_activity_hooks, filled_job_statement, import_template_activity_hooks};
pub(crate) mod portable;
pub(crate) mod publication;
mod wire_read_dao;
const PUBLICATION: &str = "/rest/v1/rpc/course_offer_publication_preview";
const EXPORT: &str = "/rest/v1/rpc/course_json_export";
const MARKET: &str = "/rest/v1/rpc/course_json_marketplace_lecturer_candidates";
const PEOPLE: &str = "/rest/v1/rpc/course_json_lecturer_candidates";
pub const EXCHANGE_ROUTES: &[&str] = &[BATCH, PEOPLE, EXPORT, PUBLICATION, MARKET];
fn default_limit() -> usize {
    30
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CourseJsonLecturerCandidatesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct People {
    p_roster_organisation_ids: Vec<String>,
    p_marketplace_organisation_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CourseJsonMarketplaceLecturerCandidatesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Market {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Vec<String>>", optional))]
    p_organisation_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub(crate) struct CourseJsonExistingCandidate {
    pub key: String,
    pub kind: String,
    pub organisation_id: Option<String>,
    pub title: String,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "Array<{ starts_at: string; ends_at: string }>")
    )]
    pub sessions: Vec<Value>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonBatchExistingInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Batch {
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "Array<CourseJsonExistingCandidate>")
    )]
    p_items: Vec<Value>,
}
enum Query {
    Market(Market),
    Publication(publication::Request),
    Export(portable::Request),
    People(People),
    Batch(Batch),
}
pub struct ExchangeRequest(Query);
#[cfg(test)]
#[test]
fn marketplace_candidates_use_openapi_defaults_only_for_omitted_fields() {
    let Some(ExchangeRequest(Query::Market(args))) = ExchangeRequest::parse(MARKET, b"{}") else {
        panic!("marketplace lookup accepts an empty object");
    };
    assert!(args.p_organisation_ids.is_empty());
    assert!(args.p_search.is_empty());
    assert_eq!(args.p_limit, 30);
    assert!(ExchangeRequest::parse(MARKET, br#"{"p_limit":null}"#).is_none());
    assert!(ExchangeRequest::parse(MARKET, br#"{"p_organisation_ids":null}"#).is_none());
    assert!(ExchangeRequest::parse(PEOPLE, b"{}").is_none());
}

impl ExchangeRequest {
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        Some(Self(match path {
            MARKET => Query::Market(arguments(body)?),
            PUBLICATION => Query::Publication(arguments(body)?),
            EXPORT => Query::Export(arguments(body)?),
            PEOPLE => Query::People(arguments(body)?),
            BATCH => Query::Batch(arguments(body)?),
            _ => return None,
        }))
    }
}

fn destinations(ids: Vec<String>) -> Result<BTreeSet<String>> {
    if ids.len() > 120 {
        return Err(BAD);
    }
    ids.into_iter()
        .map(|id| {
            parse_uuid_bytes(&id).map_err(|_| BAD)?;
            Ok(id.to_ascii_lowercase())
        })
        .collect()
}
async fn people(db: &mut PgConnection, p: People) -> Result<Value> {
    if p.p_search.chars().count() > 120 || !(1..=50).contains(&p.p_limit) {
        return Err(BAD);
    }
    let search = p.p_search.trim().to_lowercase();
    let roster = destinations(p.p_roster_organisation_ids)?;
    let market = destinations(p.p_marketplace_organisation_ids)?;
    let all = roster.union(&market).cloned().collect::<Vec<_>>();
    if all.len() > 120 {
        return Err(BAD);
    }
    let mut admitted = BTreeMap::<String, BTreeSet<String>>::new();
    let mut blocked = BTreeSet::<String>::new();
    if !all.is_empty() {
        let found = crate::invoice_repository::projection_dao::exchange_clients_for_many_id(&all)
            .scalar_all::<String>(&mut *db)
            .await?;
        if found.len() != all.len() {
            return Err(BAD);
        }
        if !roster.is_empty() {
            for (id,org) in bounded(crate::invoice_repository::projection_dao::exchange_roster_bounded_by_organisation_id(&roster.iter().cloned().collect::<Vec<_>>()).record_all::<(String,String)>(&mut *db).await?)?{
                admitted.entry(id).or_default().insert(org);
            }
        }
        if !market.is_empty() {
            blocked.extend(bounded(crate::invoice_repository::projection_dao::exchange_blocks_bounded_by_organisation_id(&market.iter().cloned().collect::<Vec<_>>()).scalar_all::<String>(&mut *db).await?)?);
        }
    }
    let mut rows = bounded(wire_read_dao::teachers(db, LIMIT).await?)?;
    rows.retain(|(id, name)| {
        let name = name.trim();
        (1..=200).contains(&name.chars().count())
            && name.to_lowercase().contains(&search)
            && !blocked.contains(id)
            && (roster.is_empty() || admitted.get(id) == Some(&roster))
    });
    // The limit applies after all filters. A mixed roster search must not
    // lose a qualified person just because the first page was too short.
    rows.sort_by(|(a, x), (b, y)| x.trim().cmp(y.trim()).then_with(|| a.cmp(b)));
    Ok(Value::Array(
        rows.into_iter()
            .take(p.p_limit)
            .map(|(id, name)| json!({"id":id,"display_name":name.trim()}))
            .collect(),
    ))
}

type Schedule = Vec<(i64, i64)>;
#[derive(PartialOrd, Ord, PartialEq, Eq, Clone)]
struct Key {
    kind: String,
    company: Option<String>,
    title: String,
}
fn title(raw: &str) -> String {
    raw.trim().to_lowercase()
}
fn time(s: &str) -> Result<i64> {
    // Require explicit offset. Normalize minute-only input before parsing.
    if !s.is_ascii() || s.as_bytes().get(10) != Some(&b'T') || s.len() < 17 {
        return Err(BAD);
    }
    let offset = if s.ends_with('Z') {
        s.len() - 1
    } else {
        s.len() - 6
    };
    if offset < 16
        || (offset != s.len() - 1
            && (!matches!(s.as_bytes()[offset], b'+' | b'-') || s.as_bytes()[offset + 3] != b':'))
    {
        return Err(BAD);
    }
    let full = if offset == 16 {
        format!("{}:00{}", &s[..16], &s[16..])
    } else {
        s.to_owned()
    };
    let instant = full.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    let n = instant.as_nanosecond();
    let us = n.div_euclid(1000);
    let tail = n.rem_euclid(1000);
    i64::try_from(us + i128::from(tail > 500 || (tail == 500 && us % 2 != 0))).map_err(|_| BAD)
}
pub(super) fn schedule(v: &Value, strict: bool) -> Result<Schedule> {
    let rows = v.as_array().ok_or(BAD)?;
    if rows.len() > 60 {
        return Err(BAD);
    }
    let mut slots = Vec::with_capacity(rows.len());
    for r in rows {
        if strict && r.as_object().ok_or(BAD)?.len() != 2 {
            return Err(BAD);
        }
        let a = time(r["starts_at"].as_str().ok_or(BAD)?)?;
        let b = time(r["ends_at"].as_str().ok_or(BAD)?)?;
        if b <= a {
            return Err(BAD);
        }
        slots.push((a, b));
    }
    slots.sort_unstable();
    Ok(slots)
}
pub(super) struct Review {
    display_limit: usize,
    requests: BTreeMap<Key, BTreeMap<Schedule, Vec<String>>>,
    results: BTreeMap<String, Vec<Value>>,
}
impl Review {
    fn new(batch: Batch, staff: bool, jobs: bool, clients: &BTreeSet<String>) -> Result<Self> {
        let mut review = Self {
            display_limit: 8,
            requests: BTreeMap::new(),
            results: BTreeMap::new(),
        };
        if batch.p_items.len() > 240 {
            return Err(BAD);
        }
        for v in batch.p_items {
            if v.as_object().ok_or(BAD)?.len() != 5 {
                return Err(BAD);
            }
            let item: CourseJsonExistingCandidate = serde_json::from_value(v).map_err(|_| BAD)?;
            let token = item.key.as_str();
            let kind = item.kind.as_str();
            let title = title(&item.title);
            let company = match item.organisation_id {
                None => None,
                Some(id) => {
                    parse_uuid_bytes(&id).map_err(|_| BAD)?;
                    Some(id.to_ascii_lowercase())
                }
            };
            let own = company.as_ref().is_some_and(|id| clients.contains(id));
            if !own && (!staff || (kind == "job" && !jobs)) {
                return Err(ReadError::Denied);
            }
            let slots = schedule(&Value::Array(item.sessions), true)?;
            if !(1..=120).contains(&token.len())
                || !token
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b":_-".contains(&c))
                || !matches!(kind, "course_run" | "job" | "course_template")
                || (kind == "course_template") != slots.is_empty()
                || !(1..=200).contains(&title.chars().count())
                || review.results.insert(token.into(), Vec::new()).is_some()
            {
                return Err(BAD);
            }
            let key = Key {
                kind: kind.into(),
                company,
                title,
            };
            review
                .requests
                .entry(key)
                .or_default()
                .entry(slots)
                .or_default()
                .push(token.into());
        }
        Ok(review)
    }
    fn record(&mut self, key: &Key, slots: &Schedule, kind: &str, id: &str, label: &str) {
        if let Some(keys) = self.requests.get(key).and_then(|q| q.get(slots)) {
            for token in keys {
                if let Some(list) = self.results.get_mut(token)
                    && list.len() < self.display_limit
                {
                    list.push(json!({"id":id,"label":label,"kind":kind}));
                }
            }
        }
    }
    async fn label_assignees(&mut self, db: &mut PgConnection) -> Result<()> {
        let ids = self
            .results
            .values()
            .flatten()
            .filter(|v| v["kind"] == "job")
            .filter_map(|v| v["id"].as_str())
            .collect::<BTreeSet<_>>();
        if ids.is_empty() {
            return Ok(());
        }
        let rows = bounded(
            crate::invoice_repository::projection_dao::exchange_labels_bounded_by_id(
                &ids.into_iter().collect::<Vec<_>>(),
            )
            .record_all::<(String, Option<String>)>(db)
            .await?,
        )?;
        let mut names = BTreeMap::new();
        for (key, name) in rows {
            names.entry(key).and_modify(|v| *v = None).or_insert(name);
        }
        for item in self.results.values_mut().flatten() {
            if item["kind"] == "job"
                && let Some(Some(name)) = names.get(item["id"].as_str().ok_or(BAD)?)
                && !name.trim().is_empty()
            {
                item["label"] = json!(format!(
                    "{} · {}",
                    item["label"].as_str().ok_or(BAD)?,
                    name.trim()
                ));
            }
        }
        Ok(())
    }
    async fn match_kind(&mut self, db: &mut PgConnection, kind: &str) -> Result<()> {
        let requested = if kind == "client_request" {
            "job"
        } else {
            kind
        };
        let companies = self
            .requests
            .keys()
            .filter(|k| k.kind == requested)
            .map(|k| k.company.clone())
            .collect::<BTreeSet<_>>();
        let unowned = companies.contains(&None);
        let ids = companies.into_iter().flatten().collect::<Vec<_>>();
        if ids.is_empty() && (!unowned || requested == "job") {
            return Ok(());
        }
        // A full schedule match must contain the requested first start. Use
        // it as an index key, then compare every end, repeated slot and title
        // in Rust. Never truncate unrelated titles at the match limit.
        let starts = self
            .requests
            .iter()
            .filter(|(key, _)| key.kind == requested)
            .flat_map(|(_, schedules)| schedules.keys())
            .filter_map(|s| s.first().map(|slot| slot.0))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|us| {
                jiff::Timestamp::from_microsecond(us)
                    .map(|t| t.to_string())
                    .map_err(|_| BAD)
            })
            .collect::<Result<Vec<_>>>()?;
        let titles = self
            .requests
            .keys()
            .filter(|k| k.kind == requested)
            .map(|k| k.title.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let Some(mut rows) = dao::candidates(db, kind, ids, unowned, starts, titles)? else {
            return Ok(());
        };
        let mut need = BTreeMap::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (id, label, company) = row?;
            let key = Key {
                kind: requested.into(),
                company,
                title: title(&label),
            };
            if !self.requests.contains_key(&key) {
                continue;
            }
            if kind == "course_template" {
                self.record(&key, &vec![], kind, &id, &label);
            } else {
                need.insert(id, (key, label));
                if need.len() > MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
            }
        }
        drop(rows);
        if need.is_empty() {
            return Ok(());
        }
        let needed_ids = need.keys().cloned().collect::<Vec<_>>();
        if kind == "client_request" {
            // Do not transfer submitted lesson plans for unrelated requests.
            let mut pending = wire_read_dao::request_sessions(db, &needed_ids);
            while let Some(row) = std::future::poll_fn(|cx| pending.as_mut().poll_next(cx)).await {
                let (id, raw) = row?;
                let (key, label) = need.get(&id).ok_or(ReadError::Invalid)?;
                if let Some(slots) = raw
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .and_then(|v| schedule(&v, false).ok())
                {
                    self.record(key, &slots, kind, &id, label);
                }
            }
            return Ok(());
        }
        let slots = bounded(dao::slots(db, &needed_ids, kind == "job").await?)?;
        let mut times = BTreeMap::<String, Schedule>::new();
        for (id, start, end) in slots {
            times.entry(id).or_default().push((
                stamp(&start)?.as_microsecond(),
                stamp(&end)?.as_microsecond(),
            ));
        }
        for (id, (key, label)) in need {
            if let Some(schedule) = times.get(&id) {
                self.record(&key, schedule, kind, &id, &label)
            }
        }
        Ok(())
    }
}
impl InvoiceRepository {
    pub async fn exchange(
        &self,
        session: InvoiceSession,
        request: ExchangeRequest,
    ) -> Result<Vec<u8>> {
        let path = match &request.0 {
            Query::Market(_) => "/rpc/course_json_marketplace_lecturer_candidates",
            Query::Publication(_) => "/rpc/course_offer_publication_preview",
            Query::Export(_) => "/rpc/course_json_export",
            Query::Batch(_) => "/rpc/course_json_batch_existing",
            Query::People(_) => "/rpc/course_json_lecturer_candidates",
        };
        let mut tx = self.scoped(&session, false, path).await?;
        let scope = crate::invoice_repository::projection_dao::exchange_scope()
            .row_optional(&mut tx)
            .await?
            .ok_or(ReadError::Denied)?;
        let staff = scope.try_get::<bool, _>("staff")?;
        let jobs = scope.try_get::<bool, _>("jobs")?;
        let result = match request.0 {
            Query::Market(args) if staff && jobs => {
                people(
                    &mut tx,
                    People {
                        p_roster_organisation_ids: vec![],
                        p_marketplace_organisation_ids: args.p_organisation_ids,
                        p_search: args.p_search,
                        p_limit: args.p_limit,
                    },
                )
                .await?
            }
            Query::Publication(args) if jobs => publication::preview(&mut tx, args).await?,
            Query::Export(args) if staff => portable::export(&mut tx, args).await?,
            Query::People(p) if staff && jobs => people(&mut tx, p).await?,
            Query::Batch(batch) if staff || scope.try_get::<bool, _>("client")? => {
                let companies = bounded(
                    crate::invoice_repository::projection_dao::dashboard_memberships_bounded()
                        .scalar_all::<String>(&mut tx)
                        .await?,
                )?
                .into_iter()
                .collect::<BTreeSet<_>>();
                let mut review = Review::new(batch, staff, jobs, &companies)?;
                for kind in ["course_template", "course_run", "client_request", "job"] {
                    if kind != "client_request" || !companies.is_empty() {
                        review.match_kind(&mut tx, kind).await?;
                    }
                }
                if staff && jobs {
                    review.label_assignees(&mut tx).await?;
                }
                json!(review.results)
            }
            _ => return Err(ReadError::Denied),
        };
        tx.commit().await?;
        serde_json::to_vec(&result).map_err(|_| ReadError::Invalid)
    }
}
pub(super) async fn company_match(
    db: &mut PgConnection,
    company: &str,
    item: Value,
) -> Result<bool> {
    let mut review = Review::new(
        Batch {
            p_items: vec![item],
        },
        false,
        false,
        &BTreeSet::from([company.to_owned()]),
    )?;
    for kind in ["course_template", "course_run", "client_request", "job"] {
        review.match_kind(db, kind).await?;
    }
    Ok(review.results.values().any(|items| !items.is_empty()))
}

/// Use the same normalized slots, company and title for the write lock and
/// the duplicate check. Lock order must agree with concurrent older writers.
pub(super) async fn lock_candidates(
    db: &mut PgConnection,
    company: Option<&str>,
    payload: &Value,
) -> Result<Review> {
    let offer = &payload["offer"];
    let title = &payload["course"]["title"];
    let run = &payload["run"];
    let sessions = if run.is_null() {
        json!([])
    } else {
        run["sessions"].clone()
    };
    let mut items = Vec::new();
    let mut add = |kind: &str, label: &Value| {
        items.push(json!({"kind":kind,"key":kind,"organisation_id":company,"title":label,"sessions":sessions}));
    };
    if run.is_null() {
        add("course_template", title);
    } else if offer.is_null() || offer["linked_course"] == true {
        add("course_run", title);
    }
    if !offer.is_null() {
        add("job", offer.get("title").unwrap_or(title));
    }
    let policy = super::text_case::Case::load(db).await?;
    let slots = schedule(&sessions, true)?;
    let mut keys = Vec::with_capacity(items.len());
    for item in &items {
        let label = policy.lower(item["title"].as_str().ok_or(BAD)?.trim_matches(' '));
        keys.push(super::import_orders::package::batch_key(
            company,
            item["kind"].as_str().ok_or(BAD)?,
            &label,
            &slots,
        )?);
    }
    let mut review = Review::new(Batch { p_items: items }, true, true, &BTreeSet::new())?;
    // The UI preview is capped at eight. A ninth assignment by the same
    // lecturer must still prevent an accidental second booking.
    review.display_limit = MAX_PAYMENTS;
    let mut locks = dao::lock_keys(db, keys).await?;
    locks.sort_unstable();
    locks.dedup();
    for lock in locks {
        crate::invoice_repository::context_dao::Lock::number(lock)
            .acquire(&mut *db)
            .await?;
    }
    Ok(review)
}

pub(super) async fn check_candidates(
    db: &mut PgConnection,
    mut review: Review,
    copy: bool,
    teacher: &Value,
) -> std::result::Result<(), intake::Failure> {
    for kind in ["course_template", "course_run", "job", "client_request"] {
        review.match_kind(db, kind).await?;
    }
    if review.results.values().all(Vec::is_empty) {
        return Ok(());
    }
    let duplicate = intake::Failure::Conflict("course_json_existing_match");
    if !copy {
        return Err(duplicate);
    }
    if teacher.is_null() {
        return Ok(());
    }
    let mut jobs = Vec::new();
    let mut runs = Vec::new();
    for item in review.results.values().flatten() {
        let id = item["id"].as_str().ok_or(BAD)?;
        match item["kind"].as_str() {
            Some("job") => jobs.push(id),
            Some("course_run") => runs.push(id),
            _ => {}
        }
    }
    let account = teacher["account_id"].as_str();
    let name = teacher["display_name"]
        .as_str()
        .ok_or(BAD)?
        .trim_matches(' ');
    if wire_read_dao::assigned(db, &jobs, &runs, account, name).await? {
        return Err(duplicate);
    }
    Ok(())
}
