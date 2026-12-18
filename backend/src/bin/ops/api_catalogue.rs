//! Native RPC contract catalogue generator (`data/native-rpc.generated.json`).
//! Ported from `scripts/native-rpc-catalogue.mjs`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use luminovia_backend::identifiers::random_uuid_v4;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ops_db::{OpsDatabase, quote_sql, repo_root, with_disposable_database};
use super::ts_rpc_scan::{RpcReference, scan_frontend_rpc_references};

const LEGACY_HANDOVER_OPERATIONS: &[&str] = &[
    "job_waitlist",
    "my_job_waitlist",
    "set_job_waitlist",
    "replacement_marketplace",
    "replacement_assignments",
    "request_replacement",
    "claim_replacement",
    "cancel_replacement",
    "job_substitutions",
    "substitution_candidates",
    "propose_job_substitution",
    "respond_job_substitution",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PgFunction {
    name: String,
    default_count: usize,
    result_type: u64,
    set: bool,
    args: Vec<PgArg>,
}

#[derive(Debug, Deserialize)]
struct PgArg {
    name: Option<String>,
    mode: String,
    #[serde(rename = "type")]
    ty: u64,
}

#[derive(Debug, Deserialize)]
struct PgType {
    name: String,
    kind: String,
    element: Option<u64>,
    base: Option<u64>,
    labels: Option<Vec<String>>,
    fields: Option<Vec<PgField>>,
}

#[derive(Debug, Deserialize)]
struct PgField {
    name: String,
    #[serde(rename = "type")]
    ty: u64,
    nullable: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum OrderedJson {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<OrderedJson>),
    Obj(Vec<(String, OrderedJson)>),
}

impl OrderedJson {
    pub fn to_json_string(&self) -> Result<String, String> {
        let mut out = String::new();
        self.write_to(&mut out)?;
        Ok(out)
    }

    fn write_to(&self, out: &mut String) -> Result<(), String> {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(n) => out.push_str(&n.to_string()),
            Self::Str(s) => {
                out.push_str(&serde_json::to_string(s).map_err(|e| e.to_string())?);
            }
            Self::Arr(arr) => {
                out.push('[');
                for (i, item) in arr.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_to(out)?;
                }
                out.push(']');
            }
            Self::Obj(entries) => {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).map_err(|e| e.to_string())?);
                    out.push(':');
                    v.write_to(out)?;
                }
                out.push('}');
            }
        }
        Ok(())
    }
}

fn nullable_schema(schema: OrderedJson) -> OrderedJson {
    let OrderedJson::Obj(entries) = schema else {
        return schema;
    };
    if entries
        .iter()
        .any(|(k, v)| k == "type" && matches!(v, OrderedJson::Str(s) if s == "null"))
    {
        return OrderedJson::Obj(entries);
    }
    let has_type = entries.iter().any(|(k, _)| k == "type");
    let has_enum = entries.iter().any(|(k, _)| k == "enum");
    if has_type && !has_enum {
        let mut out = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            if k == "type" {
                out.push((
                    k,
                    OrderedJson::Arr(vec![v, OrderedJson::Str("null".to_owned())]),
                ));
            } else {
                out.push((k, v));
            }
        }
        return OrderedJson::Obj(out);
    }
    if has_enum {
        let mut out = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            if k == "type" {
                out.push((
                    k,
                    OrderedJson::Arr(vec![v, OrderedJson::Str("null".to_owned())]),
                ));
            } else if k == "enum" {
                if let OrderedJson::Arr(mut items) = v {
                    items.push(OrderedJson::Null);
                    out.push((k, OrderedJson::Arr(items)));
                } else {
                    out.push((k, v));
                }
            } else {
                out.push((k, v));
            }
        }
        return OrderedJson::Obj(out);
    }
    OrderedJson::Obj(entries)
}

