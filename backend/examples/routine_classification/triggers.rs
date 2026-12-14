use super::{Checked, Identity, identity, text, version};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn routines(doc: &Value) -> Checked<BTreeMap<Identity<'_>, &Value>> {
    super::routine_keys(doc)?;
    version(doc, "paired catalogue")?;
    let rows = doc["objects"]
        .as_array()
        .ok_or("catalogue.objects must be an array")?;
    let mut result = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        if row["kind"] == "routine" {
            let key = identity(row, "detail", &format!("objects[{index}]"))?;
            if result.insert(key, row).is_some() {
                return Err("duplicate paired routine identity".into());
            }
        }
    }
    Ok(result)
}

fn grants(doc: &Value) -> Checked<BTreeMap<Identity<'_>, Value>> {
    let rows = doc["grants"]
        .as_array()
        .ok_or("catalogue.grants must be an array")?;
    let mut result = BTreeMap::new();
    for row in rows {
        if row["kind"] != "routine" {
            continue;
        }
        let key = identity(row, "detail", "catalogue.grants")?;
        let mut normalized = row.clone();
        let entries = normalized["data"]["entries"]
            .as_array_mut()
            .ok_or("invalid routine grants")?;
        entries.sort_by_key(Value::to_string);
        if result.insert(key, normalized).is_some() {
            return Err("duplicate routine grants identity".into());
        }
    }
    Ok(result)
}

fn attachments<'a>(
    doc: &'a Value,
    routines: &BTreeMap<Identity<'a>, &Value>,
) -> Checked<BTreeMap<Identity<'a>, Vec<&'a Value>>> {
    let mut result = BTreeMap::<Identity<'a>, Vec<&Value>>::new();
    let mut relations = BTreeSet::new();
    for row in doc["objects"]
        .as_array()
        .expect("validated catalogue objects")
    {
        if row["kind"] != "trigger" {
            continue;
        }
        let data = &row["data"];
        let schema = data["function_schema"]
            .as_str()
            .ok_or("trigger missing function_schema")?;
        if !matches!(schema, "public" | "private") {
            continue;
        }
        let name = text(data, "function_name", "trigger")?;
        let args = text(data, "function_identity_args", "trigger")?;
        let key = Identity { schema, name, args };
        let target = routines
            .get(&key)
            .ok_or("dangling trigger function reference")?;
        if target["data"]["kind"] != "f" || target["data"]["result"] != "trigger" {
            return Err("trigger binding does not target a trigger-returning function".into());
        }
        if !target["data"]["definition"].is_string()
            || !data["definition"].is_string()
            || !data["enabled"].is_string()
            || !data["internal"].is_boolean()
        {
            return Err("invalid trigger metadata".into());
        }
        let relation = (
            row["schema"].to_string(),
            row["name"].to_string(),
            row["detail"].to_string(),
        );
        if !relations.insert(relation) {
            return Err("duplicate trigger relation identity".into());
        }
        result.entry(key).or_default().push(row);
    }
    for rows in result.values_mut() {
        rows.sort_by_key(|row| {
            (
                row["schema"].to_string(),
                row["name"].to_string(),
                row["detail"].to_string(),
            )
        });
    }
    Ok(result)
}

fn trigger_json(row: &Value) -> Value {
    let data = &row["data"];
    json!({
        "relation_schema": row["schema"],
        "relation_name": row["name"],
        "trigger_name": row["detail"],
        "enabled": data["enabled"],
        "internal": data["internal"],
        "definition_sha256": super::digest(data["definition"].as_str().unwrap_or_default().as_bytes()),
    })
}

