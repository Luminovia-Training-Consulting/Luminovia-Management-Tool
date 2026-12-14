//! Read-only inventory for operators. A queue contains names, never DDL or
//! approvals. Request a fresh, bounded catalogue before reviewing each batch.
use super::{retirement as public, retirement_private as private};
use luminovia_backend::invoice_repository::PortalRequest;
use public::{reject, require};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read, Write},
};

const LIMIT: u64 = 12 * 1024 * 1024;
type Names = Vec<&'static str>;

fn names() -> io::Result<(Names, Names)> {
    let mut routes = PortalRequest::paths()
        .map(|r| r.strip_prefix("/rest/v1/rpc/").ok_or_else(reject))
        .collect::<io::Result<Names>>()?;
    let mut pinned = private::PINS
        .lines()
        .map(|line| line.split_once('|').map(|v| v.0).ok_or_else(reject))
        .collect::<io::Result<Names>>()?;
    routes.sort_unstable();
    pinned.sort_unstable();
    for names in [&routes, &pinned] {
        require(!names.is_empty() && names.windows(2).all(|p| p[0] < p[1]))?;
        for chunk in names.chunks(public::MAX_BATCH) {
            public::names_ok(chunk)?;
        }
    }
    Ok((routes, pinned))
}

pub(super) fn query(out: &mut impl Write) -> io::Result<()> {
    let (routes, pinned) = names()?;
    let rpc = public::inventory_query(&routes)?;
    let implementation = private::inventory_query(&pinned)?;
    writeln!(
        out,
        r#"\set ON_ERROR_STOP on
begin isolation level repeatable read read only;
{}
{rpc};
{implementation};
select json_build_object('schema',n.nspname,'name',p.proname,'oid',p.oid::bigint,
 'language',l.lanname,'kind',p.prokind,'trigger',p.prorettype in ('trigger'::regtype,'event_trigger'::regtype))
from pg_proc p join pg_namespace n on n.oid=p.pronamespace
join pg_language l on l.oid=p.prolang
where n.nspname in ('public','private') order by p.oid;
select 'end-of-inventory-v1';
commit;"#,
        public::SETTINGS
    )
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    schema: String,
    name: String,
    oid: u32,
    language: String,
    kind: String,
    trigger: bool,
}
#[derive(Default, Serialize)]
struct Queue {
    review_batches: Vec<Vec<String>>,
    blocked: BTreeMap<String, BTreeSet<&'static str>>,
    absent: Vec<String>,
}
struct Identity(String, String, u32, u32, String);
#[derive(Default)]
pub(super) struct Report {
    identity: Option<Identity>,
    candidates: BTreeMap<u32, (&'static str, String, Vec<&'static str>)>,
}
impl Report {
    pub(super) fn source(
        &mut self,
        id: &str,
        db: &str,
        oid: u32,
        version: u32,
        fingerprint: &str,
    ) -> io::Result<()> {
        require(
            id.parse::<u64>().is_ok_and(|v| v != 0)
                && !db.is_empty()
                && oid != 0
                && version / 10000 == 17
                && public::digest(fingerprint),
        )?;
        if let Some(Identity(a, b, c, d, e)) = &self.identity {
            require(a == id && b == db && *c == oid && *d == version && e == fingerprint)?;
        } else {
            self.identity = Some(Identity(
                id.into(),
                db.into(),
                oid,
                version,
                fingerprint.into(),
            ));
        }
        Ok(())
    }
    pub(super) fn record(
        &mut self,
        schema: &'static str,
        name: String,
        oid: u32,
        blocks: Vec<&'static str>,
    ) -> io::Result<()> {
        require(
            self.candidates
                .insert(oid, (schema, name, blocks))
                .is_none(),
        )
    }
    fn group(&self, schema: &str, names: &[&str], limit: usize) -> Queue {
        let mut summary = Queue::default();
        let mut groups = BTreeMap::<&str, Vec<_>>::new();
        for (s, name, blocks) in self.candidates.values() {
            if *s == schema {
                groups.entry(name).or_default().push(blocks);
            }
        }
        let mut ready = vec![];
        for &name in names {
            let Some(entries) = groups.get(name) else {
                summary.absent.push(name.to_owned());
                continue;
            };
            let mut reasons = entries
                .iter()
                .flat_map(|v| v.iter().copied())
                .collect::<BTreeSet<_>>();
            if entries.len() != 1 {
                reasons.insert("overload");
            }
            if reasons.is_empty() {
                ready.push(name.to_owned());
            } else {
                summary.blocked.insert(name.to_owned(), reasons);
            }
        }
        summary.review_batches = ready.chunks(limit).map(|v| v.to_vec()).collect();
        summary
    }
}

pub(super) fn queue(out: &mut impl Write) -> io::Result<()> {
    let mut raw = String::new();
    io::stdin().take(LIMIT + 1).read_to_string(&mut raw)?;
    require(raw.len() as u64 <= LIMIT)?;
    let (routes, pinned) = names()?;
    let mut lines = raw.lines();
    require(lines.next_back() == Some("end-of-inventory-v1"))?;
    let mut report = Report::default();
    public::inventory(lines.next().ok_or_else(reject)?, &routes, &mut report)?;
    private::inventory(lines.next().ok_or_else(reject)?, &pinned, &mut report)?;
    let mut other = Vec::new();
    let mut seen = BTreeSet::new();
    for line in lines {
        let item: Item = serde_json::from_str(line).map_err(|_| reject())?;
        require(
            item.oid != 0
                && seen.insert(item.oid)
                && !item.name.is_empty()
                && item.name.len() <= 63,
        )?;
        let expected = match item.schema.as_str() {
            "public" => &routes,
            "private" => &pinned,
            _ => return Err(reject()),
        };
        if expected.binary_search(&item.name.as_str()).is_ok() {
            let (schema, name, _) = report.candidates.get(&item.oid).ok_or_else(reject)?;
            require(*schema == item.schema && *name == item.name)?;
        } else if matches!(item.language.as_str(), "sql" | "plpgsql") {
            other.push(item);
        }
    }
    require(report.candidates.keys().all(|id| seen.contains(id)))?;
    let identity = report.identity.as_ref().ok_or_else(reject)?;
    let data = serde_json::json!({
        "format":"review-queue-v1",
        "registry_sha256":public::registry(),
        "routine_set_sha256":identity.4,
        "public":report.group("public",&routes,public::MAX_BATCH),
        "private":report.group("private",&pinned,private::BATCH),
        "outside_review_scope":other
    });
    serde_json::to_writer_pretty(&mut *out, &data)?;
    writeln!(out)
}
