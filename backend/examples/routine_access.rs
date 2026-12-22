//! Offline Phase 1 comparison. Each directory must contain the three UTF-8
//! exports from catalogue_inventory, catalogue_dependencies and catalogue_access.
//! Compare the exported privileges, never infer actor authorization or calls.
//! Usage: routine_access <before-directory> <after-directory>

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const ROLES: [&str; 3] = ["anon", "authenticated", "service_role"];
const SCHEMAS: [&str; 2] = ["public", "private"];
const KINDS: [&str; 4] = ["f", "w", "a", "p"];
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const USAGE: &str = "Usage: routine_access <before-directory> <after-directory>";
type Checked<T> = Result<T, String>;

fn sha256(bytes: &[u8]) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}

fn read_export(path: &Path) -> Checked<(Value, String)> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return Err("expected a regular file of at most 64 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != info.len() {
        return Err("export changed size while reading".into());
    }
    let content = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let doc = serde_json::from_slice(content)
        .map_err(|e| format!("invalid JSON at {}:{}", e.line(), e.column()))?;
    Ok((doc, sha256(&bytes)))
}

fn rows<'a>(doc: &'a Value, field: &str) -> Checked<&'a [Value]> {
    doc[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("expected array {field}"))
}

fn string<'a>(row: &'a Value, field: &str) -> Checked<&'a str> {
    row[field]
        .as_str()
        .filter(|s| !s.contains('\0'))
        .ok_or_else(|| format!("expected string {field}"))
}

fn name<'a>(row: &'a Value, field: &str) -> Checked<&'a str> {
    let s = string(row, field)?;
    if s.is_empty() {
        return Err(format!("empty {field}"));
    }
    Ok(s)
}

fn flag(row: &Value, field: &str) -> Checked<bool> {
    row[field]
        .as_bool()
        .ok_or_else(|| format!("expected boolean {field}"))
}

fn scope(doc: &Value, field: &str, expected: &[&str]) -> Checked<()> {
    let values = rows(&doc["scope"], field)?;
    if values.len() != expected.len()
        || !expected
            .iter()
            .all(|v| values.iter().any(|x| x.as_str() == Some(*v)))
    {
        return Err(format!("invalid export scope: {field}"));
    }
    Ok(())
}

fn checked_name<'a>(row: &'a Value, field: &str, allowed: &[&str]) -> Checked<&'a str> {
    let value = name(row, field)?;
    if !allowed.contains(&value) {
        return Err(format!("unexpected {field}"));
    }
    Ok(value)
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Identity {
    schema: String,
    name: String,
    arguments: String,
}

impl Identity {
    fn from_row(row: &Value, routine: &str, args: &str) -> Checked<Self> {
        Ok(Self {
            schema: checked_name(row, "schema", &SCHEMAS)?.into(),
            name: name(row, routine)?.into(),
            // The empty string is the identity of a zero-argument routine.
            arguments: string(row, args)?.into(),
        })
    }

    fn report(&self, before: Option<&Value>, after: Option<&Value>) -> Value {
        json!({
            "schema": self.schema, "name": self.name, "identity_arguments": self.arguments,
            "before": before, "after": after,
        })
    }
}

fn search_path(config: &Value) -> Checked<Option<&str>> {
    if config.is_null() {
        return Ok(None);
    }
    let mut path = None;
    for setting in config.as_array().ok_or("invalid configuration")? {
        let (key, value) = setting
            .as_str()
            .and_then(|s| s.split_once('='))
            .filter(|(k, _)| !k.is_empty())
            .ok_or("invalid routine setting")?;
        if key.eq_ignore_ascii_case("search_path") && path.replace(value).is_some() {
            return Err("duplicate search_path".into());
        }
    }
    Ok(path)
}

