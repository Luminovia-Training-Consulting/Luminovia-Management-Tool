//! The page, total, attention badge and mark command all use the same
//! per-resource authorization rules and transaction snapshot.
use super::{
    super::{parse_uuid_bytes, period::stamp, records::instant},
    *,
};
use std::collections::BTreeSet;
const DENIED: ReadError = ReadError::Denied;
const CHUNK: usize = 512;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "NotificationInboxInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_unread_only: bool,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default, deserialize_with = "number")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_limit: Option<u16>,
    #[serde(default, deserialize_with = "number")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_window_pages: Option<u16>,
}
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<u16>, D::Error> {
    u16::deserialize(d).map(Some)
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MarkNotificationsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Mark {
    p_ids: Option<Vec<String>>,
    p_all_before: Option<String>,
    #[serde(default = "yes")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_read: bool,
}
fn key(id: String) -> Result<String> {
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    Ok(id.to_ascii_lowercase())
}
fn timestamp(s: String) -> Result<Timestamp> {
    s.parse().map_err(|_| BAD)
}
struct Scope {
    actor: String,
    en: bool,
    dedicated: bool,
    participant: bool,
    at: Timestamp,
}
impl Scope {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        let (edition, participant, actor, locale): (String, bool, String, String) =
            crate::invoice_repository::projection_dao::notice_actor()
                .record_optional(db)
                .await?
                .ok_or(DENIED)?;
        Ok(Self {
            actor,
            en: locale == "en",
            dedicated: edition != "internal",
            participant,
            at: Timestamp::now(),
        })
    }
}
struct Notice {
    id: String,
    kind: String,
    resource: Option<String>,
    created: Timestamp,
    read: Option<String>,
}
impl Notice {
    fn urgent(&self, item: &Value) -> bool {
        matches!(
            self.kind.as_str(),
            "claim_confirmed"
                | "claim_cancelled"
                | "contract_available"
                | "substitution_proposed"
                | "substitution_closed"
                | "task_assigned"
                | "timesheet_reviewed"
                | "course_attendance_updated"
                | "course_completion_issued"
                | "course_completion_revoked"
        ) || (self.kind == "portal_announcement" && item["href"].is_string())
    }
    fn render(&self, mut target: Value) -> Value {
        target["id"] = json!(self.id);
        target["kind"] = json!(self.kind);
        target["read_at"] = json!(self.read);
        target["created_at"] = json!(utc(self.created));
        target
    }
}
mod scan_dao;
type Cursor = (Timestamp, String);
struct Scan {
    cursor: Option<Cursor>,
    until: Option<Timestamp>,
    ids: Option<Vec<String>>,
    unread: bool,
    before: Option<Cursor>,
}
impl Scan {
    async fn next(&mut self, db: &mut PgConnection, size: usize) -> Result<Vec<Notice>> {
        let rows = scan_dao::next(db, self, size).await?;
        let mut batch = Vec::with_capacity(rows.len());
        for row in rows {
            batch.push(Notice {
                id: row.try_get("id")?,
                kind: row.try_get("kind")?,
                resource: row.try_get("resource_id")?,
                created: stamp(row.try_get("created_at")?)?,
                read: row
                    .try_get::<Option<&str>, _>("read_at")?
                    .map(instant)
                    .transpose()?,
            });
        }
        self.cursor = batch.last().map(|n| (n.created, n.id.clone()));
        Ok(batch)
    }
}
pub(super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    let limit = match (p.p_limit, p.p_window_pages) {
        (None, None) => 40,
        (Some(n @ 1..=100), None) => usize::from(n),
        (None, Some(pages @ 2..=20)) => usize::from(pages) * 40,
        _ => return Err(BAD),
    };
    let before = match (p.p_before_at, p.p_before_id) {
        (None, None) => None,
        (Some(at), Some(id)) => Some((timestamp(at)?, key(id)?)),
        _ => return Err(BAD),
    };
    let scope = Scope::load(db).await?;
    let quiet = attention::active(db, scope.at).await?;
    let mut items = Vec::with_capacity(limit);
    let (mut unread, mut urgent) = (0u64, 0u64);
    // Count across the whole inbox, independent of the requested page. Skip
    // read history outside the page, including any gap before the cursor.
    let mut scan = Scan {
        cursor: None,
        until: None,
        ids: None,
        before,
        unread: p.p_unread_only,
    };
    const MAX_INBOX_SCAN_PAGES: usize = 40;
    let mut pages_scanned = 0_usize;
    loop {
        if pages_scanned >= MAX_INBOX_SCAN_PAGES {
            break;
        }
        pages_scanned += 1;
        // Use a small first batch for the bell and stop reading already-seen
        // history once the requested page is full.
        let size = if scan.unread {
            CHUNK
        } else {
            (limit - items.len()).clamp(16, CHUNK)
        };
        let rows = scan.next(db, size).await?;
        let targets = resolve(db, &scope, &rows).await?;
        for n in &rows {
            let Some(target) = targets.visible(n, &scope) else {
                continue;
            };
            if n.read.is_none() {
                unread += 1;
                if quiet && n.urgent(&target) {
                    urgent += 1
                }
            }
            if items.len() < limit
                && scan
                    .before
                    .as_ref()
                    .is_none_or(|(t, k)| (n.created, &n.id) < (*t, k))
            {
                items.push(n.render(target));
            }
        }
        if rows.len() < size {
            break;
        }
        if items.len() == limit {
            scan.unread = true;
        }
    }
    let mut response =
        json!({"items":items,"unread_count":unread,"as_of":utc(scope.at),"quiet_active":quiet});
    if quiet {
        response["attention_count"] = json!(urgent)
    }
    Ok(response)
}
pub(super) async fn mark(db: &mut PgConnection, p: Mark) -> Result<Value> {
    let scope = Scope::load(db).await?;
    let ids = p
        .p_ids
        .map(|ids| ids.into_iter().map(key).collect::<Result<Vec<_>>>())
        .transpose()?;
    let until = p.p_all_before.map(timestamp).transpose()?;
    if ids.is_some() == until.is_some()
        || until.is_some_and(|t| t > Timestamp::now())
        || ids.as_ref().is_some_and(|v| {
            !(1..=100).contains(&v.len()) || v.iter().collect::<BTreeSet<_>>().len() != v.len()
        })
    {
        return Err(BAD);
    }
    if scope.dedicated {
        crate::invoice_repository::row_dao::notice_write_identity()
            .required(&mut *db)
            .await?;
    }
    let mut scan = Scan {
        cursor: None,
        until,
        ids,
        unread: false,
        before: None,
    };
    let mut seen = 0usize;
    loop {
        let rows = scan.next(db, CHUNK).await?;
        let targets = resolve(db, &scope, &rows).await?;
        let mut changed = vec![];
        for n in &rows {
            if targets.visible(n, &scope).is_some() {
                seen += 1;
                if p.p_read != n.read.is_some() {
                    changed.push(n.id.as_str())
                }
            }
        }
        if !changed.is_empty() {
            let saved = crate::invoice_repository::mutation_dao::update_notice_write_items(
                &mut *db,
                p.p_read.then(|| utc(scope.at)),
                &changed,
            )
            .await?;
            if saved.rows_affected() != changed.len() as u64 {
                return Err(STALE);
            }
        }
        if rows.len() < CHUNK {
            break;
        }
    }
    if scan.ids.is_some_and(|ids| ids.len() != seen) {
        return Err(DENIED);
    }
    Ok(json!(seen))
}
mod general;
mod targets_dao;
pub(in crate::invoice_repository) use targets_dao::signatures as removal_signatures;
mod learning;
mod offers;
pub(in crate::invoice_repository) mod replacement;
mod schedule_dao;
#[cfg(test)]
mod targets_dao_pg_test;

