//! Read-only inventory for operators. A queue contains names, never DDL or
//! approvals. Request a fresh, bounded catalogue before reviewing each batch.
use super::{retirement as public, retirement_private as private};
use luminovia_backend::invoice_repository::routes;
use public::{reject, require};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, Read, Write},
};

const LIMIT: u64 = 12 * 1024 * 1024;
type Names = Vec<&'static str>;

fn names() -> io::Result<(Names, Names)> {
    let mut routes = routes::all()
        .iter()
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
    for name in &pinned {
        private::pin(name)?;
    }
    // Names come exclusively from the validated binary registry. Stream
    // individual fingerprints instead of constructing two catalogue-wide
    // aggregates. Routine source and ACL contents never leave PostgreSQL.
    luminovia_backend::transaction_dao::ScriptProfile::Evidence.begin(out)?;
    writeln!(
        out,
        r#"{}
select json_build_object('format',2,'registry','{}','pins','{}',
 'system',(select system_identifier::text from pg_control_system()),
 'database',current_database(),'oid',(select oid::bigint from pg_database where datname=current_database()),
 'version',current_setting('server_version_num')::integer);
select json_build_object('oid',p.oid::bigint,'application',p.pronamespace in ('public'::regnamespace,'private'::regnamespace),'digest',encode(sha256(convert_to(to_jsonb(p)::text,'UTF8')),'hex'))
 from pg_proc p order by p.oid;
select 'inventory-entries-v2';
with sources as materialized (
 select oid,regexp_replace(lower(prosrc collate "C"),'[^a-z0-9_]+','','g') body from pg_proc
)
select json_build_object('item',json_build_object(
 'schema',n.nspname,'name',p.proname,'oid',p.oid::bigint,
 'language',l.lanname,'kind',p.prokind,'trigger',p.prorettype in ('trigger'::regtype,'event_trigger'::regtype)),
 'facts',case when (n.nspname='public' and p.proname::text in ('{}'))
 or (n.nspname='private' and p.proname::text in ('{}')) then json_build_object(
 'inputs',p.proargtypes::oid[]::bigint[], 'names',p.proargnames,
 'modes',p.proargmodes is not null,'variadic',p.provariadic<>0,
 'definer',p.prosecdef,'support',p.prosupport<>0,
 'builtin',t.typnamespace='pg_catalog'::regnamespace,'pseudo',t.typtype='p','void',t.oid='void'::regtype,
 'definition',case when p.prokind='f' then encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex') else '' end,
 'dependency',exists(select from pg_depend d
  where (d.refclassid='pg_proc'::regclass and d.refobjid=p.oid)
  or (d.classid='pg_proc'::regclass and d.objid=p.oid and d.deptype<>'n')),
 'referenced',exists(select from sources s where s.oid<>p.oid and strpos(s.body,p.proname::text)>0),
 'postgres_owner',p.proowner='postgres'::regrole,
 'api_owner',p.proowner in ('authenticated'::regrole,'anon'::regrole,'service_role'::regrole),
 'usage',has_schema_privilege('authenticated',p.pronamespace,'USAGE'),
 'authenticated',has_function_privilege('authenticated',p.oid,'EXECUTE'),
 'anonymous',has_function_privilege('anon',p.oid,'EXECUTE'),
 'service',has_function_privilege('service_role',p.oid,'EXECUTE'),
 'explicit_acl',p.proacl is not null,
 'direct',exists(select from aclexplode(p.proacl) a where a.grantee='authenticated'::regrole
  and a.privilege_type='EXECUTE' and not a.is_grantable),
 'extra',exists(select from aclexplode(p.proacl) a where a.grantee<>p.proowner and
  (a.grantee<>'authenticated'::regrole or a.is_grantable or a.privilege_type<>'EXECUTE'))) end)
from pg_proc p join pg_namespace n on n.oid=p.pronamespace
join pg_language l on l.oid=p.prolang join pg_type t on t.oid=p.prorettype
where n.nspname in ('public','private') order by p.oid;
select 'end-of-inventory-v2';
commit;"#,
        public::SETTINGS,
        public::registry(),
        public::sha(private::PINS.as_bytes()),
        routes.join("','"),
        pinned.join("','")
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u8,
    registry: String,
    pins: String,
    system: String,
    database: String,
    oid: u32,
    version: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fingerprint {
    application: bool,
    oid: u32,
    digest: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    item: Item,
    facts: Option<Facts>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    inputs: Vec<u32>,
    names: Option<Vec<Option<String>>>,
    modes: bool,
    variadic: bool,
    definer: bool,
    support: bool,
    builtin: bool,
    pseudo: bool,
    void: bool,
    definition: String,
    dependency: bool,
    referenced: bool,
    postgres_owner: bool,
    api_owner: bool,
    usage: bool,
    authenticated: bool,
    anonymous: bool,
    service: bool,
    explicit_acl: bool,
    direct: bool,
    extra: bool,
}
impl Facts {
    fn exclusions(
        &self,
        item: &Item,
        public_names: &BTreeSet<String>,
    ) -> io::Result<Vec<&'static str>> {
        let mut blocks = Vec::new();
        let private = item.schema == "private";
        if self.dependency {
            blocks.push("dependency");
        }
        if self.referenced {
            blocks.push("source-reference");
        }
        if self.inputs.len() > 100 || self.inputs.iter().any(|&v| public::input_type(v).is_err()) {
            blocks.push("input-type");
        }
        if !public::digest(&self.definition) {
            blocks.push("definition");
        }
        let ordinary = item.kind == "f"
            && !self.modes
            && !self.variadic
            && matches!(item.language.as_str(), "sql" | "plpgsql");
        let access = self.explicit_acl && !self.anonymous && !self.service && !self.extra;
        if private {
            if public_names.contains(&item.name) {
                blocks.push("public-entry");
            }
            if !ordinary
                || !self.definer
                || self.support
                || !self.builtin
                || (self.pseudo && !self.void)
            {
                blocks.push("routine-kind");
            }
            if !access || !self.postgres_owner {
                blocks.push("access");
            }
            let (args, hash) = private::pin(&item.name)?;
            let inputs = self
                .inputs
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            if args != inputs || hash != self.definition {
                blocks.push("baseline");
            }
        } else {
            let named = self.inputs.is_empty()
                || self.names.as_ref().is_some_and(|names| {
                    names.len() == self.inputs.len()
                        && names
                            .iter()
                            .all(|n| n.as_ref().is_some_and(|name| !name.is_empty()))
                });
            if !ordinary || !named || self.pseudo {
                blocks.push("routine-kind");
            }
            if !access || !self.usage || !self.authenticated || !self.direct || self.api_owner {
                blocks.push("access");
            }
        }
        Ok(blocks)
    }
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
#[derive(Default)]
struct Report {
    candidates: BTreeMap<u32, (&'static str, String, Vec<&'static str>)>,
}
impl Report {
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

fn decode<T: serde::de::DeserializeOwned>(line: &str) -> io::Result<T> {
    require(line.starts_with('{'))?;
    serde_json::from_str(line).map_err(|_| reject())
}

fn counts(group: &Queue) -> serde_json::Value {
    let mut reasons = BTreeMap::new();
    for blocks in group.blocked.values() {
        for reason in blocks {
            *reasons.entry(reason).or_insert(0usize) += 1;
        }
    }
    let ready: usize = group.review_batches.iter().map(Vec::len).sum();
    serde_json::json!({
        "registered_names": group.absent.len() + group.blocked.len() + ready,
        "absent": group.absent.len(),
        "awaiting_review": ready,
        "blocked": group.blocked.len(),
        "blocking_reasons": reasons
    })
}

pub(super) fn queue(out: &mut impl Write, summary: bool) -> io::Result<()> {
    use sha2::{Digest, Sha256};
    // Keep only parsed facts and the current line. Check both the closing
    // marker and the byte budget before emitting even a partial queue.
    let mut input = io::stdin().lock().take(LIMIT + 1);
    let mut lines = (&mut input).lines();
    let (routes, pinned) = names()?;
    let header: Header = decode(&lines.next().ok_or_else(reject)??)?;
    require(
        header.format == 2
            && header.system.parse::<u64>().is_ok_and(|v| v != 0)
            && header.oid != 0
            && !header.database.is_empty()
            && header.version / 10000 == 17
            && header.registry == public::registry()
            && header.pins == public::sha(private::PINS.as_bytes()),
    )?;
    let mut fingerprint = Sha256::new();
    let mut last = 0;
    let mut expected = BTreeSet::new();
    loop {
        let line = lines.next().ok_or_else(reject)??;
        if line == "inventory-entries-v2" {
            break;
        }
        let f: Fingerprint = decode(&line)?;
        require(f.oid > last && public::digest(&f.digest))?;
        last = f.oid;
        fingerprint.update(f.digest.as_bytes());
        if f.application {
            expected.insert(f.oid);
        }
    }
    require(last != 0 && !expected.is_empty())?;
    let mut report = Report::default();
    let mut other = Vec::new();
    let mut public_names = BTreeSet::new();
    let mut pending = Vec::new();
    loop {
        let line = lines.next().ok_or_else(reject)??;
        if line == "end-of-inventory-v2" {
            break;
        }
        let Entry { item, facts } = decode(&line)?;
        require(expected.remove(&item.oid) && !item.name.is_empty() && item.name.len() <= 63)?;
        let (schema, registered) = match item.schema.as_str() {
            "public" => {
                public_names.insert(item.name.clone());
                ("public", &routes)
            }
            "private" => ("private", &pinned),
            _ => return Err(reject()),
        };
        if registered.binary_search(&item.name.as_str()).is_ok() {
            pending.push((schema, item, facts.ok_or_else(reject)?));
        } else {
            require(facts.is_none())?;
            if matches!(item.language.as_str(), "sql" | "plpgsql") {
                other.push(item);
            }
        }
    }
    require(lines.next().is_none() && input.limit() > 0 && expected.is_empty())?;
    for (schema, item, facts) in pending {
        let blocks = facts.exclusions(&item, &public_names)?;
        report
            .candidates
            .insert(item.oid, (schema, item.name, blocks));
    }
    let public_group = report.group("public", &routes, public::MAX_BATCH);
    let private_group = report.group("private", &pinned, private::BATCH);
    let digest = luminovia_backend::hex::encode_lower(&fingerprint.finalize());
    let data = if summary {
        let mut languages = BTreeMap::new();
        let mut triggers = 0usize;
        for item in &other {
            *languages.entry(&item.language).or_insert(0usize) += 1;
            triggers += usize::from(item.trigger);
        }
        serde_json::json!({
            "format":"retirement-status-v1",
            "registry_sha256":public::registry(),
            "routine_set_sha256":digest,
            "public":counts(&public_group),
            "private":counts(&private_group),
            "outside_review_scope":{"routines":other.len(),"by_language":languages,"trigger_routines":triggers}
        })
    } else {
        serde_json::json!({
            "format":"review-queue-v1",
            "registry_sha256":public::registry(),
            "routine_set_sha256":digest,
            "public":public_group,
            "private":private_group,
            "outside_review_scope":other
        })
    };
    serde_json::to_writer_pretty(&mut *out, &data)?;
    writeln!(out)
}