fn routine(data: &Value) -> Checked<Value> {
    let kind = checked_name(data, "kind", &KINDS)?;
    let digest = match (kind, data.get("definition"), data.get("aggregate")) {
        ("a", Some(Value::Null), Some(aggregate)) if aggregate.is_object() => {
            sha256(aggregate.to_string().as_bytes())
        }
        ("a", _, _) => return Err("invalid aggregate implementation".into()),
        (_, Some(Value::String(sql)), Some(Value::Null)) if !sql.trim().is_empty() => {
            sha256(sql.as_bytes())
        }
        _ => return Err("missing or invalid routine definition".into()),
    };
    let config = data.get("configuration").ok_or("missing configuration")?;
    Ok(json!({
        "kind": kind,
        "owner": name(data, "owner")?,
        "security_definer": flag(data, "security_definer")?,
        "search_path": search_path(config)?,
        "definition_sha256": digest,
        "access": {},
    }))
}

type Routines = BTreeMap<Identity, Value>;

fn catalogue(doc: &Value) -> Checked<Routines> {
    let mut routines = BTreeMap::new();
    for row in rows(doc, "objects")? {
        if name(row, "kind")? != "routine" {
            continue;
        }
        let key = Identity::from_row(row, "name", "detail")?;
        let facts = routine(&row["data"]).map_err(|e| format!("{key:?}: {e}"))?;
        if routines.insert(key, facts).is_some() {
            return Err("duplicate catalogue routine identity".into());
        }
    }
    if routines.is_empty() {
        return Err("empty routine catalogue".into());
    }
    // Declared ACLs can change while the three effective checks stay equal.
    for row in rows(doc, "grants")? {
        if name(row, "kind")? != "routine" {
            continue;
        }
        let key = Identity::from_row(row, "name", "detail")?;
        let facts = routines.get_mut(&key).ok_or("orphan routine ACL")?;
        if facts.get("acl_sha256").is_some() {
            return Err("duplicate routine ACL".into());
        }
        let acl = &row["data"];
        flag(acl, "acl_is_null")?;
        rows(acl, "entries")?;
        facts["acl_sha256"] = json!(sha256(acl.to_string().as_bytes()));
    }
    if routines.values().any(|v| v.get("acl_sha256").is_none()) {
        return Err("missing routine ACL".into());
    }
    Ok(routines)
}

fn role<'a>(row: &'a Value, exists: &str) -> Checked<&'a str> {
    let who = checked_name(row, "role", &ROLES)?;
    if !flag(row, exists)? {
        return Err(format!("expected role {who} does not exist"));
    }
    Ok(who)
}

fn access(doc: &Value, routines: &mut Routines) -> Checked<Value> {
    scope(doc, "expected_roles", &ROLES)?;
    scope(doc, "routine_kinds", &KINDS)?;
    let mut roles = BTreeMap::new();
    for row in rows(doc, "roles")? {
        let who = role(row, "exists")?;
        let attrs = json!({"login": flag(row, "login")?, "bypassrls": flag(row, "bypassrls")?});
        if roles.insert(who, attrs).is_some() {
            return Err("duplicate role".into());
        }
    }
    if roles.len() != ROLES.len() {
        return Err("missing role".into());
    }
    let mut usage = BTreeMap::new();
    for row in rows(doc, "schema_usage")? {
        let key = (
            checked_name(row, "schema", &SCHEMAS)?,
            role(row, "role_exists")?,
        );
        if usage.insert(key, flag(row, "usage")?).is_some() {
            return Err("duplicate schema usage".into());
        }
    }
    if usage.len() != SCHEMAS.len() * ROLES.len() {
        return Err("missing schema usage".into());
    }
    for row in rows(doc, "routine_execute")? {
        let key = Identity::from_row(row, "routine", "identity_arguments")?;
        let who = role(row, "role_exists")?;
        let facts = routines.get_mut(&key).ok_or("orphan routine access")?;
        if facts["kind"] != name(row, "kind")?
            || facts["security_definer"] != flag(row, "security_definer")?
        {
            return Err(format!("inconsistent access metadata for {key:?}"));
        }
        if facts["access"].get(who).is_some() {
            return Err(format!("duplicate access for {key:?} and {who}"));
        }
        let execute = flag(row, "execute")?;
        let schema_usage = usage[&(key.schema.as_str(), who)];
        facts["access"][who] = json!({
            "execute": execute, "schema_usage": schema_usage,
            "execute_and_usage": execute && schema_usage
        });
    }
    for (key, facts) in routines {
        for who in ROLES {
            if facts["access"].get(who).is_none() {
                return Err(format!("missing access for {key:?} and {who}"));
            }
        }
    }
    let usage_rows: Vec<_> = usage
        .into_iter()
        .map(|((schema, who), value)| json!({"schema": schema, "role": who, "usage": value}))
        .collect();
    Ok(json!({"roles": roles, "schema_usage": usage_rows}))
}

