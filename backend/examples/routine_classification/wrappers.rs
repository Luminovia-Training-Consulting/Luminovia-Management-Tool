//! Narrow syntactic preview of SQL invoker routines. Only named, unchanged
//! arguments and one direct scalar SELECT are eligible. No SQL is executed.

use super::{Checked, Identity, identity, js_whitespace};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

// The closing tag is fixed by the end of the definition. Search only for
// that tag instead of retrying a body scan at every AS clause.
fn dollar_body(definition: &str) -> Option<&str> {
    let sql = definition.trim_end_matches(js_whitespace);
    let tail = sql.strip_suffix('$')?;
    let end = tail.rfind('$')?;
    if !tail[end + 1..].bytes().all(word) {
        return None;
    }
    let (prefix, tag) = sql.split_at(end);
    for (offset, _) in prefix.match_indices(tag) {
        let head = &prefix[..offset];
        let trimmed = head.trim_end_matches(js_whitespace);
        if trimmed.len() != head.len()
            && let Some(before) = trimmed.strip_suffix("AS")
            && !before.as_bytes().last().is_some_and(|&b| word(b))
        {
            return Some(&prefix[offset + tag.len()..]);
        }
    }
    None
}

fn argument_name(part: &str) -> Option<&str> {
    let (name, ty) = part.trim_matches(js_whitespace).split_once(js_whitespace)?;
    if name.is_empty() || name.as_bytes()[0].is_ascii_digit() || !name.bytes().all(word) {
        return None;
    }
    let ty = ty.trim_matches(js_whitespace);
    match ty.strip_suffix("[]").unwrap_or(ty) {
        "bigint"
        | "boolean"
        | "date"
        | "integer"
        | "jsonb"
        | "numeric"
        | "text"
        | "timestamp with time zone"
        | "uuid" => Some(name),
        _ => None,
    }
}

fn forwarded_args<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let call = body.trim_matches(js_whitespace);
    let call = call
        .strip_suffix(';')
        .unwrap_or(call)
        .trim_end_matches(js_whitespace);
    let (keyword, target) = call.split_once(js_whitespace)?;
    // ECMAScript /iu folds long S and Kelvin sign into the ASCII letter range.
    if !keyword.eq_ignore_ascii_case("select")
        && !keyword
            .strip_prefix('ſ')
            .is_some_and(|s| s.eq_ignore_ascii_case("elect"))
    {
        return None;
    }
    let target = target.trim_start_matches(js_whitespace);
    let (schema, rest) = target.split_once('.')?;
    let (called, arguments) = rest.strip_suffix(')')?.split_once('(')?;
    if !schema.eq_ignore_ascii_case("private")
        || called.trim_end_matches(js_whitespace) != name
        || name.is_empty()
        || name.as_bytes()[0].is_ascii_digit()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | 'ſ' | 'K'))
    {
        return None;
    }
    Some(arguments)
}

fn direct_call(sql: &str, name: &str, signature: &str) -> bool {
    let Some(args) = dollar_body(sql).and_then(|body| forwarded_args(body, name)) else {
        return false;
    };
    if signature.is_empty() {
        return args.trim_matches(js_whitespace).is_empty();
    }
    // Equality with the validated argument name rejects casts, comments,
    // nesting, quotes, empty parts and reordered or transformed expressions.
    let mut supplied = args.split(',').map(|s| s.trim_matches(js_whitespace));
    for part in signature.split(',') {
        let Some(expected) = argument_name(part) else {
            return false;
        };
        if supplied.next() != Some(expected) {
            return false;
        }
    }
    supplied.next().is_none()
}

fn scalar(data: &Value) -> bool {
    data["kind"] == "f"
        && data.get("extension") == Some(&Value::Null)
        && data["returns_set"] == false
}

fn eligible(data: &Value, target: &Value) -> bool {
    scalar(data)
        && data["language"] == "sql"
        && data["security_definer"] == false
        && matches!(data["volatility"].as_str(), Some("s" | "v"))
        && matches!(data["configuration"].as_array().map(Vec::as_slice),
            Some([setting]) if setting == "search_path=\"\"")
        && scalar(target)
        && data["result"].as_str().is_some_and(|s| !s.is_empty())
        && data.get("result") == target.get("result")
        && data["volatility"] == target["volatility"]
}

