//! Validate an offline routine classification cohort against the exact
//! catalogue bytes. The optional owner queues missing identities for review.
//! This checks coverage and evidence presence only. The optional scalar
//! wrapper preview does not establish exposure, use or cutover readiness.

#[path = "routine_classification/triggers.rs"]
mod triggers;
#[path = "routine_classification/wrappers.rs"]
mod wrappers;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "Usage: routine_classification --catalogue <catalogue.json> --classifications <classifications.json> [--unreviewed-owner <review owner>] [--direct-wrapper-candidates] [--paired-trigger-bindings <second-catalogue.json>]";
const MAX_BYTES: u64 = 16 * 1024 * 1024;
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
const CLASSES: [&str; 5] = [
    "SQL_KEEP",
    "RUST_MOVE",
    "SPLIT",
    "RETIRE_CANDIDATE",
    "UNKNOWN",
];
const QUESTION: &str = "Which callers, authorization, data effects and tests establish a classification for this signature?";
type Checked<T> = Result<T, String>;

struct Options<'a> {
    catalogue: &'a Path,
    classifications: &'a Path,
    owner: Option<&'a str>,
    direct_wrappers: bool,
    paired: Option<&'a Path>,
}

// ECMAScript trim includes the BOM and excludes Unicode NEXT LINE. Keep the
// original strings, including whitespace, when reporting accepted input.
fn js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn has_content(value: &str) -> bool {
    !value.contains('\0') && !value.trim_matches(js_whitespace).is_empty()
}

fn options(args: &[OsString]) -> Checked<Options<'_>> {
    let (mut catalogue, mut classifications, mut owner, mut paired) = (None, None, None, None);
    let mut direct_wrappers = false;
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        if flag == "--direct-wrapper-candidates" {
            if direct_wrappers {
                return Err(USAGE.into());
            }
            direct_wrappers = true;
            continue;
        }
        let value = args.next().filter(|v| !v.is_empty()).ok_or(USAGE)?;
        match flag.to_str() {
            Some("--catalogue") if catalogue.is_none() => catalogue = Some(Path::new(value)),
            Some("--classifications") if classifications.is_none() => {
                classifications = Some(Path::new(value));
            }
            Some("--unreviewed-owner") if owner.is_none() => {
                owner = Some(value.to_str().filter(|s| has_content(s)).ok_or(USAGE)?);
            }
            Some("--paired-trigger-bindings") if paired.is_none() => {
                paired = Some(Path::new(value))
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok(Options {
        catalogue: catalogue.ok_or(USAGE)?,
        classifications: classifications.ok_or(USAGE)?,
        owner,
        direct_wrappers,
        paired,
    })
}

fn bounded_read(reader: impl Read, size: u64) -> Checked<Vec<u8>> {
    if size > MAX_BYTES {
        return Err(format!("exceeds {MAX_BYTES} bytes"));
    }
    let mut bytes = Vec::with_capacity(size as usize + 1);
    reader
        .take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != size {
        return Err("changed size during read".into());
    }
    Ok(bytes)
}

fn read_bytes(path: &Path) -> Checked<Vec<u8>> {
    if !path.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected a regular file".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A FIFO swapped in between the path check and open must not block.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("expected a regular file".into());
    }
    bounded_read(file, metadata.len())
}

fn decode(bytes: &[u8]) -> Checked<Value> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        .map_err(|_| "contains invalid UTF-8")?;
    serde_json::from_str(text).map_err(|_| "contains invalid JSON".into())
}

fn digest(bytes: &[u8]) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}

fn version(doc: &Value, label: &str) -> Checked<()> {
    if doc["format_version"].as_f64() != Some(1.0) {
        return Err(format!("{label}.format_version must be 1"));
    }
    Ok(())
}

fn text<'a>(row: &'a Value, field: &str, label: &str) -> Checked<&'a str> {
    row[field]
        .as_str()
        .filter(|s| !s.contains('\0'))
        .ok_or_else(|| format!("{label}.{field} must be a string without NUL"))
}

// Compare tuple fields independently to preserve quoted names and zero args.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Identity<'a> {
    schema: &'a str,
    name: &'a str,
    args: &'a str,
}

