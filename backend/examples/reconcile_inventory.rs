//! Offline equivalent of scripts/revamp/reconcile-inventory.mjs.
//! Compare literal RPC names with public catalogue identities. The caller
//! supplies source and catalogue exports from the intended revisions.

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str =
    "Usage: reconcile_inventory --source <source.json> --catalogue <catalogue.json>";
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const OBJECT_KINDS: &[&str] = &[
    "schema",
    "relation",
    "routine",
    "policy",
    "trigger",
    "constraint",
    "index",
    "sequence",
    "extension",
];
const GRANT_KINDS: &[&str] = &["schema", "relation", "routine", "column", "future_default"];
const CAVEATS: [&str; 4] = [
    "Matches use exact, case-sensitive names of public catalogue routines. A match can include any pg_proc routine kind.",
    "Source candidates are syntactic evidence. Overload resolution, argument compatibility, runtime routing, deployment, permissions, and external consumers require separate evidence.",
    "no-static-call-candidate-found describes the supplied source inventory only. Determining whether a routine is unused requires separate evidence.",
    "The caller is responsible for pairing the source revision with the intended catalogue replay.",
];

type Checked<T> = Result<T, String>;

fn paths(args: &[OsString]) -> Checked<(&Path, &Path)> {
    let (mut source, mut catalogue) = (None, None);
    for pair in args.chunks(2) {
        let target = match pair[0].to_str() {
            Some("--source") if source.is_none() => &mut source,
            Some("--catalogue") if catalogue.is_none() => &mut catalogue,
            _ => return Err(format!("Unknown or repeated option {:?}", pair[0])),
        };
        let path = pair
            .get(1)
            .filter(|s| !s.is_empty() && !s.as_encoded_bytes().starts_with(b"--"))
            .ok_or_else(|| format!("Missing path for {}", pair[0].to_string_lossy()))?;
        *target = Some(Path::new(path));
    }
    source.zip(catalogue).ok_or_else(|| USAGE.into())
}

fn decode(bytes: &[u8]) -> Checked<Value> {
    // Windows PowerShell redirection may produce BOM-marked UTF-16LE.
    let decoded;
    let text = if let Some(body) = bytes.strip_prefix(b"\xff\xfe") {
        let (pairs, remainder) = body.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err("invalid UTF-16LE text".into());
        }
        let units = pairs.iter().copied().map(u16::from_le_bytes);
        decoded = char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| "invalid UTF-16LE text")?;
        decoded.as_str()
    } else {
        std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| "invalid UTF-8 text")?
    };
    serde_json::from_str(text).map_err(|e| format!("invalid JSON at {}:{}", e.line(), e.column()))
}

fn read_json(path: &Path) -> Checked<Value> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err("expected a regular file of at most 64 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != metadata.len() {
        return Err("file changed size during read".into());
    }
    decode(&bytes)
}

fn array<'a>(value: &'a Value, field: &str) -> Checked<&'a [Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{field} must be an array"))
}

fn strings(value: &Value, field: &str) -> Checked<()> {
    if !array(value, field)?.iter().all(Value::is_string) {
        return Err(format!("{field} must contain only strings"));
    }
    Ok(())
}

fn not_empty(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.is_empty())
}

fn validate_source(source: &Value) -> Checked<()> {
    if !source["revision"].as_str().is_some_and(|s| {
        matches!(s.len(), 40 | 64)
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return Err("source.revision must be a full lowercase Git object ID".into());
    }
    let scope = &source["scope"];
    strings(&scope["roots"], "source.scope.roots")?;
    if !scope["includesTests"].is_boolean() || !scope["note"].is_string() {
        return Err("source.scope requires boolean includesTests and string note".into());
    }
    for field in ["candidates", "edgeEntrypoints"] {
        let sites = array(&source[field], &format!("source.{field}"))?;
        for (index, site) in sites.iter().enumerate() {
            let label = format!("source.{field}[{index}]");
            if !not_empty(&site["path"]) {
                return Err(format!("{label}.path must be a nonempty string"));
            }
            // Match Number.isSafeInteger, including JSON numbers written as 1.0.
            if !site["line"].as_f64().is_some_and(|line| {
                (1.0..=9_007_199_254_740_991.0).contains(&line) && line.fract() == 0.0
            }) {
                return Err(format!("{label}.line must be a positive safe integer"));
            }
            if field == "edgeEntrypoints" {
                if site["kind"] != "deno-serve" || site.get("name") != Some(&Value::Null) {
                    return Err(format!("{label} requires kind deno-serve and null name"));
                }
            } else {
                if !matches!(
                    site["kind"].as_str(),
                    Some("browser-rpc" | "edge-rpc" | "edge-invoke" | "realtime-channel")
                ) {
                    return Err(format!("{label}.kind is unsupported"));
                }
                if !matches!(site.get("name"), Some(Value::String(_) | Value::Null)) {
                    return Err(format!("{label}.name must be a string or null"));
                }
            }
        }
    }
    Ok(())
}

// Keep the identity fields separate. Punctuation inside PostgreSQL identifiers
// must never produce a collision, including for non-public overloads.
struct Routine<'a> {
    name: &'a str,
    detail: &'a str,
    kind: &'a str,
}