// A malformed export must not smuggle arbitrary nested data into a preview.
fn check_metadata(public: &Value, target: &Value, acl: &Value) -> Checked<()> {
    for data in [public, target] {
        let config = &data["configuration"];
        if !data["owner"].is_string()
            || !data["security_definer"].is_boolean()
            || !(config.is_null()
                || config
                    .as_array()
                    .is_some_and(|items| items.iter().all(Value::is_string)))
        {
            return Err("invalid wrapper metadata".into());
        }
    }
    if !acl.is_null() {
        for entry in acl.as_array().ok_or("invalid routine ACL")? {
            for (field, value) in entry.as_object().ok_or("invalid routine grant")? {
                let valid = match field.as_str() {
                    "grantee" => value.is_string() || value.is_null(),
                    "grantor" | "privilege" => value.is_string(),
                    "grantable" | "is_public" => value.is_boolean(),
                    _ => false,
                };
                if !valid {
                    return Err("invalid routine grant field".into());
                }
            }
        }
    }
    Ok(())
}

// Project only the fields exposed by the original preview. Missing properties
// are omitted, while explicit nulls (including an absent ACL) are preserved.
fn fields(data: &Value, names: &[&str]) -> Value {
    let mut result = json!({});
    for &name in names {
        if let Some(value) = data.get(name) {
            result[name] = value.clone();
        }
    }
    result
}

fn candidate(
    key: Identity<'_>,
    data: &Value,
    target: &Value,
    acl: &Value,
    review: Option<&Value>,
) -> Value {
    let mut row = fields(data, &["result", "volatility"]);
    row["schema"] = json!(key.schema);
    row["name"] = json!(key.name);
    row["identity_args"] = json!(key.args);
    let mut security = fields(
        data,
        &[
            "language",
            "security_definer",
            "owner",
            "configuration",
            "extension",
        ],
    );
    security["declared_acl"] = acl.clone();
    row["security"] = security;
    let mut private = fields(
        target,
        &[
            "result",
            "volatility",
            "security_definer",
            "owner",
            "configuration",
        ],
    );
    private["schema"] = json!("private");
    private["name"] = json!(key.name);
    private["identity_args"] = json!(key.args);
    row["private_target"] = private;
    if let Some(review) = review {
        row["review_status"] = json!("explicit_classification");
        row["classification"] = review["classification"].clone();
    } else {
        row["review_status"] = json!("unreviewed_absent");
    }
    row
}

