//! Offline, operator-only RPC retirement planner. Never connect, execute,
//! infer approvals from route coverage or widen a grant. All inputs are
//! checked before emitting even the first byte of a retirement script.
use luminovia_backend::invoice_repository::PortalRequest;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 128 * 1024;
pub(super) const MAX_BATCH: usize = 32;
const MAX_WINDOW: u64 = 86400;

pub(super) fn reject() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "RPC retirement refused: incomplete, changed, expired or out-of-scope review",
    )
}
pub(super) fn require(check: bool) -> io::Result<()> {
    if check { Ok(()) } else { Err(reject()) }
}
pub(super) fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        && !s.bytes().all(|b| b == b'0')
}
pub(super) fn read(path: &str) -> io::Result<Vec<u8>> {
    require(std::fs::symlink_metadata(path)?.is_file())?;
    let f = File::open(path)?;
    let meta = f.metadata()?;
    require(meta.is_file() && (1..=LIMIT).contains(&meta.len()))?;
    let mut bytes = Vec::new();
    f.take(LIMIT + 1).read_to_end(&mut bytes)?;
    require(bytes.len() as u64 == meta.len())?;
    Ok(bytes)
}
pub(super) fn registry() -> String {
    let mut routes = PortalRequest::paths().copied().collect::<Vec<_>>();
    routes.sort_unstable();
    sha(routes.join("\n").as_bytes())
}
pub(super) fn names_ok(names: &[&str]) -> io::Result<()> {
    require((1..=MAX_BATCH).contains(&names.len()) && names.windows(2).all(|p| p[0] < p[1]))?;
    for name in names {
        require(
            (1..=63).contains(&name.len())
                && name.as_bytes()[0].is_ascii_lowercase()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                && PortalRequest::contains(&format!("/rest/v1/rpc/{name}")),
        )?;
    }
    Ok(())
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Routine {
    name: String,
    oid: u32,
    input_oids: Vec<u32>,
    definition_sha256: String,
    metadata_sha256: String,
    unique_public_name: bool,
    ordinary_named_function: bool,
    authenticated_only: bool,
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
    public_postgrest_facades_only: bool,
    rust_routes_and_roles_verified: bool,
    no_unported_clients_or_fallbacks: bool,
    no_cron_edge_private_or_policy_callers: bool,
    no_string_or_dynamic_callers: bool,
    ddl_and_caller_changes_frozen: bool,
    approve_restrict_only: bool,
}

// A fixed set of built-in types. Never interpolate pg_get_function_arguments,
// a regprocedure spelling, arbitrary type names or a signed free-form string.
pub(super) fn input_type(oid: u32) -> io::Result<&'static str> {
    Ok(match oid {
        16 => "bool",
        20 => "int8",
        21 => "int2",
        23 => "int4",
        25 => "text",
        114 => "json",
        700 => "float4",
        701 => "float8",
        1000 => "bool[]",
        1005 => "int2[]",
        1007 => "int4[]",
        1009 => "text[]",
        1015 => "varchar[]",
        1016 => "int8[]",
        1043 => "varchar",
        1082 => "date",
        1083 => "time",
        1114 => "timestamp",
        1184 => "timestamptz",
        1186 => "interval",
        1700 => "numeric",
        2950 => "uuid",
        2951 => "uuid[]",
        3802 => "jsonb",
        3807 => "jsonb[]",
        _ => return Err(reject()),
    })
}
impl Catalogue {
    fn signatures(&self) -> io::Result<Vec<String>> {
        let names = self
            .requested
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        names_ok(&names)?;
        require(
            self.format == 1
                && self
                    .system_identifier
                    .parse::<u64>()
                    .is_ok_and(|id| id != 0)
                && !self.database.is_empty()
                && self.database_oid != 0
                && self.server_version / 10000 == 17
                && self.registry_sha256 == registry()
                && digest(&self.routine_set_sha256)
                && names.len() == self.functions.len(),
        )?;
        let mut signatures = Vec::new();
        for (name, f) in names.into_iter().zip(&self.functions) {
            require(
                name == f.name
                    && f.oid != 0
                    && f.input_oids.len() <= 100
                    && digest(&f.definition_sha256)
                    && digest(&f.metadata_sha256)
                    && f.unique_public_name
                    && f.ordinary_named_function
                    && f.authenticated_only
                    && f.independent
                    && f.no_text_callers,
            )?;
            let args = f
                .input_oids
                .iter()
                .map(|&oid| input_type(oid).map(|t| format!("pg_catalog.{t}")))
                .collect::<io::Result<Vec<_>>>()?;
            signatures.push(format!(r#"public."{name}"({})"#, args.join(",")));
        }
        Ok(signatures)
    }
}

// Read and recheck the identical query. Include names even for missing
// functions, so trimming a blocked candidate cannot silently shrink a batch.
// Never export a routine body, comment, ACL, config value or application row.
fn query(names: &[&str]) -> io::Result<String> {
    names_ok(names)?;
    snapshot(names)
}

// Full inventories are read-only. The separate execution planner still
// validates its small, explicitly selected batch before composing any DDL.
fn snapshot(names: &[&str]) -> io::Result<String> {
    for chunk in names.chunks(MAX_BATCH) {
        names_ok(chunk)?;
    }
    require(!names.is_empty() && names.windows(2).all(|pair| pair[0] < pair[1]))?;
    let requested = names.join("','");
    let routes = registry();
    Ok(format!(
        r#"with wanted as (
 select array['{requested}']::text[] as names
), routines as materialized (
 select p.oid,p.proname,p.pronamespace,p.prokind,p.proowner,p.proacl,
 p.prolang,p.pronargs,p.proargnames,p.proargtypes,p.proargmodes,p.provariadic,p.prorettype,
 encode(sha256(convert_to(to_jsonb(p)::text,'UTF8')),'hex') as metadata_hash,
 regexp_replace(lower(p.prosrc collate "C"),'[^a-z0-9_]+','','g') as source
 from pg_catalog.pg_proc p
), candidates as (
 select p.* from routines p cross join wanted w
 where p.pronamespace='public'::regnamespace and p.proname::text=any(w.names)
), facts as (
 select p.proname,p.oid,jsonb_build_object(
 'name',p.proname,'oid',p.oid::bigint,'input_oids',p.proargtypes::oid[]::bigint[],
 'definition_sha256',case when p.prokind='f' then
 encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex') else '' end,
 'metadata_sha256',p.metadata_hash,
 'unique_public_name',(select count(*)=1 from candidates x where x.proname=p.proname),
 'ordinary_named_function',coalesce(
 p.prokind='f' and p.proargmodes is null and p.provariadic=0
 and (p.pronargs=0 or (cardinality(p.proargnames)=p.pronargs
  and not exists(select from unnest(p.proargnames) a where a is null or a='')))
 and exists(select from pg_language l where l.oid=p.prolang and l.lanname in ('sql','plpgsql'))
 and exists(select from pg_type t where t.oid=p.prorettype and t.typtype<>'p'),false),
 'authenticated_only',coalesce(
 has_schema_privilege('authenticated',p.pronamespace,'USAGE')
 and has_function_privilege('authenticated',p.oid,'EXECUTE')
 and exists(select from aclexplode(p.proacl) a where a.grantee='authenticated'::regrole
  and a.privilege_type='EXECUTE' and not a.is_grantable)
 and not has_function_privilege('anon',p.oid,'EXECUTE')
 and not has_function_privilege('service_role',p.oid,'EXECUTE')
 and p.proowner not in ('authenticated'::regrole,'anon'::regrole,'service_role'::regrole)
 and not exists(select from aclexplode(coalesce(p.proacl,acldefault('f',p.proowner))) a
  where a.grantee<>p.proowner and (a.grantee<>'authenticated'::regrole or a.is_grantable)),false),
 'independent',not exists(select from pg_depend d
  where (d.refclassid='pg_proc'::regclass and d.refobjid=p.oid)
  or (d.classid='pg_proc'::regclass and d.objid=p.oid and d.deptype<>'n')),
 'no_text_callers',not exists(select from routines x where x.oid<>p.oid
  and strpos(x.source,p.proname::text)>0)
 ) as fact from candidates p
)
select jsonb_build_object(
 'format',1,'registry_sha256','{routes}',
 'system_identifier',(select system_identifier::text from pg_control_system()),
 'database',current_database(),'database_oid',(select oid::bigint from pg_database where datname=current_database()),
 'server_version',current_setting('server_version_num')::integer,
 'routine_set_sha256',(select encode(sha256(convert_to(string_agg(metadata_hash,'' order by oid),'UTF8')),'hex') from routines),
 'requested',(select names from wanted),
 'functions',coalesce((select jsonb_agg(fact order by proname::text collate "C",oid) from facts),'[]'::jsonb)
 ) as snapshot"#
    ))
}

pub(super) const SETTINGS: &str = "set local search_path=pg_catalog,pg_temp;
set local statement_timeout='30s';
set local lock_timeout='2s';
set local standard_conforming_strings=on;
set local datestyle='ISO, YMD';
set local timezone='UTC';";

pub(super) fn catalogue(out: &mut impl Write, names: &str) -> io::Result<()> {
    require(names.len() <= MAX_BATCH * 64)?;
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
        review.format == 1
            && review.catalogue == current
            && review.catalogue_sha256 == snapshot
            && start <= now
            && now < end
            && end - start <= MAX_WINDOW
            && (3..=128).contains(&review.reviewer.trim().len())
            && !review.reviewer.chars().any(char::is_control)
            && digest(&review.deployment_evidence_sha256)
            && digest(&review.caller_audit_sha256)
            && digest(&review.recovery_evidence_sha256)
            && review.deployment_evidence_sha256 != review.caller_audit_sha256
            && review.deployment_evidence_sha256 != review.recovery_evidence_sha256
            && review.caller_audit_sha256 != review.recovery_evidence_sha256
            && review.public_postgrest_facades_only
            && review.rust_routes_and_roles_verified
            && review.no_unported_clients_or_fallbacks
            && review.no_cron_edge_private_or_policy_callers
            && review.no_string_or_dynamic_callers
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
select 1 / ((:'approved_retirement_sha256' = '{pin}')::int);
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
    snapshot(names)
}

pub(super) fn inventory(
    raw: &str,
    names: &[&str],
    report: &mut super::retirement_inventory::Report,
) -> io::Result<()> {
    let c: Catalogue = serde_json::from_str(raw).map_err(|_| reject())?;
    require(c.format == 1 && c.requested == names && c.registry_sha256 == registry())?;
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

        if !f.unique_public_name {
            blocks.push("overload");
        }
        if !f.ordinary_named_function {
            blocks.push("routine-kind");
        }
        if !f.authenticated_only {
            blocks.push("access");
        }
        report.record("public", f.name, f.oid, blocks)?;
    }
    Ok(())
}