fn public_routines(catalogue: &Value) -> Checked<Vec<Routine<'_>>> {
    if catalogue["format_version"].as_f64() != Some(1.0) {
        return Err("catalogue.format_version must be 1".into());
    }
    let scope = &catalogue["scope"];
    for field in ["application_schemas", "boundary_relations", "limits"] {
        strings(&scope[field], &format!("catalogue.scope.{field}"))?;
    }
    if !scope["extensions"].is_string() {
        return Err("catalogue.scope.extensions must be a string".into());
    }
    let mut identities = BTreeSet::new();
    let mut public = Vec::new();
    for (field, kinds) in [("objects", OBJECT_KINDS), ("grants", GRANT_KINDS)] {
        let rows = array(&catalogue[field], &format!("catalogue.{field}"))?;
        for (index, row) in rows.iter().enumerate() {
            let label = format!("catalogue.{field}[{index}]");
            let kind = row["kind"].as_str().unwrap_or_default();
            if !kinds.contains(&kind) {
                return Err(format!("{label}.kind is unsupported"));
            }
            let global = field == "grants"
                && kind == "future_default"
                && row.get("schema") == Some(&Value::Null);
            if !global && !not_empty(&row["schema"]) {
                return Err(format!("{label}.schema must be a nonempty string"));
            }
            let name = row["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{label}.name must be a nonempty string"))?;
            let detail = row["detail"]
                .as_str()
                .ok_or_else(|| format!("{label}.detail must be a string"))?;
            if !row["data"].is_object() {
                return Err(format!("{label}.data must be an object"));
            }
            if field != "objects" || kind != "routine" {
                continue;
            }
            let Some(routine_kind @ ("f" | "p" | "a" | "w")) = row["data"]["kind"].as_str() else {
                return Err(format!("{label}.data.kind is unsupported"));
            };
            let schema = row["schema"].as_str().ok_or("missing routine schema")?;
            if !identities.insert((schema, name, detail)) {
                return Err(format!("{label} duplicates routine identity"));
            }
            if schema == "public" {
                public.push(Routine {
                    name,
                    detail,
                    kind: routine_kind,
                });
            }
        }
    }
    // JavaScript relational comparison sorts by UTF-16 code units.
    public.sort_unstable_by(|a, b| {
        a.name
            .encode_utf16()
            .cmp(b.name.encode_utf16())
            .then_with(|| a.detail.encode_utf16().cmp(b.detail.encode_utf16()))
    });
    Ok(public)
}

#[derive(Default)]
struct Overloads {
    rows: Vec<Value>,
    matched: bool,
    bytes: u64,
}