impl Identity<'_> {
    fn js_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.schema
            .cmp(other.schema)
            .then_with(|| self.name.encode_utf16().cmp(other.name.encode_utf16()))
            .then_with(|| self.args.encode_utf16().cmp(other.args.encode_utf16()))
    }
}

fn identity<'a>(row: &'a Value, arguments: &str, label: &str) -> Checked<Identity<'a>> {
    let schema = text(row, "schema", label)?;
    let name = text(row, "name", label)?;
    if !matches!(schema, "public" | "private") {
        return Err(format!("{label}.schema must be public or private"));
    }
    if name.is_empty() {
        return Err(format!("{label}.name must be a nonempty name"));
    }
    Ok(Identity {
        schema,
        name,
        args: text(row, arguments, label)?,
    })
}

fn routine_keys(catalogue: &Value) -> Checked<BTreeSet<Identity<'_>>> {
    version(catalogue, "catalogue")?;
    let schemas = &catalogue["scope"]["application_schemas"];
    if !schemas.as_array().is_some_and(|s| {
        s.len() == 2 && s.iter().any(|v| v == "public") && s.iter().any(|v| v == "private")
    }) {
        return Err(
            "catalogue.scope.application_schemas must contain exactly public and private".into(),
        );
    }
    let objects = catalogue["objects"]
        .as_array()
        .ok_or("catalogue.objects must be an array")?;
    let mut keys = BTreeSet::new();
    for (index, row) in objects.iter().enumerate() {
        let label = format!("catalogue.objects[{index}]");
        let kind = text(row, "kind", &label)?;
        if !OBJECT_KINDS.contains(&kind) {
            return Err(format!("{label}.kind must be a supported object kind"));
        }
        if !row["data"].is_object() {
            return Err(format!("{label}.data must be an object"));
        }
        if kind != "routine" {
            // Non-routine objects can belong to a managed boundary schema.
            for field in ["schema", "name"] {
                if text(row, field, &label)?.is_empty() {
                    return Err(format!("{label}.{field} must be a nonempty name"));
                }
            }
            text(row, "detail", &label)?;
            continue;
        }
        if !matches!(row["data"]["kind"].as_str(), Some("f" | "p" | "a" | "w")) {
            return Err(format!(
                "{label}.data.kind must be a supported routine kind"
            ));
        }
        if !keys.insert(identity(row, "detail", &label)?) {
            return Err(format!("{label} duplicates a catalogue routine identity"));
        }
    }
    Ok(keys)
}

struct Unknown<'a> {
    key: Identity<'a>,
    owner: &'a str,
    question: &'a str,
}

struct Report<'a> {
    sha256: &'a str,
    routine_count: usize,
    counts: [usize; CLASSES.len()],
    missing: Option<usize>,
    unknowns: Vec<Unknown<'a>>,
}

fn classify<'a>(
    document: &'a Value,
    sha256: &'a str,
    keys: &BTreeSet<Identity<'a>>,
    owner: Option<&'a str>,
) -> Checked<Report<'a>> {
    version(document, "classifications")?;
    let pin = document["catalogue_sha256"]
        .as_str()
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or("classifications.catalogue_sha256 must be a lowercase SHA-256 hex digest")?;
    if pin != sha256 {
        return Err(format!("Catalogue SHA-256 mismatch (expected {sha256})"));
    }
    let records = document["records"]
        .as_array()
        .ok_or("classifications.records must be an array")?;
    let mut counts = [0; CLASSES.len()];
    let mut seen = BTreeSet::new();
    let mut unknowns = Vec::new();
    for (index, row) in records.iter().enumerate() {
        let label = format!("classifications.records[{index}]");
        let key = identity(row, "identity_args", &label)?;
        if !seen.insert(key) {
            return Err(format!("{label} duplicates a classification identity"));
        }
        if !keys.contains(&key) {
            return Err(format!(
                "{label} identifies a routine absent from the catalogue"
            ));
        }
        let class = text(row, "classification", &label)?;
        let bucket = CLASSES
            .iter()
            .position(|c| *c == class)
            .ok_or_else(|| format!("{label}.classification must be a supported classification"))?;
        if !row["evidence"].as_array().is_some_and(|refs| {
            !refs.is_empty() && refs.iter().all(|v| v.as_str().is_some_and(has_content))
        }) {
            return Err(format!(
                "{label}.evidence must be a nonempty array of nonblank references"
            ));
        }
        if class == "UNKNOWN" {
            let reviewer = text(row, "owner", &label)?;
            let question = text(row, "open_question", &label)?;
            if !has_content(reviewer) {
                return Err(format!("{label}.owner must be a named owner"));
            }
            if !has_content(question) {
                return Err(format!(
                    "{label}.open_question must be a nonblank open question"
                ));
            }
            unknowns.push(Unknown {
                key,
                owner: reviewer,
                question,
            });
        }
        counts[bucket] += 1;
    }

    let missing = keys.len() - seen.len();
    if let Some(reviewer) = owner {
        unknowns.extend(keys.difference(&seen).map(|&key| Unknown {
            key,
            owner: reviewer,
            question: QUESTION,
        }));
        counts[CLASSES.len() - 1] += missing;
    } else if missing > 0 {
        return Err(format!("Missing classifications for {missing} routine(s)"));
    }
    // Case-sensitive JavaScript string comparison uses UTF-16 code units.
    unknowns.sort_unstable_by(|a, b| a.key.js_cmp(&b.key));
    Ok(Report {
        sha256,
        routine_count: keys.len(),
        counts,
        missing: owner.map(|_| missing),
        unknowns,
    })
}