// The caller has already checked catalogue uniqueness, byte binding, record
// coverage and explicit UNKNOWN ownership before reaching this optional path.
pub(super) fn preview(catalogue: &Value, document: &Value, digest: &str) -> Checked<Value> {
    let mut acls = BTreeMap::new();
    if let Some(grants) = catalogue["grants"].as_array() {
        for row in grants {
            if row.is_null() {
                return Err("invalid catalogue.grants row".into());
            }
            if row["kind"] == "routine" {
                let key = identity(row, "detail", "catalogue.grants")?;
                if row["data"].is_null() {
                    return Err("missing catalogue.grants data".into());
                }
                acls.insert(key, &row["data"]["entries"]);
            }
        }
    }
    let mut reviewed = BTreeMap::new();
    for row in document["records"]
        .as_array()
        .ok_or("missing classification records")?
    {
        reviewed.insert(identity(row, "identity_args", "classifications")?, row);
    }
    let mut private = BTreeMap::new();
    let mut public = Vec::new();
    for row in catalogue["objects"]
        .as_array()
        .ok_or("missing catalogue objects")?
    {
        if row["kind"] == "routine" {
            let key = identity(row, "detail", "catalogue")?;
            if key.schema == "private" {
                private.insert(key, &row["data"]);
            } else {
                public.push((key, &row["data"]));
            }
        }
    }
    public.sort_unstable_by(|(left, _), (right, _)| left.js_cmp(right));
    let mut candidates = Vec::new();
    for (key, data) in public {
        let Some(&target) = private.get(&Identity {
            schema: "private",
            ..key
        }) else {
            continue;
        };
        if eligible(data, target)
            && data["definition"]
                .as_str()
                .is_some_and(|sql| direct_call(sql, key.name, key.args))
        {
            let acl = acls.get(&key).copied().unwrap_or(&Value::Null);
            check_metadata(data, target, acl)?;
            candidates.push(candidate(
                key,
                data,
                target,
                acl,
                reviewed.get(&key).copied(),
            ));
        }
    }
    let mut report = json!({"catalogue_sha256": digest, "count": candidates.len()});
    report["candidates"] = Value::Array(candidates);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_exported_scalar_shapes_and_single_dimension_arrays() {
        let cases = [
            (
                "internal_course_price",
                "p_job_id uuid",
                "CREATE OR REPLACE FUNCTION public.internal_course_price(p_job_id uuid)\n RETURNS jsonb\n LANGUAGE sql\n STABLE\n SET search_path TO ''\nAS $function$\n  select private.internal_course_price(p_job_id);\n$function$\n",
            ),
            (
                "prepare_notification_email",
                "p_id uuid, p_lease_token uuid",
                "AS $function$select private.prepare_notification_email(p_id,p_lease_token);$function$",
            ),
            (
                "finance_forecast",
                "p_from date, p_until date, p_pipeline_probability numeric",
                "AS $function$select private.finance_forecast(p_from,p_until,p_pipeline_probability);$function$",
            ),
            (
                "sample",
                "p_when timestamp with time zone, _ids uuid[], n integer",
                "AS $a1$\nSeLeCt PRIVATE.sample (p_when, _ids, n) ;\n$a1$",
            ),
            ("sample", "", "AS $$ SELECT private.sample( ) $$"),
        ];
        for (name, args, sql) in cases {
            assert!(direct_call(sql, name, args), "{name}");
        }
    }

    #[test]
    fn rejects_transformed_ambiguous_and_non_scalar_sql() {
        for body in [
            "SELECT private.other(a,b)",
            "SELECT private.Sample(a,b)",
            "SELECT private.sample(b,a)",
            "SELECT private.sample(a)",
            "SELECT private.sample(a,b,c)",
            "SELECT private.sample(a,b::text)",
            "SELECT private.sample(a,b())",
            "SELECT private.sample(a,'b')",
            "SELECT private.sample(a,b); SELECT 1",
            "WITH x AS (SELECT 1) SELECT private.sample(a,b)",
            "SELECT * FROM private.sample(a,b)",
            "SELECT private.sample(a,b) -- comment",
            "SELECT private.sample(\"a\",b)",
            "SELECT private.sample(a,b,)",
        ] {
            let sql = ["AS $x$", body, "$x$"].concat();
            assert!(!direct_call(&sql, "sample", "a uuid, b text"), "{body}");
        }
        for sql in [
            "RETURN private.sample(a)",
            "WAS $$SELECT private.sample(a)$$",
            "AS $tag$SELECT private.sample(a)$other$",
            "AS $$SELECT private.sample(a)$$;",
            "as $$SELECT private.sample(a)$$",
            "AS $bad-tag$SELECT private.sample(a)$bad-tag$",
        ] {
            assert!(!direct_call(sql, "sample", "a text"), "{sql}");
        }
        let many = format!("{}$end$", "AS $repeated$ ".repeat(20_000));
        assert!(dollar_body(&many).is_none());
    }

    #[test]
    fn unsupported_argument_types_and_unnamed_arguments_are_never_inferred() {
        for args in [
            "a text[][]",
            "a text []",
            "a character varying",
            "a numeric(8,2)",
            "a public.kind",
            "a uuid,",
            "a timestamp without time zone",
            "\"a\" uuid",
            "a",
            "a UUID",
            " a text , ",
            "a  text extra",
        ] {
            assert!(
                !direct_call("AS $$SELECT private.sample(a)$$", "sample", args),
                "{args}"
            );
        }
        for (name, ty) in [
            ("double", "precision"),
            ("character", "varying"),
            ("timestamp", "with time zone"),
        ] {
            assert!(!direct_call(
                &format!("AS $$SELECT private.sample({name})$$"),
                "sample",
                &format!("{name} {ty}")
            ));
        }
    }

    fn pair(args: &str) -> [Value; 2] {
        let public = json!({
            "schema":"public","name":"sample","kind":"routine","detail":args,
            "data":{"kind":"f","language":"sql","returns_set":false,"extension":null,
                "security_definer":false,"result":"jsonb","owner":"invoker_owner",
                "volatility":"s","configuration":["search_path=\"\""],
                "definition":"AS $tag$ SELECT private.sample(p_id); $tag$"}
        });
        let mut private = public.clone();
        private["schema"] = json!("private");
        private["data"]["owner"] = json!("private_owner");
        private["data"]["security_definer"] = json!(true);
        private["data"]["definition"] = json!("sensitive implementation");
        [public, private]
    }

    #[test]
    fn mixed_wrapper_cohort_is_sorted_and_preserves_review_status() {
        let mut objects = Vec::new();
        for (name, signature, args) in [
            (
                "named_timestamp",
                "p_when timestamp with time zone",
                "p_when",
            ),
            ("gamma", "p_id uuid", "p_id"),
            ("beta", "p_value integer, p_label text", "p_value, p_label"),
            ("delta", "p_id uuid", "p_id"),
            ("alpha", "", ""),
            ("missing_private", "", ""),
            ("overloaded", "p_id uuid", "p_id"),
        ] {
            let [mut public, mut private] = pair(signature);
            public["name"] = json!(name);
            private["name"] = json!(name);
            public["data"]["definition"] = json!(format!("AS $$ SELECT private.{name}({args}) $$"));
            objects.push(public);
            if name == "overloaded" {
                private["detail"] = json!("p_id text");
            }
            if name != "missing_private" {
                objects.push(private);
            }
        }
        let catalogue = json!({"objects": objects, "grants":[]});
        let review = json!({"records":[
            {"schema":"public","name":"alpha","identity_args":"","classification":"SQL_KEEP"},
            {"schema":"public","name":"delta","identity_args":"p_id uuid","classification":"UNKNOWN"}
        ]});
        let report = preview(&catalogue, &review, "pin").unwrap();
        let candidates = report["candidates"].as_array().unwrap();
        let names: Vec<_> = candidates
            .iter()
            .map(|row| row["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            ["alpha", "beta", "delta", "gamma", "named_timestamp"]
        );
        assert_eq!(candidates[0]["classification"], "SQL_KEEP");
        assert_eq!(candidates[1]["review_status"], "unreviewed_absent");
        assert_eq!(candidates[2]["classification"], "UNKNOWN");
    }

    #[test]
    fn preview_joins_exact_signatures_preserving_review_and_acl_without_sql() {
        let [uuid, p_uuid] = pair("p_id uuid");
        let [text, p_text] = pair("p_id text");
        let [other, _] = pair("p_id bigint");
        let mut c = json!({
            "objects":[uuid,p_text,other,text,p_uuid],
            "grants":[{"schema":"public","name":"sample","kind":"routine","detail":"p_id text",
                "data":{"entries":[{"grantee":"authenticated","privilege":"EXECUTE"}]}}]
        });
        let doc = json!({"records":[
            {"schema":"public","name":"sample","identity_args":"p_id text","classification":"UNKNOWN",
             "owner":"reviewer","evidence":["sensitive source"]},
            {"schema":"private","name":"sample","identity_args":"p_id uuid","classification":"SQL_KEEP"}
        ]});
        let report = preview(&c, &doc, "pin").unwrap();
        assert_eq!(report["count"], 2);
        assert_eq!(report["catalogue_sha256"], "pin");
        let first = &report["candidates"][0];
        assert_eq!(first["identity_args"], "p_id text");
        assert_eq!(first["classification"], "UNKNOWN");
        assert_eq!(first["review_status"], "explicit_classification");
        assert_eq!(
            first["security"]["declared_acl"],
            c["grants"][0]["data"]["entries"]
        );
        assert_eq!(first["private_target"]["owner"], "private_owner");
        assert_eq!(first["private_target"]["security_definer"], true);
        let second = &report["candidates"][1];
        assert_eq!(second["review_status"], "unreviewed_absent");
        assert!(second.get("classification").is_none());
        assert_eq!(second["security"].get("declared_acl"), Some(&Value::Null));
        assert!(!report.to_string().contains("sensitive"));
        assert!(!report.to_string().contains("definition"));
        c["objects"].as_array_mut().unwrap().reverse();
        assert_eq!(report, preview(&c, &doc, "pin").unwrap());
        c["grants"][0]["schema"] = json!("unknown");
        assert!(preview(&c, &doc, "pin").is_err());
    }

    #[test]
    fn missing_results_and_nested_grant_or_owner_fields_cannot_enter_the_preview() {
        let [mut x, mut y] = pair("p_id uuid");
        for row in [&mut x, &mut y] {
            row["data"].as_object_mut().unwrap().remove("result");
        }
        assert!(!eligible(&x["data"], &y["data"]));
        let grant = json!([{"grantee":"reader","definition":"extra"}]);
        assert!(check_metadata(&x["data"], &y["data"], &grant).is_err());
        x["data"]["owner"] = json!({"definition":"extra"});
        assert!(check_metadata(&x["data"], &y["data"], &Value::Null).is_err());
    }

    #[test]
    fn refuses_unsafe_or_mismatched_metadata_including_missing_extension() {
        let [public, private] = pair("p_id uuid");
        let data = &public["data"];
        let target = &private["data"];
        assert!(eligible(data, target));
        for (field, bad) in [
            ("kind", json!("a")),
            ("returns_set", json!(true)),
            ("extension", json!("ext")),
            ("result", json!("integer")),
            ("volatility", json!("v")),
        ] {
            let mut changed = data.clone();
            changed[field] = bad.clone();
            assert!(!eligible(&changed, target), "public {field}");
            changed = target.clone();
            changed[field] = bad;
            assert!(!eligible(data, &changed), "private {field}");
        }
        for (field, bad) in [
            ("security_definer", json!(true)),
            ("language", json!("plpgsql")),
            ("configuration", json!(["search_path=public"])),
            ("configuration", json!(["search_path=\"\"", "TimeZone=UTC"])),
        ] {
            let mut changed = data.clone();
            changed[field] = bad;
            assert!(!eligible(&changed, target), "{field}");
        }
        let mut changed = data.clone();
        changed.as_object_mut().unwrap().remove("extension");
        assert!(!eligible(&changed, target));
    }
}