fn pg_type_schema(
    type_id: u64,
    types: &BTreeMap<String, PgType>,
    seen: &BTreeSet<u64>,
) -> Result<OrderedJson, String> {
    let key = type_id.to_string();
    let ty = types
        .get(&key)
        .ok_or_else(|| format!("No PostgreSQL type metadata for {type_id}"))?;
    if seen.contains(&type_id) {
        return Ok(OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("object".to_owned())),
            (
                "x-postgresql-type".to_owned(),
                OrderedJson::Str(ty.name.clone()),
            ),
        ]));
    }
    let mut next_seen = seen.clone();
    next_seen.insert(type_id);
    if let Some(base) = ty.base {
        return pg_type_schema(base, types, &next_seen);
    }
    if let Some(elem) = ty.element {
        return Ok(OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("array".to_owned())),
            (
                "items".to_owned(),
                nullable_schema(pg_type_schema(elem, types, &next_seen)?),
            ),
        ]));
    }
    if let Some(ref labels) = ty.labels {
        return Ok(OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            (
                "enum".to_owned(),
                OrderedJson::Arr(labels.iter().cloned().map(OrderedJson::Str).collect()),
            ),
        ]));
    }
    if let Some(ref fields) = ty.fields {
        return pg_row_schema(fields, types, &next_seen);
    }
    Ok(match ty.name.as_str() {
        "bool" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("boolean".to_owned()),
        )]),
        "int2" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("minimum".to_owned(), OrderedJson::Int(-32768)),
            ("maximum".to_owned(), OrderedJson::Int(32767)),
        ]),
        "int4" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("format".to_owned(), OrderedJson::Str("int32".to_owned())),
        ]),
        "int8" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("integer".to_owned())),
            ("format".to_owned(), OrderedJson::Str("int64".to_owned())),
        ]),
        "numeric" | "float4" | "float8" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("number".to_owned()),
        )]),
        "uuid" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            ("format".to_owned(), OrderedJson::Str("uuid".to_owned())),
        ]),
        "date" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            ("format".to_owned(), OrderedJson::Str("date".to_owned())),
        ]),
        "timestamptz" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("string".to_owned())),
            (
                "format".to_owned(),
                OrderedJson::Str("date-time".to_owned()),
            ),
        ]),
        "timestamp" | "interval" | "text" | "varchar" | "bpchar" | "bytea" => OrderedJson::Obj(
            vec![("type".to_owned(), OrderedJson::Str("string".to_owned()))],
        ),
        "void" => OrderedJson::Obj(vec![(
            "type".to_owned(),
            OrderedJson::Str("null".to_owned()),
        )]),
        "record" => OrderedJson::Obj(vec![
            ("type".to_owned(), OrderedJson::Str("object".to_owned())),
            (
                "x-postgresql-type".to_owned(),
                OrderedJson::Str("record".to_owned()),
            ),
        ]),
        other => OrderedJson::Obj(vec![(
            "x-postgresql-type".to_owned(),
            OrderedJson::Str(other.to_owned()),
        )]),
    })
}

fn pg_row_schema(
    fields: &[PgField],
    types: &BTreeMap<String, PgType>,
    seen: &BTreeSet<u64>,
) -> Result<OrderedJson, String> {
    let mut props = Vec::with_capacity(fields.len());
    let mut required = Vec::with_capacity(fields.len());
    for field in fields {
        let value = pg_type_schema(field.ty, types, seen)?;
        let prop = if field.nullable != Some(false) {
            nullable_schema(value)
        } else {
            value
        };
        props.push((field.name.clone(), prop));
        required.push(OrderedJson::Str(field.name.clone()));
    }
    Ok(OrderedJson::Obj(vec![
        ("type".to_owned(), OrderedJson::Str("object".to_owned())),
        ("properties".to_owned(), OrderedJson::Obj(props)),
        ("required".to_owned(), OrderedJson::Arr(required)),
        ("additionalProperties".to_owned(), OrderedJson::Bool(false)),
    ]))
}

fn feature_for(file: &str) -> &str {
    if let Some(rest) = file.strip_prefix("src/features/")
        && let Some((feat, _)) = rest.split_once('/')
    {
        return feat;
    }
    "portal"
}