#[derive(Default)]
struct Targets {
    links: BTreeMap<String, Value>,
    blocked: BTreeSet<String>,
}
impl Targets {
    fn put(&mut self, n: &Notice, path: String, title: &str) {
        self.links
            .insert(n.id.clone(), json!({"href":path,"title":title}));
    }
    fn visible(&self, n: &Notice, s: &Scope) -> Option<Value> {
        if let Some(target) = self.links.get(&n.id) {
            return Some(target.clone());
        }
        let kind = n.kind.as_str();
        if s.dedicated
            || s.participant
            || self.blocked.contains(&n.id)
            || kind.starts_with("course_")
            || kind.starts_with("invoice_correction_")
            || matches!(
                kind,
                "chat_message"
                    | "calendar_invitation"
                    | "customer_order_submitted"
                    | "customer_order_lecturer_confirmed"
                    | "invoice_received_for_review"
                    | "invoice_review_requested"
                    | "invoice_exception_revoked"
                    | "invoice_exception_available"
                    | "invoice_series_revoked"
                    | "invoice_series_available"
            )
        {
            None
        } else {
            Some(json!({"href":null,"title":""}))
        }
    }
}
fn selected<'a>(rows: &'a [Notice], kinds: &[&str]) -> Vec<&'a str> {
    rows.iter()
        .filter(|n| kinds.contains(&n.kind.as_str()))
        .filter_map(|n| n.resource.as_deref())
        .collect()
}
async fn resolve(db: &mut PgConnection, scope: &Scope, rows: &[Notice]) -> Result<Targets> {
    let mut out = Targets::default();
    if rows.is_empty() {
        return Ok(out);
    }
    learning::resolve(db, scope, rows, &mut out).await?;
    if !scope.dedicated && !scope.participant {
        offers::resolve(db, scope, rows, &mut out).await?;
        replacement::resolve(db, scope, rows, &mut out).await?;
        general::resolve(db, scope, rows, &mut out).await?;
    }
    Ok(out)
}
pub(in crate::invoice_repository) async fn delivery_target(
    db: &mut PgConnection,
    key: &str,
) -> Result<bool> {
    let scope = Scope::load(db).await?;
    let mut scan = Scan {
        cursor: None,
        until: None,
        ids: Some(vec![key.to_owned()]),
        unread: false,
        before: None,
    };
    let rows = scan.next(db, 1).await?;
    Ok(resolve(db, &scope, &rows).await?.links.contains_key(key))
}