// pg_identify_object returns qualified type signatures, unlike the named
// arguments in the other exports. Preserve these edges independently.
fn address(value: &Value) -> Checked<(Value, bool)> {
    let kind = name(value, "type")?;
    let identity = name(value, "identity")?;
    for field in ["schema", "name"] {
        if !matches!(value.get(field), Some(Value::String(_) | Value::Null)) {
            return Err(format!("invalid dependency {field}"));
        }
    }
    let is_routine = matches!(
        kind,
        "function" | "procedure" | "aggregate" | "window function"
    );
    let in_scope = is_routine && SCHEMAS.contains(&name(value, "schema")?);
    Ok((
        json!({
            "type": kind, "schema": value["schema"], "name": value["name"], "identity": identity,
        }),
        in_scope,
    ))
}

type Edges = BTreeMap<String, Value>;

fn dependencies(doc: &Value) -> Checked<Edges> {
    let mut edges = BTreeMap::new();
    for row in rows(doc, "dependencies")? {
        let (source, from_routine) = address(&row["source"])?;
        let (referenced, to_routine) = address(&row["referenced"])?;
        if from_routine || to_routine {
            let edge = json!({
                "source": source, "referenced": referenced,
                "deptype": name(row, "deptype")?, "origin": name(row, "origin")?,
            });
            if edges.insert(edge.to_string(), edge).is_some() {
                return Err("duplicate routine dependency".into());
            }
        }
    }
    Ok(edges)
}

struct Snapshot {
    routines: Routines,
    edges: Edges,
    summary: Value,
}

fn load(dir: &Path) -> Checked<Snapshot> {
    let mut hashes = BTreeMap::new();
    let mut export = |file: &'static str| -> Checked<Value> {
        let (doc, hash) = read_export(&dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
        if doc["format_version"].as_u64() != Some(1) {
            return Err(format!("{file}: expected format_version 1"));
        }
        scope(&doc, "application_schemas", &SCHEMAS)?;
        hashes.insert(file, hash);
        Ok(doc)
    };
    let mut routines = catalogue(&export("catalogue.json")?)?;
    let permissions = access(&export("catalogue-routine-access.json")?, &mut routines)?;
    let edges = dependencies(&export("catalogue-dependencies.json")?)?;
    let summary = json!({
        "sha256": hashes, "routines": routines.len(), "routine_dependencies": edges.len(),
        "permissions": permissions,
    });
    Ok(Snapshot {
        routines,
        edges,
        summary,
    })
}

fn difference<'a>(left: &'a Edges, right: &Edges) -> Vec<&'a Value> {
    left.iter()
        .filter_map(|(key, edge)| (!right.contains_key(key)).then_some(edge))
        .collect()
}

