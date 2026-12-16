use super::{BOUNDARY, SCHEMAS};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LIMITS: [&str; 6] = [
    "Sources are public/private routines, types, ordinary and partitioned tables, foreign tables, views, materialized views, sequences, and their scoped definition objects.",
    "The managed boundary adds triggers that use public/private routines and portal_-prefixed Storage policies on the listed relations. Referenced objects have no schema filter.",
    "Managed sources outside the named boundary and incoming references are outside the export scope. Internal triggers linked to a constraint are omitted. Constraint edges cover constraints attached to public/private relations or types.",
    "Each edge represents a direct pg_depend record. deptype retains PostgreSQL semantics, including structural dependencies and extension membership. View-query sources are shown as their owning view, with relation-level links back to that view omitted.",
    "PostgreSQL formats identities under pg_catalog search_path. Built-in argument types can be unqualified and pinned built-ins can have no dependency record. Extension objects follow the same identity rules as other objects.",
    "The export includes catalogue-tracked references from parsed SQL routine definitions. It does not inspect string bodies or dynamic SQL, expand indirect calls, or export shared dependency records.",
];

use super::sort::append_jsonb_text;
pub(super) fn report(edges: Vec<Value>) -> Value {
    let mut unique = BTreeMap::new();
    for edge in edges {
        let mut key = Vec::new();
        append_jsonb_text(&mut key, &edge);
        unique.entry(key).or_insert(edge);
    }
    let mut report = json!({
        "format_version": 1,
        "scope": {
            "application_schemas": SCHEMAS,
            "managed_boundary_relations": BOUNDARY,
            "limits": LIMITS
        }
    });
    report["dependencies"] = Value::Array(unique.into_values().collect());
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_export_has_full_scope_and_an_array() {
        let output = report(vec![]);
        assert_eq!(output["format_version"], 1);
        assert_eq!(output["dependencies"], json!([]));
        assert_eq!(
            output["scope"]["application_schemas"],
            json!(["public", "private"])
        );
        assert_eq!(
            output["scope"]["managed_boundary_relations"],
            json!([
                "auth.audit_log_entries",
                "auth.users",
                "storage.buckets",
                "storage.objects"
            ])
        );
        assert_eq!(output["scope"]["limits"].as_array().unwrap().len(), 6);
    }

    fn edge(origin: &str, name: &str, deptype: &str) -> Value {
        json!({
            "source":{"type":"view","schema":"public","name":name,"identity":format!("public.{name}")},
            "referenced":{"type":"schema","schema":null,"name":null,"identity":"public"},
            "deptype":deptype,"origin":origin
        })
    }

    #[test]
    fn distinct_uses_jsonb_order_even_when_deptype_order_disagrees() {
        let first = edge("direct", "a", "n");
        let second = edge("direct", "z", "a");
        let third = edge("direct", "z", "n");
        let fourth = edge("view_query", "a", "a");
        let result = report(vec![
            fourth.clone(),
            third.clone(),
            first.clone(),
            second.clone(),
            first.clone(),
        ]);
        assert_eq!(
            result["dependencies"],
            json!([first, second, third, fourth])
        );
    }

    #[test]
    fn jsonb_text_keeps_escapes_and_nulls_in_catalogue_addresses() {
        let mut bytes = vec![];
        append_jsonb_text(
            &mut bytes,
            &json!({"schema":null,"name":"ä\\x","type":"table","identity":"a\nb"}),
        );
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            r#"{"name": "ä\\x", "type": "table", "schema": null, "identity": "a\nb"}"#
        );
    }
}