fn reconcile(mut source: Value, catalogue: &Value) -> Checked<Value> {
    let routines = public_routines(catalogue)?;
    let mut groups = BTreeMap::<&str, Overloads>::new();
    let mut order = Vec::new();
    for routine in routines {
        let group = groups.entry(routine.name).or_default();
        if group.rows.is_empty() {
            order.push(routine.name);
        }
        let row = json!({
            "schema": "public", "name": routine.name, "detail": routine.detail, "kind": routine.kind,
        });
        group.bytes += row.to_string().len() as u64;
        group.rows.push(row);
    }
    // A small pair of exports can otherwise expand quadratically when many
    // sites repeat one overloaded name. Charge only the copied match rows.
    let mut remaining = MAX_BYTES;
    let sites = source["candidates"]
        .as_array_mut()
        .ok_or("missing source candidates")?;
    for site in sites {
        if !matches!(site["kind"].as_str(), Some("browser-rpc" | "edge-rpc")) {
            continue;
        }
        let (status, matches): (&str, &[Value]) = match site["name"].as_str() {
            None => ("dynamic-name", &[]),
            Some(name) => match groups.get_mut(name) {
                None => ("unmatched", &[]),
                Some(group) => {
                    remaining = remaining
                        .checked_sub(group.bytes)
                        .ok_or("expanded routine matches exceed 64 MiB")?;
                    group.matched = true;
                    let status = if group.rows.len() == 1 {
                        "unique-name"
                    } else {
                        "overloaded-name"
                    };
                    (status, &group.rows)
                }
            },
        };
        site["reconciliation"] = json!({"status": status, "routines": matches});
    }
    let mut public = Vec::new();
    for name in order {
        let group = groups.remove(name).ok_or("missing routine group")?;
        let state = if group.matched {
            "static-name-candidate-present"
        } else {
            "no-static-call-candidate-found"
        };
        for mut row in group.rows {
            row["static_call_state"] = json!(state);
            public.push(row);
        }
    }
    let mut report = json!({
        "format_version": 1,
        "source": {"revision": source["revision"], "scope": source["scope"]},
        "catalogue": {"format_version": 1, "scope": catalogue["scope"]},
        "caveats": CAVEATS,
    });
    report["candidates"] = source["candidates"].take();
    report["edgeEntrypoints"] = source["edgeEntrypoints"].take();
    report["public_routines"] = Value::Array(public);
    Ok(report)
}