fn compare(before: &Snapshot, after: &Snapshot) -> Value {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    let identities: BTreeSet<_> = before
        .routines
        .keys()
        .chain(after.routines.keys())
        .collect();
    for key in identities {
        let old = before.routines.get(key);
        let new = after.routines.get(key);
        match (old, new) {
            (None, Some(_)) => added.push(key.report(old, new)),
            (Some(_), None) => removed.push(key.report(old, new)),
            (Some(a), Some(b)) if a != b => {
                let mut row = key.report(old, new);
                let mut fields: Vec<_> = a
                    .as_object()
                    .into_iter()
                    .flat_map(|obj| obj.keys())
                    .filter(|field| a[*field] != b[*field])
                    .collect();
                fields.sort_unstable();
                row["changed_fields"] = json!(fields);
                changed.push(row);
            }
            _ => {}
        }
    }
    json!({
        "format_version": 1,
        "before": before.summary, "after": after.summary,
        "counts": {
            "added": added.len(), "removed": removed.len(), "changed": changed.len(),
            "unchanged": before.routines.len() - removed.len() - changed.len(),
        },
        "added": added, "removed": removed, "changed": changed,
        "routine_dependencies": {
            "added": difference(&after.edges, &before.edges),
            "removed": difference(&before.edges, &after.edges),
        },
        "limits": [
            "EXECUTE and schema USAGE do not prove routability, authorization or invocation.",
            "Only direct exported dependency edges involving application routines are compared. PostgreSQL object addresses are not joined to named argument signatures.",
            "No dynamic SQL, source callers or external consumers are inferred. Verify export provenance separately."
        ],
    })
}