fn valid_rpc_name(name: &str) -> bool {
    name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

async fn probe_rest_gates(
    db: &OpsDatabase,
    names: &[String],
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let sources = names
        .iter()
        .map(|n| quote_sql(n))
        .collect::<Vec<_>>()
        .join(",");
    let roles = ["participant", "guest"];
    let mut fixtures = Vec::new();
    for role in roles {
        let id = random_uuid_v4().map_err(|e| e.to_string())?;
        fixtures.push((role, id));
    }
    let statements = fixtures
        .iter()
        .map(|(role, id)| {
            let claims = json!({ "sub": id, "role": "authenticated" }).to_string();
            format!(
                "set local request.jwt.claims={};
                 select jsonb_build_object('role', {}, 'allowed', coalesce(jsonb_agg(name), '[]'::jsonb))
                   from unnest(array[{sources}]::text[]) as rpc(name)
                   where private.native_rpc_catalogue_probe('/rpc/' || name);",
                quote_sql(&claims),
                quote_sql(role)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let user_rows = fixtures
        .iter()
        .map(|(_, id)| {
            format!(
                "({},{},now())",
                quote_sql(id),
                quote_sql(&format!("{id}@rpc-probe.example.invalid"))
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let id_list = fixtures
        .iter()
        .map(|(_, id)| quote_sql(id))
        .collect::<Vec<_>>()
        .join(",");
    let role_rows = fixtures
        .iter()
        .map(|(role, id)| format!("({},{})", quote_sql(id), quote_sql(role)))
        .collect::<Vec<_>>()
        .join(",");
    let raw = db
        .sql(&format!(
            "begin;
             insert into auth.users(id,email,email_confirmed_at) values {user_rows};
             delete from public.user_roles where user_id in ({id_list});
             insert into public.user_roles(user_id,role) values {role_rows};
             create function private.native_rpc_catalogue_probe(path text) returns boolean
             language plpgsql security invoker set search_path='' as $probe$
             begin
               perform set_config('request.path',path,true);
               perform set_config('request.method','POST',true);
               perform public.require_portal_access();
               return true;
             exception when insufficient_privilege then return false;
             end;
             $probe$;
             grant execute on function private.native_rpc_catalogue_probe(text) to authenticated;
             set local role authenticated;
             {statements}
             rollback;"
        ))
        .await?;

    let mut gates = BTreeMap::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let parsed: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let role = parsed["role"]
            .as_str()
            .ok_or_else(|| "gate probe missing role".to_owned())?
            .to_owned();
        let allowed: BTreeSet<String> = parsed["allowed"]
            .as_array()
            .ok_or_else(|| "gate probe missing allowed array".to_owned())?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        gates.insert(role, allowed);
    }
    Ok(gates)
}

async fn build_catalogue(
    db: &OpsDatabase,
    references: &[RpcReference],
) -> Result<BTreeMap<String, OrderedJson>, String> {
    let functions_val = db
        .sql_json(
            "select coalesce(jsonb_agg(jsonb_build_object(
               'name', p.proname,
               'defaultCount', p.pronargdefaults,
               'resultType', p.prorettype,
               'set', p.proretset,
               'args', coalesce((select jsonb_agg(jsonb_build_object(
                   'name', p.proargnames[arg.n],
                   'mode', coalesce(p.proargmodes[arg.n], 'i'),
                   'type', arg.type
                 ) order by arg.n)
                 from unnest(coalesce(p.proallargtypes, p.proargtypes::oid[]))
                   with ordinality as arg(type, n)), '[]'::jsonb)
             ) order by p.proname collate \"C\", pg_get_function_identity_arguments(p.oid) collate \"C\"), '[]')
             from pg_proc p join pg_namespace n on n.oid = p.pronamespace
             where n.nspname = 'public' and p.prokind = 'f' and not p.prosecdef
               and has_function_privilege('authenticated', p.oid, 'EXECUTE')
               and not exists (
                 select 1 from pg_depend d where d.classid = 'pg_proc'::regclass
                   and d.objid = p.oid and d.deptype = 'e'
               )",
        )
        .await?;
    let functions: Vec<PgFunction> =
        serde_json::from_value(functions_val).map_err(|e| e.to_string())?;

    let types_val = db
        .sql_json(
            "select jsonb_object_agg(t.oid, jsonb_build_object(
               'name', t.typname, 'kind', t.typtype,
               'element', case when t.typcategory = 'A' then t.typelem end,
               'base', case when t.typtype = 'd' then t.typbasetype end,
               'labels', (select jsonb_agg(e.enumlabel order by e.enumsortorder)
                 from pg_enum e where e.enumtypid = t.oid),
               'fields', (select jsonb_agg(jsonb_build_object(
                   'name', a.attname, 'type', a.atttypid, 'nullable', not a.attnotnull
                 ) order by a.attnum)
                 from pg_attribute a where a.attrelid = t.typrelid
                   and a.attnum > 0 and not a.attisdropped)
             ))
             from pg_type t join pg_namespace n on n.oid = t.typnamespace
             where n.nspname in ('pg_catalog', 'public', 'extensions')",
        )
        .await?;
    let types: BTreeMap<String, PgType> =
        serde_json::from_value(types_val).map_err(|e| e.to_string())?;

    let mut all_by_name: BTreeMap<String, Vec<&PgFunction>> = BTreeMap::new();
    for f in &functions {
        all_by_name.entry(f.name.clone()).or_default().push(f);
    }

    let mut browser_calls: BTreeMap<String, String> = BTreeMap::new();
    for r in references {
        if !all_by_name.contains_key(&r.name) {
            return Err(format!(
                "{}:{} calls {} without an authenticated invoker signature",
                r.file, r.line, r.name
            ));
        }
        let feature = feature_for(&r.file);
        if browser_calls
            .get(&r.name)
            .is_none_or(|former| feature < former.as_str())
        {
            browser_calls.insert(r.name.clone(), feature.to_owned());
        }
    }

    let preserved: &[(&str, &[&str])] = &[
        (
            "admin",
            &[
                "create_capacity_job",
                "create_course_run_job",
                "create_training_offer_from_preset",
            ],
        ),
        ("jobs", LEGACY_HANDOVER_OPERATIONS),
        (
            "accounts",
            &["set_account_roles", "set_account_roles_with_organisation"],
        ),
        ("accounting", &["company_invoice_intake_candidates"]),
        ("changes", &["assignment_changes_for_view"]),
        (
            "commercial",
            &[
                "commission_report",
                "company_monthly_accepted_spending",
                "finance_earnings",
            ],
        ),
        (
            "operations",
            &["course_json_marketplace_lecturer_candidates"],
        ),
        (
            "knowledge",
            &[
                "manage_wiki_attachment",
                "manage_wiki_course_template",
                "save_wiki_page",
                "wiki_attachments",
                "wiki_course_template_choices",
                "wiki_course_templates",
                "wiki_page",
                "wiki_page_history",
                "wiki_pages_list",
            ],
        ),
        (
            "onboarding",
            &["get_welcome_progress", "save_welcome_progress"],
        ),
        ("readiness", &["confirm_course_sessions"]),
        ("support", &["support_tickets"]),
    ];
    for (feature, names) in preserved {
        for name in *names {
            if all_by_name.contains_key(*name) && !browser_calls.contains_key(*name) {
                browser_calls.insert((*name).to_owned(), (*feature).to_owned());
            }
        }
    }

    let names: Vec<String> = browser_calls.keys().cloned().collect();
    let access = probe_rest_gates(db, &names).await?;

    let mut entries = BTreeMap::new();
    for (name, feature) in browser_calls {
        if !valid_rpc_name(&name) {
            return Err(format!("Invalid RPC name: {name}"));
        }
        let signatures = all_by_name
            .get(&name)
            .ok_or_else(|| format!("Missing signatures for {name}"))?;
        let mut overloads = Vec::with_capacity(signatures.len());
        for sig in signatures {
            let args: Vec<&PgArg> = sig
                .args
                .iter()
                .filter(|a| matches!(a.mode.as_str(), "i" | "b" | "v"))
                .collect();
            let mut arg_names = Vec::with_capacity(args.len());
            for a in &args {
                let n = a.name.as_deref().ok_or_else(|| {
                    format!("Unnamed arguments need a reviewed HTTP contract: {name}")
                })?;
                arg_names.push(n);
            }
            let req_count = args.len().saturating_sub(sig.default_count);
            let required = arg_names[..req_count]
                .iter()
                .map(|n| OrderedJson::Str((*n).to_owned()))
                .collect();
            let output: Vec<PgField> = sig
                .args
                .iter()
                .filter(|a| matches!(a.mode.as_str(), "o" | "b" | "t"))
                .map(|a| PgField {
                    name: a.name.clone().unwrap_or_default(),
                    ty: a.ty,
                    nullable: None,
                })
                .collect();
            let res_ty = types.get(&sig.result_type.to_string());
            let is_row =
                res_ty.is_some_and(|t| t.kind == "c" || t.name == "record") || output.len() > 1;
            let result = if is_row && !output.is_empty() {
                pg_row_schema(&output, &types, &BTreeSet::new())?
            } else {
                pg_type_schema(sig.result_type, &types, &BTreeSet::new())?
            };
            let mut props = Vec::with_capacity(args.len());
            for (arg, arg_name) in args.iter().zip(arg_names.iter()) {
                props.push((
                    (*arg_name).to_owned(),
                    nullable_schema(pg_type_schema(arg.ty, &types, &BTreeSet::new())?),
                ));
            }
            let request = OrderedJson::Obj(vec![
                ("type".to_owned(), OrderedJson::Str("object".to_owned())),
                ("properties".to_owned(), OrderedJson::Obj(props)),
                ("required".to_owned(), OrderedJson::Arr(required)),
                ("additionalProperties".to_owned(), OrderedJson::Bool(false)),
            ]);
            let response = if sig.set || is_row {
                OrderedJson::Obj(vec![
                    ("type".to_owned(), OrderedJson::Str("array".to_owned())),
                    ("items".to_owned(), result),
                ])
            } else {
                nullable_schema(result)
            };
            let mut overload = vec![
                ("request".to_owned(), request),
                ("response".to_owned(), response),
            ];
            if res_ty.is_some_and(|t| t.name == "void") {
                overload.push(("void".to_owned(), OrderedJson::Bool(true)));
            }
            overloads.push(OrderedJson::Obj(overload));
        }
        let participant = access.get("participant").is_some_and(|s| s.contains(&name));
        let guest = access.get("guest").is_some_and(|s| s.contains(&name));
        entries.insert(
            name,
            OrderedJson::Obj(vec![
                ("feature".to_owned(), OrderedJson::Str(feature)),
                ("participant".to_owned(), OrderedJson::Bool(participant)),
                ("guest".to_owned(), OrderedJson::Bool(guest)),
                ("overloads".to_owned(), OrderedJson::Arr(overloads)),
            ]),
        );
    }
    Ok(entries)
}

pub fn serialize_catalogue(entries: &BTreeMap<String, OrderedJson>) -> Result<String, String> {
    let mut lines = Vec::with_capacity(entries.len());
    for (name, entry) in entries {
        let k = serde_json::to_string(name).map_err(|e| e.to_string())?;
        let v = entry.to_json_string()?;
        lines.push(format!("  {k}: {v}"));
    }
    Ok(format!("{{\n{}\n}}\n", lines.join(",\n")))
}

pub async fn generate_native_rpc_catalogue(root: &Path) -> Result<usize, String> {
    let references = scan_frontend_rpc_references(root)?;
    let entries = with_disposable_database("native_rpc_catalogue", |db| async move {
        build_catalogue(&db, &references).await
    })
    .await?;
    let serialized = serialize_catalogue(&entries)?;
    fs::write(root.join("data/native-rpc.generated.json"), serialized)
        .map_err(|e| e.to_string())?;
    Ok(entries.len())
}

pub async fn run_native_rpc_catalogue(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --native-rpc-catalogue");
        return ExitCode::FAILURE;
    }
    match generate_native_rpc_catalogue(&repo_root()).await {
        Ok(count) => {
            println!("Generated {count} browser RPC contracts from the migrated database.");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_json_serialization_is_one_line_per_routine() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "claim_job".to_owned(),
            OrderedJson::Obj(vec![
                ("feature".to_owned(), OrderedJson::Str("jobs".to_owned())),
                ("participant".to_owned(), OrderedJson::Bool(false)),
                ("guest".to_owned(), OrderedJson::Bool(false)),
                ("overloads".to_owned(), OrderedJson::Arr(vec![])),
            ]),
        );
        let s = serialize_catalogue(&entries).unwrap();
        assert_eq!(
            s,
            "{\n  \"claim_job\": {\"feature\":\"jobs\",\"participant\":false,\"guest\":false,\"overloads\":[]}\n}\n"
        );
    }
}