impl Report<'_> {
    // Preserve JSON.stringify's field order and indentation. The owner is
    // borrowed once, even if an entire catalogue needs review. Encode all
    // strings with serde_json and stream only after both inputs validate.
    fn write(
        &self,
        out: &mut impl Write,
        preview: Option<&Value>,
        paired: Option<&Value>,
    ) -> io::Result<()> {
        writeln!(out, "{{")?;
        writeln!(out, "  \"format_version\": 1,")?;
        writeln!(out, "  \"catalogue_sha256\": {},", json!(self.sha256))?;
        writeln!(out, "  \"routine_count\": {},", self.routine_count)?;
        writeln!(out, "  \"counts\": {{")?;
        for (i, class) in CLASSES.iter().enumerate() {
            let comma = if i + 1 == CLASSES.len() { "" } else { "," };
            writeln!(out, "    \"{class}\": {}{comma}", self.counts[i])?;
        }
        writeln!(out, "  }},")?;
        if let Some(count) = self.missing {
            writeln!(out, "  \"unreviewed_count\": {count},")?;
        }
        write!(out, "  \"outstanding_unknowns\": [")?;
        for (index, row) in self.unknowns.iter().enumerate() {
            if index != 0 {
                write!(out, ",")?;
            }
            writeln!(out, "\n    {{")?;
            writeln!(out, "      \"schema\": {},", json!(row.key.schema))?;
            writeln!(out, "      \"name\": {},", json!(row.key.name))?;
            writeln!(out, "      \"identity_args\": {},", json!(row.key.args))?;
            writeln!(out, "      \"owner\": {},", json!(row.owner))?;
            writeln!(out, "      \"open_question\": {}", json!(row.question))?;
            write!(out, "    }}")?;
        }
        if !self.unknowns.is_empty() {
            write!(out, "\n  ")?;
        }
        writeln!(out, "],")?;
        write!(out, "  \"cutover_readiness\": \"not_assessed\"")?;
        if let Some(preview) = preview {
            write!(out, ",\n  \"direct_wrapper_candidates\": {preview}")?;
        }
        if let Some(paired) = paired {
            write!(out, ",\n  \"paired_trigger_bindings\": {paired}")?;
        }
        writeln!(out)?;
        writeln!(out, "}}")
    }
}

