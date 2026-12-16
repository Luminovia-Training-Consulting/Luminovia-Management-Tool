//! Read-only handoff review. Neither a matching function nor a trigger
//! condition proves exclusive native ownership. Never emit retirement DDL.
use super::{
    activity_facts, calendar_effects, learning_effects, learning_history, retirement, writers,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, Read, Write},
};

type Pins = BTreeMap<(String, String), (String, String)>;
const LIMIT: u64 = 16 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or incomplete trigger inventory",
    )
}
fn require(valid: bool) -> io::Result<()> {
    if valid { Ok(()) } else { Err(invalid()) }
}

fn registry() -> io::Result<(Pins, String)> {
    let mut entries = writers::trigger_pins();
    entries.extend(activity_facts::trigger_pins());
    entries.extend(calendar_effects::trigger_pins());
    entries.extend(learning_effects::trigger_pins());
    entries.extend(learning_history::trigger_pins());
    entries.extend(super::learning_notices::trigger_pins());
    entries.extend(super::learning_remaining::trigger_pins());
    entries.extend(super::publication_notices::trigger_pins());
    entries.sort_unstable();
    entries.dedup();
    let fingerprint = retirement::sha(&serde_json::to_vec(&entries)?);
    let mut pins = Pins::new();
    for (table, name, routine, hash) in entries {
        require(retirement::digest(&hash) && !routine.is_empty() && !name.is_empty())?;
        require(pins.insert((table, name), (routine, hash)).is_none())?;
    }
    Ok((pins, fingerprint))
}

pub(super) fn query(out: &mut impl Write) -> io::Result<()> {
    let (_, registry) = registry()?;
    // Enumerate the expected OIDs independently, before the joins. Neither
    // function bodies nor trigger arguments are returned to the caller.
    luminovia_backend::transaction_dao::ScriptProfile::Evidence.begin(out)?;
    writeln!(
        out,
        r#"{}
select json_build_object('format',1,'registry','{registry}','version',current_setting('server_version_num')::integer,
 'system',(select system_identifier::text from pg_control_system()),
 'database',(select oid::bigint from pg_database where datname=current_database()));
select t.oid::bigint from pg_trigger t join pg_class c on c.oid=t.tgrelid
 join pg_namespace n on n.oid=c.relnamespace
 where not t.tgisinternal and n.nspname in ('private','public','auth','storage') order by t.oid;
select 'trigger-rows-v1';
select json_build_object('oid',t.oid::bigint,'schema',n.nspname,'relation',c.relname,
 'name',t.tgname,'enabled',t.tgenabled,'conditional',t.tgqual is not null,
 'function_schema',f.nspname,'routine',p.proname,'language',l.lanname,
 'function_sha',encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex'),
 'trigger_sha',encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex'))
 from pg_trigger t join pg_class c on c.oid=t.tgrelid join pg_namespace n on n.oid=c.relnamespace
 join pg_proc p on p.oid=t.tgfoid join pg_namespace f on f.oid=p.pronamespace
 join pg_language l on l.oid=p.prolang
 where not t.tgisinternal and n.nspname in ('private','public','auth','storage') order by t.oid;
select 'end-trigger-rows-v1';
commit;"#,
        retirement::SETTINGS
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u8,
    registry: String,
    version: u32,
    system: String,
    database: u32,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Trigger {
    oid: u32,
    schema: String,
    relation: String,
    name: String,
    enabled: String,
    conditional: bool,
    function_schema: String,
    routine: String,
    language: String,
    function_sha: String,
    trigger_sha: String,
}

pub(super) fn status(out: &mut impl Write) -> io::Result<()> {
    let (mut pins, registry) = registry()?;
    let mut input = io::stdin().lock().take(LIMIT + 1);
    let mut lines = (&mut input).lines();
    let header: Header = serde_json::from_str(&lines.next().ok_or_else(invalid)??)?;
    require(
        header.format == 1
            && header.registry == registry
            && header.version / 10000 == 17
            && header.database != 0
            && header.system.parse::<u64>().is_ok_and(|id| id != 0),
    )?;
    let mut expected = BTreeSet::new();
    loop {
        let line = lines.next().ok_or_else(invalid)??;
        if line == "trigger-rows-v1" {
            break;
        }
        let oid = line.parse::<u32>().map_err(|_| invalid())?;
        require(oid > expected.last().copied().unwrap_or_default() && expected.len() < 32_768)?;
        expected.insert(oid);
    }
    let mut counts = BTreeMap::new();
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let line = lines.next().ok_or_else(invalid)??;
        if line == "end-trigger-rows-v1" {
            break;
        }
        let t: Trigger = serde_json::from_str(&line)?;
        require(
            expected.pop_first() == Some(t.oid)
                && matches!(t.schema.as_str(), "private" | "public" | "auth" | "storage")
                && matches!(t.enabled.as_str(), "O" | "D" | "R" | "A")
                && [
                    &t.relation,
                    &t.name,
                    &t.function_schema,
                    &t.routine,
                    &t.language,
                ]
                .iter()
                .all(|v| (1..=63).contains(&v.len()) && !v.contains('\0'))
                && retirement::digest(&t.trigger_sha)
                && retirement::digest(&t.function_sha),
        )?;
        let key = (format!("{}.{}", t.schema, t.relation), t.name.clone());
        require(seen.insert(key.clone()))?;
        let state = match pins.remove(&key) {
            None => "unclassified",
            Some((routine, hash))
                if t.function_schema != "private"
                    || t.routine != routine
                    || t.function_sha != hash =>
            {
                "function_changed"
            }
            Some(_) if t.enabled != "O" => "nonstandard_mode",
            Some(_) if t.conditional => "conditional",
            Some(_) => "unconditional",
        };
        *counts.entry(state).or_insert(0usize) += 1;
        rows.push(json!({"state":state,"binding":t}));
    }
    require(expected.is_empty() && lines.next().is_none() && input.limit() > 0)?;
    let missing = pins
        .into_iter()
        .map(|((table, name), (routine, _))| json!({"table":table,"name":name,"routine":routine}))
        .collect::<Vec<_>>();
    counts.insert("missing", missing.len());
    let snapshot = retirement::sha(&serde_json::to_vec(&(
        &header.system,
        header.database,
        header.version,
        &registry,
        &rows,
    ))?);
    let result = json!({"format":"trigger-status-v1","registry":registry,"snapshot":snapshot,
        "counts":counts,"missing":missing,"triggers":rows});
    serde_json::to_writer(&mut *out, &result)?;
    writeln!(out)
}