fn run() -> Checked<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let [old, new] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let before = load(Path::new(old)).map_err(|e| format!("before: {e}"))?;
    let after = load(Path::new(new)).map_err(|e| format!("after: {e}"))?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer_pretty(&mut out, &compare(&before, &after)).map_err(|e| e.to_string())?;
    writeln!(out)
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("routine_access: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(signatures: &[&str]) -> (Value, Value) {
        let mut objects = vec![];
        let mut grants = vec![];
        let mut execute = vec![];
        for args in signatures {
            objects.push(json!({
                "kind": "routine", "schema": "public", "name": "sample", "detail": args,
                "data": {
                    "kind": "f", "owner": "postgres", "security_definer": false,
                    "configuration": ["search_path=\"\"", "TimeZone=UTC"],
                    "definition": "sensitive routine body", "aggregate": null,
                },
            }));
            grants.push(json!({
                "kind": "routine", "schema": "public", "name": "sample", "detail": args,
                "data": {"acl_is_null": false, "entries": []},
            }));
            for who in ROLES {
                execute.push(json!({
                    "schema": "public", "routine": "sample", "identity_arguments": args,
                    "kind": "f", "security_definer": false, "role": who,
                    "role_exists": true, "execute": true,
                }));
            }
        }
        let mut usage = vec![];
        let mut roles = vec![];
        for who in ROLES {
            roles.push(json!({"role": who, "exists": true, "login": false, "bypassrls": false}));
            for schema in SCHEMAS {
                usage.push(json!({
                    "schema": schema, "role": who, "role_exists": true, "usage": who != "anon",
                }));
            }
        }
        (
            json!({"objects": objects, "grants": grants}),
            json!({
                "scope": {"expected_roles": ROLES, "routine_kinds": KINDS},
                "roles": roles, "schema_usage": usage, "routine_execute": execute,
            }),
        )
    }

    fn snapshot(c: &Value, a: &Value) -> Checked<Snapshot> {
        let mut routines = catalogue(c)?;
        let summary = access(a, &mut routines)?;
        Ok(Snapshot {
            routines,
            edges: BTreeMap::new(),
            summary,
        })
    }

    #[test]
    fn exact_overloads_and_boolean_privileges_without_raw_sql() {
        let (old, access_old) = fixture(&["", "x text", "x uuid"]);
        let (mut new, mut access_new) = fixture(&["x integer", "x text", ""]);
        new["objects"][1]["data"]["definition"] = json!("different private body");
        access_new["routine_execute"][3]["execute"] = json!(false);
        let before = snapshot(&old, &access_old).unwrap();
        let after = snapshot(&new, &access_new).unwrap();
        let delta = compare(&before, &after);
        assert_eq!(
            delta["counts"],
            json!({"added":1,"removed":1,"changed":1,"unchanged":1})
        );
        assert_eq!(delta["added"][0]["identity_arguments"], "x integer");
        assert_eq!(delta["removed"][0]["identity_arguments"], "x uuid");
        let row = &delta["changed"][0];
        assert_eq!(row["identity_arguments"], "x text");
        assert_eq!(
            row["changed_fields"],
            json!(["access", "definition_sha256"])
        );
        assert_eq!(row["before"]["search_path"], "\"\"");
        assert_eq!(
            row["before"]["access"]["anon"],
            json!({
                "execute": true, "schema_usage": false, "execute_and_usage": false,
            })
        );
        assert!(!delta.to_string().contains("body"));
        assert_eq!(compare(&after, &after)["counts"]["unchanged"], 3);
    }

    #[test]
    fn report_missing_role_before_its_nullable_attributes() {
        let (_, mut doc) = fixture(&["x uuid"]);
        doc["roles"][0] = json!({"role":"anon","exists":false,"login":null,"bypassrls":null});
        assert_eq!(
            access(&doc, &mut Routines::new()).unwrap_err(),
            "expected role anon does not exist"
        );
    }

    #[test]
    fn reject_missing_duplicate_and_inconsistent_rows() {
        let (c, a) = fixture(&["x uuid", "x text"]);
        for key in ["roles", "schema_usage", "routine_execute"] {
            let mut bad = a.clone();
            bad[key].as_array_mut().unwrap().pop();
            assert!(snapshot(&c, &bad).is_err(), "missing {key}");
            bad[key].as_array_mut().unwrap().push(a[key][0].clone());
            assert!(snapshot(&c, &bad).is_err(), "duplicate {key}");
        }
        for key in ["grants", "objects"] {
            let mut bad = c.clone();
            bad[key][1] = c[key][0].clone();
            assert!(snapshot(&bad, &a).is_err(), "duplicate {key}");
        }
        for (field, wrong) in [
            ("identity_arguments", json!("uuid")),
            ("security_definer", json!(true)),
            ("role_exists", json!(false)),
            ("execute", Value::Null),
            ("role", json!("other")),
            ("kind", json!("p")),
        ] {
            let mut bad = a.clone();
            bad["routine_execute"][0][field] = wrong;
            assert!(snapshot(&c, &bad).is_err(), "{field}");
        }
        let mut bad = a.clone();
        bad["roles"][0]["exists"] = json!(false);
        assert!(snapshot(&c, &bad).is_err());
        bad = a.clone();
        bad["scope"]["expected_roles"][0] = json!("authenticated");
        assert!(snapshot(&c, &bad).is_err());
    }

    #[test]
    fn detect_owner_security_and_path_changes_across_shuffled_exports() {
        let (mut c, mut a) = fixture(&["", "x date"]);
        let before = snapshot(&c, &a).unwrap();
        c["objects"][0]["data"]["owner"] = json!("new_owner");
        c["objects"][0]["data"]["configuration"] = Value::Null;
        c["objects"][0]["data"]["security_definer"] = json!(true);
        for row in &mut a["routine_execute"].as_array_mut().unwrap()[..3] {
            row["security_definer"] = json!(true);
        }
        let expected = compare(&before, &snapshot(&c, &a).unwrap());
        c["objects"].as_array_mut().unwrap().reverse();
        a["routine_execute"].as_array_mut().unwrap().reverse();
        assert_eq!(expected, compare(&before, &snapshot(&c, &a).unwrap()));
        assert_eq!(
            expected["changed"][0]["changed_fields"],
            json!(["owner", "search_path", "security_definer"])
        );
        assert!(search_path(&json!(["search_path=x", "search_path=y"])).is_err());
    }

    #[test]
    fn dependency_addresses_remain_distinct_without_name_inference() {
        let edge = |identity: &str| {
            json!({
                "origin": "direct", "deptype": "n",
                "source": {"name": null, "schema": "private", "type": "function", "identity": identity},
                "referenced": {"name": "plpgsql", "schema": null, "type": "language", "identity": "plpgsql"},
            })
        };
        let a = edge("private.sample(pg_catalog.uuid)");
        let b = edge("private.sample(text)");
        let old = dependencies(&json!({"dependencies": [a]})).unwrap();
        let new = dependencies(&json!({"dependencies": [b, a]})).unwrap();
        assert_eq!(difference(&new, &old), vec![&b]);
        assert!(dependencies(&json!({"dependencies": [a, a]})).is_err());
    }
}