pub(super) fn compare(a: &Value, b: &Value, da: &str, db: &str) -> Checked<Value> {
    let ar = routines(a)?;
    let br = routines(b)?;
    let ag = grants(a)?;
    let bg = grants(b)?;
    let at = attachments(a, &ar)?;
    let bt = attachments(b, &br)?;
    let keys: BTreeSet<_> = at.keys().chain(bt.keys()).copied().collect();
    let attached_routine_count = keys.len();
    let mut groups = Vec::new();

    for key in keys {
        let first = ar.get(&key);
        let second = br.get(&key);
        let changed =
            first != second || ag.get(&key) != bg.get(&key) || at.get(&key) != bt.get(&key);
        if changed {
            return Err("material routine or trigger binding drift".into());
        }
        let definition = second
            .and_then(|row| row["data"]["definition"].as_str())
            .ok_or("trigger function missing definition")?;
        let trigger_rows = bt.get(&key).into_iter().flatten();
        let trigger_attachments: Vec<_> = trigger_rows.map(|row| trigger_json(row)).collect();
        groups.push(json!({
            "schema": key.schema,
            "name": key.name,
            "identity_args": key.args,
            "definition_sha256": super::digest(definition.as_bytes()),
            "trigger_attachments": trigger_attachments,
        }));
    }

    Ok(json!({
        "catalogue_sha256": {"first": da, "second": db},
        "routine_counts": {"first": ar.len(), "second": br.len()},
        "attached_routine_count": attached_routine_count,
        "binding_counts": {
            "first": at.values().map(Vec::len).sum::<usize>(),
            "second": bt.values().map(Vec::len).sum::<usize>(),
        },
        "groups": groups,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Value {
        let routine = json!({"kind":"routine","schema":"public","name":"f","detail":"","data":{"kind":"f","result":"trigger","definition":"select 1"}});
        let trigger = json!({"kind":"trigger","schema":"public","name":"x","detail":"trigger_f","data":{"function_schema":"public","function_name":"f","function_identity_args":"","definition":"create trigger","enabled":"O","internal":false}});
        let second_trigger = json!({"kind":"trigger","schema":"public","name":"y","detail":"trigger_g","data":{"function_schema":"public","function_name":"f","function_identity_args":"","definition":"create trigger y","enabled":"O","internal":false}});
        json!({"format_version":1,"scope":{"application_schemas":["public","private"]},"objects":[routine,trigger,second_trigger],"grants":[]})
    }

    #[test]
    fn compares_definition_grants_and_trigger_enabled_state() {
        let cat = catalogue();
        let result = compare(&cat, &cat, "a", "b").unwrap();
        assert_eq!(
            result["groups"][0]["definition_sha256"],
            super::super::digest(b"select 1")
        );
        assert_eq!(
            result["groups"][0]["trigger_attachments"][0]["trigger_name"],
            "trigger_f"
        );
        assert_eq!(
            result["groups"][0]["trigger_attachments"][0]["definition_sha256"],
            super::super::digest(b"create trigger")
        );
        assert!(result["groups"][0].get("present_in_both").is_none());
        assert!(result["groups"][0].get("metadata_changed").is_none());

        let mut changed = cat.clone();
        changed["objects"][0]["data"]["definition"] = json!("select 2");
        assert!(
            compare(&cat, &changed, "a", "b")
                .unwrap_err()
                .contains("drift")
        );
        changed = cat.clone();
        changed["objects"][1]["data"]["definition"] = json!("changed trigger");
        assert!(
            compare(&cat, &changed, "a", "b")
                .unwrap_err()
                .contains("drift")
        );
        changed = cat.clone();
        changed["objects"][1]["data"]["enabled"] = json!("D");
        assert!(
            compare(&cat, &changed, "a", "b")
                .unwrap_err()
                .contains("drift")
        );
    }

    #[test]
    fn rejects_dangling_non_exact_and_missing_grants_bindings() {
        let cat = json!({"format_version":1,"scope":{"application_schemas":["public","private"]},"objects":[{"kind":"routine","schema":"public","name":"f","detail":"x int","data":{"kind":"f","result":"trigger"}},{"kind":"trigger","schema":"public","name":"x","detail":"t","data":{"function_schema":"public","function_name":"f","function_identity_args":"x text","definition":"create trigger","enabled":"O","internal":false}}],"grants":[]});
        assert!(
            compare(&cat, &cat, "a", "b")
                .unwrap_err()
                .contains("dangling")
        );
        let mut valid = catalogue();
        valid.as_object_mut().unwrap().remove("grants");
        assert!(
            compare(&valid, &valid, "a", "b")
                .unwrap_err()
                .contains("catalogue.grants")
        );
    }

    #[test]
    fn reordering_objects_and_grant_entries_is_stable_but_grant_drift_fails() {
        let mut a = catalogue();
        let grant = json!({"kind":"routine","schema":"public","name":"f","detail":"","data":{"entries":[{"grantee":"a","privilege":"EXECUTE"},{"grantee":"b","privilege":"EXECUTE"}],"owner":"db"}});
        a["grants"] = json!([grant]);
        let mut reordered = a.clone();
        reordered["objects"].as_array_mut().unwrap().reverse();
        reordered["grants"][0]["data"]["entries"]
            .as_array_mut()
            .unwrap()
            .reverse();
        assert!(compare(&a, &reordered, "a", "b").is_ok());
        reordered["grants"][0]["data"]["entries"][0]["privilege"] = json!("USAGE");
        assert!(
            compare(&a, &reordered, "a", "b")
                .unwrap_err()
                .contains("drift")
        );
        reordered = a.clone();
        reordered["objects"].as_array_mut().unwrap().swap(1, 2);
        assert!(compare(&a, &reordered, "a", "b").is_ok());
        let mut malformed = a.clone();
        malformed["grants"] = json!({});
        assert!(compare(&malformed, &malformed, "a", "b").is_err());

        let duplicate = json!({"kind":"routine","schema":"public","name":"f","detail":"","data":{"entries":[]}});
        a["grants"].as_array_mut().unwrap().push(duplicate);
        assert!(compare(&a, &a, "a", "b").unwrap_err().contains("duplicate"));
    }
}