fn run() -> Checked<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let opts = options(&args)?;
    let bytes = read_bytes(opts.catalogue).map_err(|e| format!("catalogue: {e}"))?;
    let sha256 = digest(&bytes);
    let catalogue = decode(&bytes).map_err(|e| format!("catalogue {e}"))?;
    drop(bytes);
    let keys = routine_keys(&catalogue)?;
    let records = read_bytes(opts.classifications)
        .and_then(|bytes| decode(&bytes))
        .map_err(|e| format!("classifications: {e}"))?;
    let report = classify(&records, &sha256, &keys, opts.owner)?;
    let preview = opts
        .direct_wrappers
        .then(|| wrappers::preview(&catalogue, &records, &sha256))
        .transpose()?;
    let paired = opts
        .paired
        .map(|path| {
            let bytes = read_bytes(path).map_err(|e| format!("paired catalogue: {e}"))?;
            let second_digest = digest(&bytes);
            let second = decode(&bytes).map_err(|e| format!("paired catalogue {e}"))?;
            triggers::compare(&catalogue, &second, &sha256, &second_digest)
        })
        .transpose()?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    report
        .write(&mut out, preview.as_ref(), paired.as_ref())
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Routine classification check failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routine(schema: &str, name: &str, args: &str) -> Value {
        json!({"kind":"routine","schema":schema,"name":name,"detail":args,
            "data":{"kind":"f","definition":"private SQL body"}})
    }

    fn catalogue() -> Value {
        json!({
            "format_version": 1,
            "scope": {"application_schemas":["private","public"]},
            "objects":[
                routine("public","routine","arg uuid"),
                routine("public","routine","arg text"),
                routine("public","routine",""),
                {"kind":"relation","schema":"storage","name":"objects","detail":"","data":{}}
            ]
        })
    }

    fn cohort(catalogue: &Value) -> Value {
        json!({
            "format_version":1,
            "catalogue_sha256":digest(catalogue.to_string().as_bytes()),
            "records":[
                {"schema":"public","name":"routine","identity_args":"arg uuid",
                 "classification":"SQL_KEEP","evidence":["fixture classification"]},
                {"schema":"public","name":"routine","identity_args":"arg text",
                 "classification":"UNKNOWN","evidence":["fixture unresolved"],
                 "owner":"Prior reviewer","open_question":"Any external callers?"}
            ]
        })
    }

    fn check(c: &Value, doc: &Value, owner: Option<&str>) -> Checked<String> {
        let keys = routine_keys(c)?;
        let sha256 = digest(c.to_string().as_bytes());
        let report = classify(doc, &sha256, &keys, owner)?;
        let mut bytes = vec![];
        report.write(&mut bytes, None, None).unwrap();
        Ok(String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn preview_adds_one_field_after_complete_validation() {
        let c = catalogue();
        let doc = cohort(&c);
        let keys = routine_keys(&c).unwrap();
        let sha256 = digest(c.to_string().as_bytes());
        let report = classify(&doc, &sha256, &keys, Some("DB")).unwrap();
        let mut bytes = vec![];
        let preview = wrappers::preview(&c, &doc, &sha256).unwrap();
        report.write(&mut bytes, Some(&preview), None).unwrap();
        let mut actual = decode(&bytes).unwrap();
        let extra = actual
            .as_object_mut()
            .unwrap()
            .remove("direct_wrapper_candidates");
        assert_eq!(
            extra,
            Some(json!({"catalogue_sha256":sha256,"count":0,"candidates":[]}))
        );
        assert_eq!(
            actual,
            decode(check(&c, &doc, Some("DB")).unwrap().as_bytes()).unwrap()
        );
    }

    #[test]
    fn both_optional_outputs_are_emitted_together_without_changing_base_fields() {
        let c = catalogue();
        let doc = cohort(&c);
        let keys = routine_keys(&c).unwrap();
        let sha = digest(c.to_string().as_bytes());
        let report = classify(&doc, &sha, &keys, Some("DB")).unwrap();
        let mut bytes = vec![];
        let preview = json!({"count":0,"candidates":[]});
        let paired = json!({"attached_routine_count":0,"groups":[]});
        report
            .write(&mut bytes, Some(&preview), Some(&paired))
            .unwrap();
        let both = decode(&bytes).unwrap();
        assert_eq!(both["direct_wrapper_candidates"], preview);
        assert_eq!(both["paired_trigger_bindings"], paired);
        let base = decode(check(&c, &doc, Some("DB")).unwrap().as_bytes()).unwrap();
        let mut expected = base.as_object().unwrap().clone();
        expected.insert("direct_wrapper_candidates".into(), preview);
        expected.insert("paired_trigger_bindings".into(), paired);
        assert_eq!(both, Value::Object(expected));
    }

    #[test]
    fn missing_overloads_require_an_owner_and_preserve_explicit_unknowns() {
        let c = catalogue();
        let doc = cohort(&c);
        assert_eq!(
            check(&c, &doc, None).unwrap_err(),
            "Missing classifications for 1 routine(s)"
        );
        let text = check(&c, &doc, Some("Database review")).unwrap();
        assert!(!text.contains("private SQL body"));
        assert!(!text.contains("fixture unresolved"));
        let report = decode(text.as_bytes()).unwrap();
        assert_eq!(
            report,
            json!({
                "format_version":1,"catalogue_sha256":doc["catalogue_sha256"],"routine_count":3,
                "counts":{"SQL_KEEP":1,"RUST_MOVE":0,"SPLIT":0,"RETIRE_CANDIDATE":0,"UNKNOWN":2},
                "unreviewed_count":1,
                "outstanding_unknowns":[
                    {"schema":"public","name":"routine","identity_args":"","owner":"Database review","open_question":QUESTION},
                    {"schema":"public","name":"routine","identity_args":"arg text","owner":"Prior reviewer","open_question":"Any external callers?"}
                ],
                "cutover_readiness":"not_assessed"
            })
        );
    }

    #[test]
    fn complete_coverage_counts_every_class_and_omits_queue_count_in_strict_mode() {
        let mut c = catalogue();
        let mut records = vec![];
        c["objects"] = json!([]);
        for (i, class) in CLASSES.iter().enumerate() {
            let name = format!("routine {i}");
            c["objects"]
                .as_array_mut()
                .unwrap()
                .push(routine("private", &name, ""));
            records.push(json!({"schema":"private","name":name,"identity_args":"",
                "classification":class,"evidence":["reviewed"],"owner":"DB","open_question":"Next?"}));
        }
        let mut doc = cohort(&c);
        doc["records"] = json!(records);
        let text = check(&c, &doc, None).unwrap();
        let report = decode(text.as_bytes()).unwrap();
        assert!(report.get("unreviewed_count").is_none());
        assert_eq!(report["outstanding_unknowns"].as_array().unwrap().len(), 1);
        for class in CLASSES {
            assert_eq!(report["counts"][class], 1);
        }
        doc["records"][4]["classification"] = json!("RUST_MOVE");
        let text = check(&c, &doc, Some("DB")).unwrap();
        assert!(text.contains("  \"unreviewed_count\": 0,\n  \"outstanding_unknowns\": [],\n"));
        assert!(text.ends_with("  \"cutover_readiness\": \"not_assessed\"\n}\n"));
    }

    #[test]
    fn literal_identity_fields_sort_as_utf16_and_escape_json_strings() {
        let mut c = catalogue();
        c["objects"] = json!([
            routine("public", "n", "\u{e000}"),
            routine("public", "n", "\u{10000}"),
            routine("public", "n,\n\"", ""),
            routine("private", "n", ""),
            routine("public", "\u{e000}", ""),
            routine("public", "\u{10000}", ""),
        ]);
        let mut doc = cohort(&c);
        doc["records"] = json!([]);
        let text = check(&c, &doc, Some("A \"reviewer\"\n")).unwrap();
        let rows = &decode(text.as_bytes()).unwrap()["outstanding_unknowns"];
        assert_eq!(rows[0]["schema"], "private");
        assert_eq!(rows[1]["identity_args"], "\u{10000}");
        assert_eq!(rows[2]["identity_args"], "\u{e000}");
        assert_eq!(rows[3]["name"], "n,\n\"");
        assert_eq!(rows[4]["name"], "\u{10000}");
        assert_eq!(rows[5]["name"], "\u{e000}");
        assert_eq!(rows[0]["owner"], "A \"reviewer\"\n");
    }

    #[test]
    fn rejects_bad_envelopes_nonroutine_rows_and_doubled_identities() {
        let c = catalogue();
        for (pointer, value) in [
            ("/format_version", json!(2)),
            ("/scope/application_schemas", json!(["public", "public"])),
            ("/objects/0/schema", json!("storage")),
            ("/objects/0/name", json!("")),
            ("/objects/0/detail", json!("bad\0args")),
            ("/objects/0/data/kind", json!("x")),
            ("/objects/1", c["objects"][0].clone()),
            ("/objects/3/data", Value::Null),
            ("/objects/3/kind", json!("unsupported")),
            ("/objects/3/name", json!("n\0")),
        ] {
            let mut bad = c.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(routine_keys(&bad).is_err(), "{pointer}");
        }
    }

    #[test]
    fn queue_mode_never_waives_evidence_identity_or_digest_checks() {
        let c = catalogue();
        let doc = cohort(&c);
        for (pointer, value) in [
            ("/format_version", json!("1")),
            ("/catalogue_sha256", json!("A".repeat(64))),
            ("/catalogue_sha256", json!("0".repeat(64))),
            ("/records/0/identity_args", json!("uuid")),
            ("/records/0/schema", json!("private")),
            ("/records/0/classification", json!("KEEP")),
            ("/records/0/evidence", json!([])),
            ("/records/0/evidence", json!(["ok", "\u{feff} "])),
            ("/records/0/evidence", json!([null])),
            ("/records/1", doc["records"][0].clone()),
            ("/records/1/owner", json!(" \t\n")),
            ("/records/1/open_question", json!("why\0")),
        ] {
            let mut bad = doc.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(check(&c, &bad, Some("DB")).is_err(), "{pointer}");
        }
    }

    #[test]
    fn raw_digest_includes_bom_and_trailing_whitespace_and_reads_are_bounded() {
        let c = catalogue();
        let bytes = format!("\u{feff}{c}\n").into_bytes();
        assert_eq!(decode(&bytes).unwrap(), c);
        let mut doc = cohort(&c);
        let keys = routine_keys(&c).unwrap();
        let sha256 = digest(&bytes);
        assert!(classify(&doc, &sha256, &keys, Some("DB")).is_err());
        doc["catalogue_sha256"] = json!(sha256);
        assert!(classify(&doc, &sha256, &keys, Some("DB")).is_ok());
        assert!(decode(b"\xff").is_err());
        assert!(decode(b"{").is_err());
        assert!(decode(br#""\ud800""#).is_err());
        assert!(bounded_read(&b"ab"[..], 1).is_err());
        assert!(bounded_read(&b"ab"[..], 3).is_err());
        assert!(bounded_read(io::empty(), MAX_BYTES + 1).is_err());
        assert_eq!(bounded_read(&b"ab"[..], 2).unwrap(), b"ab");
    }

    #[test]
    fn accepts_native_paths_and_rejects_repeated_blank_or_unsupported_options() {
        let args = [
            "--classifications",
            "class.json",
            "--catalogue",
            r"C:\my files\cat.json",
        ]
        .map(OsString::from);
        let parsed = options(&args).unwrap();
        assert_eq!(parsed.catalogue, Path::new(r"C:\my files\cat.json"));
        assert!(parsed.owner.is_none());
        assert!(!parsed.direct_wrappers);
        let with_pair = [
            "--catalogue",
            "a",
            "--classifications",
            "b",
            "--paired-trigger-bindings",
            "second.json",
        ]
        .map(OsString::from);
        assert_eq!(
            options(&with_pair).unwrap().paired,
            Some(Path::new("second.json"))
        );
        for index in [0, 2, 4] {
            let mut good = args.to_vec();
            good.insert(index, "--direct-wrapper-candidates".into());
            assert!(options(&good).unwrap().direct_wrappers);
        }
        for extra in [
            vec!["--unreviewed-owner", "\u{feff}\t"],
            vec!["--unreviewed-owner"],
            vec!["--catalogue", "again"],
            vec!["--unreviewed-owner", "A", "--unreviewed-owner", "B"],
            vec!["--direct-wrapper-candidates", "--direct-wrapper-candidates"],
            vec![
                "--paired-trigger-bindings",
                "one",
                "--paired-trigger-bindings",
                "two",
            ],
            vec!["--paired-trigger-bindings"],
            vec!["--unknown", "a"],
        ] {
            let mut bad = args.to_vec();
            bad.extend(extra.into_iter().map(OsString::from));
            assert!(options(&bad).is_err());
        }
        assert!(options(&args[..2]).is_err());
        assert!(has_content("\u{85}"));
    }
}
