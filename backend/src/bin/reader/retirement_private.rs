//! Optional offline planning for legacy business RPC implementations only.
//! Never infer permission to remove a helper from a missing public wrapper.
use super::retirement::{
    SETTINGS, digest, input_type, names_ok, read, registry, reject, require, sha,
};
use serde::Deserialize;
use std::{
    io::{self, Write},
    time::{SystemTime, UNIX_EPOCH},
};

// One deployment baseline, never supplied on the command line. Each line is
// the private name, pg_proc.proargtypes and SHA-256 of pg_get_functiondef.
pub(super) const PINS: &str = include_str!("retirement_private.pins");
pub(super) const BATCH: usize = 16;
const WINDOW: u64 = 4 * 3600;

fn pin(name: &str) -> io::Result<(&'static str, &'static str)> {
    let mut found = PINS.lines().filter_map(|line| {
        let (candidate, rest) = line.split_once('|')?;
        if candidate == name {
            rest.split_once('|')
        } else {
            None
        }
    });
    let (arguments, source) = found.next().ok_or_else(reject)?;
    require(found.next().is_none() && digest(source))?;
    Ok((arguments, source))
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Routine {
    name: String,
    oid: u32,
    input_oids: Vec<u32>,
    definition_sha256: String,
    metadata_sha256: String,
    unique_private_name: bool,
    public_name_absent: bool,
    ordinary_business_entry: bool,
    restricted_acl: bool,
    independent: bool,
    no_text_callers: bool,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    format: u32,
    system_identifier: String,
    database: String,
    database_oid: u32,
    server_version: u32,
    registry_sha256: String,
    pins_sha256: String,
    routine_set_sha256: String,
    requested: Vec<String>,
    functions: Vec<Routine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    format: u32,
    catalogue: Catalogue,
    catalogue_sha256: String,
    reviewer: String,
    reviewed_at_epoch: u64,
    expires_at_epoch: u64,
    deployment_evidence_sha256: String,
    caller_audit_sha256: String,
    recovery_evidence_sha256: String,
    private_business_implementations_only: bool,
    public_facades_retired: bool,
    rust_routes_and_roles_verified: bool,
    no_access_authorization_or_integrity_role: bool,
    no_clients_workers_cron_edge_or_fallbacks: bool,
    no_sql_dynamic_or_policy_callers: bool,
    ddl_and_caller_changes_frozen: bool,
    approve_restrict_only: bool,
}

impl Catalogue {
    fn signatures(&self) -> io::Result<Vec<String>> {
        let names: Vec<_> = self.requested.iter().map(String::as_str).collect();
        names_ok(&names)?;
        require(
            self.format == 2
                && names.len() <= BATCH
                && self
                    .system_identifier
                    .parse::<u64>()
                    .is_ok_and(|id| id != 0)
                && !self.database.is_empty()
                && self.database_oid != 0
                && self.server_version / 10000 == 17
                && self.registry_sha256 == registry()
                && self.pins_sha256 == sha(PINS.as_bytes())
                && digest(&self.routine_set_sha256)
                && names.len() == self.functions.len(),
        )?;
        let mut signatures = Vec::new();
        for (name, f) in names.into_iter().zip(&self.functions) {
            let (arguments, source) = pin(name)?;
            let input = f
                .input_oids
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            require(
                name == f.name
                    && f.oid != 0
                    && input == arguments
                    && f.definition_sha256 == source
                    && digest(&f.metadata_sha256)
                    && f.unique_private_name
                    && f.public_name_absent
                    && f.ordinary_business_entry
                    && f.restricted_acl
                    && f.independent
                    && f.no_text_callers,
            )?;
            let types = f
                .input_oids
                .iter()
                .map(|&id| input_type(id).map(|t| format!("pg_catalog.{t}")))
                .collect::<io::Result<Vec<_>>>()?;
            signatures.push(format!(r#"private."{name}"({})"#, types.join(",")));
        }
        Ok(signatures)
    }
}

// Include all routines in the metadata snapshot and caller scan. Even a
// reference from a second candidate blocks this batch. Review leaves first.
fn query(names: &[&str]) -> io::Result<String> {
    names_ok(names)?;
    require(names.len() <= BATCH)?;
    for name in names {
        pin(name)?;
    }
    snapshot(names)
}

// Full inventories are read-only. The separate execution planner still
// validates its small, explicitly selected batch before composing any DDL.
fn snapshot(names: &[&str]) -> io::Result<String> {
    for chunk in names.chunks(BATCH) {
        names_ok(chunk)?;
    }
    require(!names.is_empty() && names.windows(2).all(|pair| pair[0] < pair[1]))?;
    let requested = names.join("','");
    let routes = registry();
    let pins = sha(PINS.as_bytes());
    Ok(format!(
        r#"with wanted as (
 select array['{requested}']::text[] as names
), routines as materialized (
 select p.oid,p.proname,p.pronamespace,p.prokind,p.proowner,p.proacl,p.prolang,
 p.proargtypes,p.proargmodes,p.provariadic,p.prorettype,p.prosecdef,p.prosupport,
 encode(sha256(convert_to(to_jsonb(p)::text,'UTF8')),'hex') as metadata_hash,
 regexp_replace(lower(p.prosrc collate "C"),'[^a-z0-9_]+','','g') as source
 from pg_catalog.pg_proc p
), candidates as (
 select p.* from routines p cross join wanted w
 where p.pronamespace='private'::regnamespace and p.proname::text=any(w.names)
), facts as (
 select p.proname,p.oid,jsonb_build_object(
 'name',p.proname,'oid',p.oid::bigint,'input_oids',p.proargtypes::oid[]::bigint[],
 'definition_sha256',case when p.prokind='f' then
 encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex') else '' end,
 'metadata_sha256',p.metadata_hash,
 'unique_private_name',(select count(*)=1 from candidates x where x.proname=p.proname),
 'public_name_absent',not exists(select from routines x where x.pronamespace='public'::regnamespace and x.proname=p.proname),
 'ordinary_business_entry',coalesce(
 p.prokind='f' and p.proargmodes is null and p.provariadic=0 and p.prosecdef and p.prosupport=0
 and exists(select from pg_language l where l.oid=p.prolang and l.lanname in ('sql','plpgsql'))
 and exists(select from pg_type t where t.oid=p.prorettype and t.typnamespace='pg_catalog'::regnamespace
  and (t.typtype<>'p' or t.oid='void'::regtype)),false),
 'restricted_acl',coalesce(p.proowner='postgres'::regrole and p.proacl is not null
 and not has_function_privilege('anon',p.oid,'EXECUTE')
 and not has_function_privilege('service_role',p.oid,'EXECUTE')
 and not exists(select from aclexplode(p.proacl) a where a.grantee<>p.proowner and
 (a.grantee<>'authenticated'::regrole or a.is_grantable or a.privilege_type<>'EXECUTE')),false),
 'independent',not exists(select from pg_depend d
  where (d.refclassid='pg_proc'::regclass and d.refobjid=p.oid)
  or (d.classid='pg_proc'::regclass and d.objid=p.oid and d.deptype<>'n')),
 'no_text_callers',not exists(select from routines x where x.oid<>p.oid and strpos(x.source,p.proname::text)>0)
 ) as fact from candidates p
)
select jsonb_build_object(
 'format',2,'registry_sha256','{routes}','pins_sha256','{pins}',
 'system_identifier',(select system_identifier::text from pg_control_system()),
 'database',current_database(),'database_oid',(select oid::bigint from pg_database where datname=current_database()),
 'server_version',current_setting('server_version_num')::integer,
 'routine_set_sha256',(select encode(sha256(convert_to(string_agg(metadata_hash,'' order by oid),'UTF8')),'hex') from routines),
 'requested',(select names from wanted),
 'functions',coalesce((select jsonb_agg(fact order by proname::text collate "C",oid) from facts),'[]'::jsonb)
 ) as snapshot"#
    ))
}

pub(super) fn catalogue(out: &mut impl Write, names: &str) -> io::Result<()> {
    require(names.len() <= BATCH * 64)?;
    let sql = query(&names.split(',').collect::<Vec<_>>())?;
    writeln!(
        out,
        r#"\set ON_ERROR_STOP on
begin read only;
{SETTINGS}
{sql};
commit;"#
    )
}

pub(super) fn plan(
    out: &mut impl Write,
    catalogue_path: &str,
    manifest_path: &str,
    pin: &str,
) -> io::Result<()> {
    let manifest = read(manifest_path)?;
    require(digest(pin) && sha(&manifest) == pin)?;
    // Serde also accepts positional arrays for structs. Require named objects
    // for the human review and every row before the duplicate-key checks.
    let shape: serde_json::Value = serde_json::from_slice(&manifest).map_err(|_| reject())?;
    require(
        shape["catalogue"]["functions"]
            .as_array()
            .is_some_and(|fs| fs.iter().all(serde_json::Value::is_object)),
    )?;
    let review: Review = serde_json::from_slice(&manifest).map_err(|_| reject())?;
    let bytes = read(catalogue_path)?;
    let raw = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
    let actual_shape: serde_json::Value = serde_json::from_slice(raw).map_err(|_| reject())?;
    require(actual_shape == shape["catalogue"])?;
    let current: Catalogue = serde_json::from_slice(raw).map_err(|_| reject())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| reject())?
        .as_secs();
    let start = review.reviewed_at_epoch;
    let end = review.expires_at_epoch;
    let snapshot = sha(raw);
    require(
        review.format == 2
            && review.catalogue == current
            && review.catalogue_sha256 == snapshot
            && start <= now
            && now < end
            && end - start <= WINDOW
            && (3..=128).contains(&review.reviewer.trim().len())
            && !review.reviewer.chars().any(char::is_control)
            && digest(&review.deployment_evidence_sha256)
            && digest(&review.caller_audit_sha256)
            && digest(&review.recovery_evidence_sha256)
            && review.deployment_evidence_sha256 != review.caller_audit_sha256
            && review.deployment_evidence_sha256 != review.recovery_evidence_sha256
            && review.caller_audit_sha256 != review.recovery_evidence_sha256
            && review.private_business_implementations_only
            && review.public_facades_retired
            && review.rust_routes_and_roles_verified
            && review.no_access_authorization_or_integrity_role
            && review.no_clients_workers_cron_edge_or_fallbacks
            && review.no_sql_dynamic_or_policy_callers
            && review.ddl_and_caller_changes_frozen
            && review.approve_restrict_only,
    )?;
    let signatures = current.signatures()?.join(",\n ");
    let names = current
        .requested
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let sql = query(&names)?;
    // The operator must supply the same external approval pin at execution.
    // Avoid a writable intermediate object and validate the entire snapshot
    // under a non-waiting catalogue lock before a single atomic DROP.
    writeln!(
        out,
        r#"\set ON_ERROR_STOP on
begin;
{SETTINGS}
set local transaction_timeout='60s';
select 1 / ((:'approved_private_retirement_sha256' = '{pin}')::int);
lock table pg_catalog.pg_proc in share row exclusive mode nowait;
select 1 / (coalesce(encode(sha256(convert_to(snapshot::text,'UTF8')),'hex')='{snapshot}'
 and extract(epoch from clock_timestamp()) >= {start}
 and extract(epoch from clock_timestamp()) < {end},false)::int)
from ({sql}) reviewed;
drop function {signatures} restrict;
commit;"#
    )
}

pub(super) fn inventory_query(names: &[&str]) -> io::Result<String> {
    for name in names {
        pin(name)?;
    }
    snapshot(names)
}

pub(super) fn inventory(
    raw: &str,
    names: &[&str],
    report: &mut super::retirement_inventory::Report,
) -> io::Result<()> {
    let c: Catalogue = serde_json::from_str(raw).map_err(|_| reject())?;
    require(
        c.format == 2
            && c.pins_sha256 == sha(PINS.as_bytes())
            && c.requested == names
            && c.registry_sha256 == registry(),
    )?;
    report.source(
        &c.system_identifier,
        &c.database,
        c.database_oid,
        c.server_version,
        &c.routine_set_sha256,
    )?;
    for f in c.functions {
        require(names.binary_search(&f.name.as_str()).is_ok())?;
        let mut blocks = Vec::new();
        if !f.independent {
            blocks.push("dependency");
        }
        if !f.no_text_callers {
            blocks.push("source-reference");
        }
        if f.input_oids.len() > 100 || f.input_oids.iter().any(|&v| input_type(v).is_err()) {
            blocks.push("input-type");
        }
        if f.oid == 0 || !digest(&f.metadata_sha256) || !digest(&f.definition_sha256) {
            blocks.push("definition");
        }

        if !f.unique_private_name {
            blocks.push("overload");
        }
        if !f.public_name_absent {
            blocks.push("public-entry");
        }
        if !f.ordinary_business_entry {
            blocks.push("routine-kind");
        }
        if !f.restricted_acl {
            blocks.push("access");
        }
        let (args, hash) = pin(&f.name)?;
        let inputs = f
            .input_oids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        if args != inputs || hash != f.definition_sha256 {
            blocks.push("baseline");
        }
        report.record("private", f.name, f.oid, blocks)?;
    }
    Ok(())
}