fn run() -> Checked<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let (source, catalogue) = paths(&args)?;
    let source = read_json(source).map_err(|e| format!("source inventory: {e}"))?;
    validate_source(&source)?;
    let catalogue = read_json(catalogue).map_err(|e| format!("catalogue inventory: {e}"))?;
    let report = reconcile(source, &catalogue)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer_pretty(&mut out, &report).map_err(|e| e.to_string())?;
    writeln!(out)
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Inventory reconciliation failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> Value {
        json!({
            "revision": "a".repeat(40),
            "scope": {"roots":["src"], "includesTests":true, "note":""},
            "candidates": [
                {"path":"a","line":2,"kind":"browser-rpc","name":"read"},
                {"path":"a","line":2,"kind":"edge-rpc","name":null},
                {"path":"a","line":2,"kind":"edge-rpc","name":""},
                {"path":"a","line":2,"kind":"browser-rpc","name":"Read"},
                {"path":"a","line":2,"kind":"edge-invoke","name":"unused"},
                {"path":"a","line":2,"kind":"realtime-channel","name":"read"},
                {"path":"a","line":2,"kind":"edge-rpc","name":"one","extra":42},
                {"path":"a","line":2,"kind":"browser-rpc","name":"read"},
            ],
            "edgeEntrypoints":[{"path":"b","line":1,"kind":"deno-serve","name":null}],
        })
    }

    fn routine(schema: &str, name: &str, detail: &str) -> Value {
        json!({"schema":schema,"name":name,"detail":detail,"kind":"routine",
            "data":{"kind":"f","definition":"private body"}})
    }

    fn catalogue() -> Value {
        json!({
            "format_version":1,
            "scope":{"application_schemas":["public","private"],"boundary_relations":[],
                "limits":[],"extensions":""},
            "objects":[
                routine("public","read","x uuid"), routine("private","Read",""),
                routine("public","unused",""), routine("public","read",""),
                routine("public","one",""),
            ],
            "grants":[{"schema":null,"kind":"future_default","name":"owner","detail":"f","data":{}}],
        })
    }

    #[test]
    fn exact_public_names_preserve_source_order_and_all_overloads() {
        let input = source();
        validate_source(&input).unwrap();
        let report = reconcile(input.clone(), &catalogue()).unwrap();
        let sites = &report["candidates"];
        assert_eq!(sites.as_array().unwrap().len(), 8);
        assert_eq!(sites[0], sites[7]);
        assert_eq!(
            sites[0]["reconciliation"],
            json!({
                "status":"overloaded-name","routines":[
                    {"schema":"public","name":"read","detail":"","kind":"f"},
                    {"schema":"public","name":"read","detail":"x uuid","kind":"f"},
                ]
            })
        );
        assert_eq!(
            sites[1]["reconciliation"],
            json!({"status":"dynamic-name","routines":[]})
        );
        for index in [2, 3] {
            assert_eq!(sites[index]["reconciliation"]["status"], "unmatched");
        }
        for index in [4, 5] {
            assert_eq!(sites[index], input["candidates"][index]);
        }
        assert_eq!(sites[6]["reconciliation"]["status"], "unique-name");
        assert_eq!(sites[6]["extra"], 42);
        assert_eq!(report["edgeEntrypoints"], input["edgeEntrypoints"]);
        let public = report["public_routines"].as_array().unwrap();
        assert_eq!(public.len(), 4);
        assert_eq!(
            public[3]["static_call_state"],
            "no-static-call-candidate-found"
        );
        assert!(
            public[..3]
                .iter()
                .all(|r| r["static_call_state"] == "static-name-candidate-present")
        );
        assert!(!report.to_string().contains("private body"));
    }

    #[test]
    fn order_matches_utf16_and_includes_all_routine_kinds() {
        let mut c = catalogue();
        c["objects"] = json!([
            routine("public", "\u{e000}", ""),
            routine("public", "\u{10000}", ""),
            routine("public", "n", "\u{e000}"),
            routine("public", "n", "\u{10000}"),
        ]);
        for (i, kind) in ["f", "w", "p", "a"].iter().enumerate() {
            c["objects"][i]["data"]["kind"] = json!(kind);
        }
        let report = reconcile(source(), &c).unwrap();
        let kinds: Vec<_> = report["public_routines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["a", "p", "w", "f"]);
    }

    #[test]
    fn rejects_missing_or_invalid_source_fields_and_unsafe_lines() {
        for line in [
            json!(-1),
            json!(0),
            json!(1.1),
            json!(9_007_199_254_740_992_u64),
            json!("1"),
        ] {
            let mut s = source();
            s["candidates"][0]["line"] = line;
            assert!(validate_source(&s).is_err());
        }
        for field in ["edgeEntrypoints", "candidates"] {
            let mut s = source();
            s[field][0].as_object_mut().unwrap().remove("name");
            assert!(validate_source(&s).is_err());
        }
        let mut s = source();
        s["revision"] = json!("f".repeat(64));
        s["candidates"][0]["line"] = json!(1.0);
        validate_source(&s).unwrap();
        s["revision"] = json!("A".repeat(40));
        assert!(validate_source(&s).is_err());
    }

    #[test]
    fn validates_private_identities_grants_and_catalogue_envelope() {
        let mut c = catalogue();
        let mut duplicate = c["objects"][1].clone();
        duplicate["data"]["kind"] = json!("p");
        c["objects"].as_array_mut().unwrap().push(duplicate);
        assert!(public_routines(&c).is_err());
        for (pointer, value) in [
            ("/format_version", json!(2)),
            ("/scope/limits", json!([42])),
            ("/objects/1/data/kind", json!("x")),
            ("/grants/0/kind", json!("schema")),
            ("/grants/0/data", json!([])),
            ("/objects/1/detail", Value::Null),
        ] {
            let mut c = catalogue();
            *c.pointer_mut(pointer).unwrap() = value;
            assert!(public_routines(&c).is_err(), "{pointer}");
        }
    }

    #[test]
    fn accepts_utf8_and_bom_marked_utf16le_but_rejects_malformed_input() {
        let text = r#"{"name":"ä🌍"}"#;
        let mut wide = vec![0xff, 0xfe];
        wide.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let expected = decode(text.as_bytes()).unwrap();
        assert_eq!(decode(&wide).unwrap(), expected);
        assert_eq!(
            decode(format!("\u{feff}{text}").as_bytes()).unwrap(),
            expected
        );
        for bytes in [&b"\xff\xfe\x00"[..], b"\xff\xfe\x00\xd8", b"\xff", b"{"] {
            assert!(decode(bytes).is_err());
        }
    }

    #[test]
    fn parses_native_paths_in_either_order_and_rejects_invalid_flags() {
        let good = [
            "--catalogue",
            r"C:\my files\cat.json",
            "--source",
            "src.json",
        ]
        .map(OsString::from);
        assert_eq!(
            paths(&good).unwrap(),
            (Path::new("src.json"), Path::new(r"C:\my files\cat.json"))
        );
        for args in [
            vec!["--source", "a", "--source", "b"],
            vec!["--source", "a", "--other", "b"],
            vec!["--source", "--catalogue", "a"],
            vec!["--source", "a", "--catalogue"],
            vec!["--catalogue", "a", "--source", ""],
            vec!["--catalogue", "a"],
        ] {
            assert!(paths(&args.into_iter().map(OsString::from).collect::<Vec<_>>()).is_err());
        }
    }
}
