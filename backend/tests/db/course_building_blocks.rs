//! Real isolated PostgreSQL checks for reviewed course building-block sources
//! and run-backed offers.
//!
//! Ported from `scripts/course-building-blocks-db-tests.mjs`.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::{ContractValidator, assert_lms_response};
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::{QaError, random_uuid, read_migration_text, sha256_hex};

const CATALOGUE_JSON: &str = include_str!("../../../data/course-building-blocks.json");
const IDENTITIES_JSON: &str = include_str!("../../../data/course-catalogue-identities.json");

fn load_catalogue_data() -> Result<(Value, Value), QaError> {
    let catalogue: Value = serde_json::from_str(CATALOGUE_JSON)?;
    let identities: Value = serde_json::from_str(IDENTITIES_JSON)?;
    Ok((catalogue, identities))
}

fn stable_catalogue_id(
    existing_ids: &BTreeMap<String, String>,
    source_ids: &BTreeMap<String, String>,
    value: &str,
) -> String {
    if let Some(id) = existing_ids.get(value) {
        return id.clone();
    }
    if value.starts_with("source:") {
        let digest = sha256_hex(value.as_bytes());
        if let Some(source) = source_ids.get(&digest) {
            return source.clone();
        }
    }
    let hex = sha256_hex(format!("luminovia-course-catalogue:{value}").as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn catalogue_sql_literal(value: &Value) -> Result<String, QaError> {
    match value {
        Value::Null => Ok("null".to_owned()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .ok_or_else(|| QaError::new("Invalid catalogue value")),
        Value::String(s) => {
            if s.contains('\0') {
                return Err(QaError::new("Invalid catalogue value"));
            }
            let escaped = s
                .replace('\\', "\\\\")
                .replace('\'', "''")
                .replace('\n', "\\n")
                .replace('\r', "\\r");
            Ok(format!("E'{escaped}'"))
        }
        _ => Err(QaError::new("Invalid catalogue value")),
    }
}

fn catalogue_tuple(fields: &[Value]) -> Result<String, QaError> {
    let mut out = Vec::with_capacity(fields.len());
    for field in fields {
        out.push(catalogue_sql_literal(field)?);
    }
    Ok(format!("({})", out.join(",")))
}

fn catalogue_insert(table: &str, columns: &str, rows: &[String]) -> String {
    format!(
        "insert into public.{table}({columns}) values\n{}\non conflict(id) do nothing;",
        rows.join(",\n")
    )
}

/// Pure-Rust port of `renderCatalogueSql` from `scripts/course-catalogue.mjs`.
fn render_catalogue_sql(catalogue: &Value, identities: &Value) -> Result<String, QaError> {
    let mut existing_ids = BTreeMap::new();
    let id_blocks = identities["blocks"]
        .as_array()
        .ok_or_else(|| QaError::new("Invalid identities blocks"))?;
    for block in id_blocks {
        let code = block["code"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing identity block code"))?;
        let id = block["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing identity block id"))?;
        let template_id = block["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing identity template_id"))?;
        existing_ids.insert(format!("block:{code}"), id.to_owned());
        existing_ids.insert(format!("template:{code}"), template_id.to_owned());
    }
    let mut source_ids = BTreeMap::new();
    let id_sources = identities["source_ids"]
        .as_object()
        .ok_or_else(|| QaError::new("Invalid identities source_ids"))?;
    for (k, v) in id_sources {
        let val = v
            .as_str()
            .ok_or_else(|| QaError::new("Invalid source_id value"))?;
        source_ids.insert(k.clone(), val.to_owned());
    }

    let json = serde_json::to_string(catalogue)?;
    if json.contains("$course_catalogue$") || json.contains("$course_import$") {
        return Err(QaError::new("SQL delimiter occurs in source"));
    }
    let blocks_arr = catalogue["blocks"]
        .as_array()
        .ok_or_else(|| QaError::new("Invalid course catalogue"))?;
    if catalogue["schema_version"].as_i64() != Some(1)
        || catalogue["provider"].as_str() != Some("course-catalogue")
        || blocks_arr.is_empty()
    {
        return Err(QaError::new("Invalid course catalogue"));
    }

    let mut seen_ids = HashSet::new();
    let mut check_identity = |value: &str, key: &str| -> Result<(), QaError> {
        if seen_ids.contains(value) || value != stable_catalogue_id(&existing_ids, &source_ids, key)
        {
            return Err(QaError::new("Unrecognised or repeated catalogue identity"));
        }
        seen_ids.insert(value.to_owned());
        Ok(())
    };

    let mut blocks_sql = Vec::with_capacity(blocks_arr.len());
    let mut sources_sql = Vec::new();
    let mut templates_sql = Vec::with_capacity(blocks_arr.len());
    let mut links_sql = Vec::with_capacity(blocks_arr.len());
    let cat_provider = catalogue["provider"].as_str().unwrap_or_default();

    for b in blocks_arr {
        let b_id = b["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing block id"))?;
        let b_code = b["code"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing block code"))?;
        let b_default_tpl = b["default_template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing block default_template_id"))?;
        let b_provider = b["provider"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing block provider"))?;
        let b_title = b["title"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing block title"))?;
        let b_sources = b["sources"]
            .as_array()
            .ok_or_else(|| QaError::new("Missing block sources"))?;

        check_identity(b_id, &format!("block:{b_code}"))?;
        check_identity(b_default_tpl, &format!("template:{b_code}"))?;

        let primary: Vec<&Value> = b_sources
            .iter()
            .filter(|s| s["is_primary"].as_bool() == Some(true))
            .collect();
        if primary.len() != 1 || b_provider != cat_provider {
            return Err(QaError::new(
                "Each block requires one primary source and the catalogue namespace",
            ));
        }

        blocks_sql.push(catalogue_tuple(&[
            b["id"].clone(),
            b["provider"].clone(),
            b["code"].clone(),
            b["title"].clone(),
            b["description"].clone(),
            b["syllabus"].clone(),
            b["prerequisites"].clone(),
            b["duration_days"].clone(),
            b["duration_hours"].clone(),
            b["theory_percent"].clone(),
            b["practice_percent"].clone(),
            b["notes"].clone(),
        ])?);

        for s in b_sources {
            let s_id = s["id"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing source id"))?;
            let s_file_name = s["file_name"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing source file_name"))?;
            let s_sha256 = s["sha256"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing source sha256"))?;
            let s_page_count = s["page_count"]
                .as_i64()
                .ok_or_else(|| QaError::new("Missing source page_count"))?;
            let s_pages = s["content_pages"]
                .as_array()
                .ok_or_else(|| QaError::new("Invalid catalogue source"))?;
            if s_pages.is_empty()
                || !s_pages.iter().all(|p| {
                    p.as_i64()
                        .is_some_and(|page| page > 0 && page <= s_page_count)
                })
                || !s["is_primary"].is_boolean()
            {
                return Err(QaError::new("Invalid catalogue source"));
            }
            check_identity(s_id, &format!("source:{s_file_name}:{s_sha256}"))?;
            let pages_str = s_pages
                .iter()
                .map(|p| p.as_i64().unwrap_or_default().to_string())
                .collect::<Vec<_>>()
                .join(",");
            sources_sql.push(catalogue_tuple(&[
                s["id"].clone(),
                b["id"].clone(),
                s["file_name"].clone(),
                s["sha256"].clone(),
                s["page_count"].clone(),
                Value::String(format!("{{{pages_str}}}")),
                s["created_on"].clone(),
                s["revision_on"].clone(),
                s["is_primary"].clone(),
            ])?);
        }

        templates_sql.push(catalogue_tuple(&[
            b["default_template_id"].clone(),
            Value::String(format!("{b_code} · {b_title}")),
            b["description"].clone(),
            b["syllabus"].clone(),
            b["prerequisites"].clone(),
            b["id"].clone(),
            primary[0]["id"].clone(),
        ])?);
        links_sql.push(catalogue_tuple(&[
            b["id"].clone(),
            b["default_template_id"].clone(),
        ])?);
    }

    if catalogue["source_count"].as_u64() != Some(sources_sql.len() as u64) {
        return Err(QaError::new("Catalogue source count mismatch"));
    }

    Ok([
        "-- BEGIN GENERATED COURSE CATALOGUE".to_owned(),
        "begin;".to_owned(),
        "set local search_path=pg_catalog;".to_owned(),
        catalogue_insert(
            "building_blocks",
            "id,provider,code,title,description,syllabus,prerequisites,duration_days,duration_hours,theory_percent,practice_percent,notes",
            &blocks_sql,
        ),
        catalogue_insert(
            "building_block_sources",
            "id,building_block_id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary",
            &sources_sql,
        ),
        catalogue_insert(
            "course_templates",
            "id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id",
            &templates_sql,
        ),
        "update public.building_blocks b set default_template_id=t.id from (values".to_owned(),
        links_sql.join(",\n"),
        ") v(block_id,template_id) join public.course_templates t on t.id=v.template_id::uuid".to_owned(),
        "where b.id=v.block_id::uuid and t.building_block_id=b.id and b.default_template_id is null;".to_owned(),
        "commit;".to_owned(),
        "-- END GENERATED COURSE CATALOGUE".to_owned(),
    ]
    .join("\n"))
}

fn format_sql_arg(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => q(&v.to_string()),
    }
}

fn reviewed_request_payload(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "save_course_template" => Some(json!({ "p_id": args[0], "p_payload": args[1] })),
        "course_run_job_defaults" => Some(json!({ "p_course_run_id": args[0] })),
        "course_offer_publication_preview" => Some(json!({ "p_job_id": args[0] })),
        "create_course_run_job" => Some(json!({
            "p_course_run_id": args[0],
            "p_payload": args[1],
            "p_platform_percent": args[2],
            "p_client_id": args[3],
        })),
        "job_building_block_reference" => Some(json!({ "p_job_id": args[0] })),
        _ => None,
    }
}

async fn rpc(
    db: &TestDatabase,
    ids: &BTreeMap<&'static str, String>,
    who: &str,
    name: &str,
    args: Vec<Value>,
    aal: &str,
) -> Result<Value, QaError> {
    let actor_id = ids
        .get(who)
        .ok_or_else(|| QaError::new(format!("Unknown actor role key: {who}")))?;
    let invocation = format!(
        "public.{name}({})",
        args.iter()
            .map(format_sql_arg)
            .collect::<Vec<_>>()
            .join(",")
    );
    let reviewed = reviewed_request_payload(name, &args);
    let statement = if matches!(name, "client_requests" | "commission_report") {
        format!("select coalesce(jsonb_agg(x),'[]'::jsonb) from {invocation} x")
    } else if reviewed.is_some() {
        format!("select coalesce(to_jsonb({invocation}), 'null'::jsonb)")
    } else {
        format!("select {invocation}")
    };
    let value = db.actor_with_aal(actor_id, aal, &statement).await?;
    if let Some(req_body) = reviewed {
        let result: Value = serde_json::from_str(&value)?;
        ContractValidator::portal().validate_rpc_request(name, &req_body)?;
        assert_lms_response(name, &result)?;
        return Ok(result);
    }
    Ok(serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value)))
}

async fn create_run(
    db: &TestDatabase,
    ids: &BTreeMap<&'static str, String>,
    org: &str,
    template_id: &str,
    offset_days: i64,
    author: &str,
) -> Result<String, QaError> {
    let target_ms = now_ms() + (100 + offset_days) * 86_400_000;
    let day_start_ms = target_ms - target_ms.rem_euclid(86_400_000);
    let start_ms = day_start_ms + 8 * 3_600_000;
    let sessions: Vec<Value> = [0_i64, 1_i64]
        .iter()
        .map(|day| {
            let s = format_utc_millis(start_ms + day * 86_400_000)?;
            let e = format_utc_millis(start_ms + day * 86_400_000 + 6 * 3_600_000)?;
            Ok(json!({ "starts_at": s, "ends_at": e }))
        })
        .collect::<Result<Vec<_>, QaError>>()?;

    let val = rpc(
        db,
        ids,
        author,
        "save_course_run",
        vec![
            Value::Null,
            json!({
                "template_id": template_id,
                "organisation_id": org,
                "time_zone": "Europe/Berlin",
                "delivery_type": "online",
                "venue": "Fictional private access",
                "published": false,
                "sessions": sessions,
            }),
        ],
        "aal1",
    )
    .await?;
    Ok(val.as_str().expect("run id string").to_owned())
}

fn financial(revision: &Value, gross: bool) -> Value {
    if gross {
        json!({
            "source_revision": revision,
            "gross_amount": 100.01,
            "gross_total_amount": 200.02,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional complete-block terms",
            "requires_contract": false,
            "status": "published",
        })
    } else {
        json!({
            "source_revision": revision,
            "amount": 50,
            "total_amount": 100,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional complete-block terms",
            "requires_contract": false,
            "status": "published",
        })
    }
}

fn parse_rfc3339_ms(raw: &str) -> Result<i128, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|err| QaError::new(format!("Invalid RFC3339 timestamp '{raw}': {err}")))?;
    Ok(dt.unix_timestamp_nanos() / 1_000_000)
}

async fn wait_for(db: &TestDatabase, condition: &str) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if db.sql(condition).await? == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err(QaError::new("Expected staffing lock was not observed"))
}

#[tokio::test]
async fn db_course_building_blocks() {
    if !qa::require_portal_test_mode("db_course_building_blocks") {
        return;
    }

    with_default_test_database("course_test", |db: Arc<TestDatabase>| async move {
        let (catalogue, identities) = load_catalogue_data()?;
        let role_names = [
            "admin",
            "management",
            "lecturer",
            "participant",
            "client",
            "stranger",
        ];
        let ids: BTreeMap<&'static str, String> = role_names
            .iter()
            .map(|&name| (name, random_uuid()))
            .collect();

        let users_values = ids
            .iter()
            .map(|(name, id)| format!("({},{})", q(id), q(&format!("course-{name}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = ids
            .iter()
            .map(|(name, id)| {
                let role = if *name == "stranger" {
                    "participant"
                } else {
                    *name
                };
                format!("({},{})", q(id), q(role))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email) values {users_values};\
             insert into public.user_roles(user_id,role) values {roles_values};"
        ))
        .await?;

        let lecturer_id = ids["lecturer"].clone();
        takeover_lecturer_fixtures(&db, &[&lecturer_id], true).await?;

        rpc(
            &db,
            &ids,
            "admin",
            "configure_compensation_policy",
            vec![json!(31), json!(73), json!(0)],
            "aal1",
        )
        .await?;

        let mut count = 0_usize;
        let blocks = catalogue["blocks"].as_array().expect("catalogue blocks");
        let block = blocks
            .iter()
            .find(|item| item["code"].as_str() == Some("LPC3"))
            .expect("LPC3 block")
            .clone();
        let source = block["sources"]
            .as_array()
            .expect("LPC3 sources")
            .iter()
            .find(|item| item["is_primary"].as_bool() == Some(true))
            .expect("primary source")
            .clone();
        let block_id = block["id"].as_str().expect("block id").to_owned();
        let source_id = source["id"].as_str().expect("source id").to_owned();
        let source_sha256 = source["sha256"].as_str().expect("source sha256").to_owned();
        let source_template = block["default_template_id"]
            .as_str()
            .expect("default_template_id")
            .to_owned();

        let org = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values({},'Fictional course building-block Academy');\
             insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
            q(&org),
            q(&ids["client"]),
            q(&org),
        ))
        .await?;
        rpc(
            &db,
            &ids,
            "admin",
            "set_company_premium",
            vec![json!(org), json!(true), json!(0), json!(random_uuid())],
            "aal1",
        )
        .await?;

        // 1. All 24 PDFs map to 22 distinct source-linked templates, preserving both LPC aliases
        {
            assert_eq!(db.sql("select count(*) from public.building_blocks").await?, "22");
            assert_eq!(
                db.sql("select count(*) from public.building_block_sources")
                    .await?,
                "24"
            );
            assert_eq!(
                db.sql("select count(*) from public.course_templates where building_block_id is not null")
                    .await?,
                "22"
            );
            assert_eq!(
                db.sql("select count(*) from public.building_block_sources where is_primary")
                    .await?,
                "22"
            );
            assert_eq!(
                db.sql(&format!(
                    "select file_name from public.building_block_sources where id={}",
                    q(&source_id)
                ))
                .await?,
                "Bausteinbeschreibung-LPIC3.pdf"
            );
            assert_eq!(
                db.sql(&format!(
                    "select sha256 from public.building_block_sources where id={}",
                    q(&source_id)
                ))
                .await?,
                source_sha256
            );
            count += 1;
            println!("PASS All 24 PDFs map to 22 distinct source-linked templates, preserving both LPC aliases");
        }

        // 2. Additive catalogue import is idempotent and never overwrites an edited template
        {
            rpc(
                &db,
                &ids,
                "admin",
                "save_course_template",
                vec![
                    json!(source_template),
                    json!({
                        "title": "Fictional edited canonical template",
                        "description": "Edited content",
                        "syllabus": block["syllabus"],
                        "prerequisites": block["prerequisites"],
                        "topic_ids": [],
                    }),
                ],
                "aal1",
            )
            .await?;
            db.sql(&render_catalogue_sql(&catalogue, &identities)?)
                .await?;
            assert_eq!(
                db.sql(&format!(
                    "select title from public.course_templates where id={}",
                    q(&source_template)
                ))
                .await?,
                "Fictional edited canonical template"
            );
            assert_eq!(db.sql("select count(*) from public.building_blocks").await?, "22");
            assert_eq!(
                db.sql("select count(*) from public.building_block_sources")
                    .await?,
                "24"
            );
            count += 1;
            println!("PASS Additive catalogue import is idempotent and never overwrites an edited template");
        }

        // 3. Only course managers can browse the full reusable curriculum
        {
            assert_eq!(
                db.actor(&ids["management"], "select count(*) from public.building_blocks")
                    .await?,
                "22"
            );
            assert_eq!(
                db.actor(
                    &ids["management"],
                    "select count(*) from public.course_templates where building_block_id is not null"
                )
                .await?,
                "22"
            );
            assert_eq!(
                db.actor(&ids["participant"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            assert_eq!(
                db.actor(&ids["client"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            let err = db
                .sql("set role anon;select * from public.building_blocks")
                .await
                .expect_err("anon select building_blocks must fail");
            assert!(err.matches("permission denied"), "{err}");
            let err = db
                .actor(&ids["lecturer"], "update public.building_blocks set title='Forged'")
                .await
                .expect_err("lecturer update building_blocks must fail");
            assert!(err.matches("permission denied"), "{err}");
            count += 1;
            println!("PASS Only course managers can browse the full reusable curriculum");
        }

        // 4. Template copies retain exact source provenance and reject mismatched source/block IDs
        let template: String;
        let run: String;
        {
            let tpl_val = rpc(
                &db,
                &ids,
                "admin",
                "duplicate_course_template",
                vec![
                    json!(source_template),
                    json!("Fictional reusable course building-block course"),
                ],
                "aal1",
            )
            .await?;
            template = tpl_val.as_str().expect("template id").to_owned();
            let copied = db
                .sql_json(&format!(
                    "select to_jsonb(t) from public.course_templates t where id={}",
                    q(&template)
                ))
                .await?;
            assert_eq!(copied["building_block_id"], json!(block_id));
            assert_eq!(copied["building_block_source_id"], json!(source_id));
            let other = blocks
                .iter()
                .find(|item| item["code"].as_str() == Some("LPC4"))
                .expect("LPC4 block");
            let other_source_id = other["sources"][0]["id"].as_str().expect("LPC4 source id");
            let err = db
                .sql(&format!(
                    "update public.course_templates set building_block_source_id={} where id={}",
                    q(other_source_id),
                    q(&template)
                ))
                .await
                .expect_err("mismatched source/block must fail");
            assert!(
                err.matches("23503") || err.matches("source_matches_block"),
                "{err}"
            );
            run = create_run(&db, &ids, &org, &template, 0, "admin").await?;
            count += 1;
            println!("PASS Template copies retain exact source provenance and reject mismatched source/block IDs");
        }

        // 5. Run defaults require actual management permission and contain no financial values
        {
            let err = rpc(
                &db,
                &ids,
                "lecturer",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await
            .expect_err("lecturer course_run_job_defaults must fail");
            assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

            let defaults = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await?;
            assert_eq!(defaults["template_id"], json!(template));
            assert_eq!(defaults["building_block_source_id"], json!(source_id));
            assert_eq!(defaults["sessions"].as_array().map(Vec::len), Some(2));
            let source_rev = defaults["source_revision"]
                .as_str()
                .expect("source_revision string");
            assert!(
                source_rev.len() == 64
                    && source_rev
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "expected 64-char hex source_revision, got {source_rev}"
            );
            assert!(!defaults.to_string().contains("gross_amount"));
            let zoned = db
                .actor_with_aal(
                    &ids["admin"],
                    "aal1",
                    &format!(
                        "set local timezone='Australia/Brisbane';select public.course_run_job_defaults({})->>'source_revision'",
                        q(&run)
                    ),
                )
                .await?;
            assert_eq!(zoned, source_rev);
            count += 1;
            println!("PASS Run defaults require actual management permission and contain no financial values");
        }

        // 6. Changed source preview rejects creation instead of silently using edited content
        {
            let before = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &ids,
                "admin",
                "save_course_template",
                vec![
                    json!(template),
                    json!({
                        "title": "Fictional source updated after preview",
                        "description": "Changed before creating",
                        "syllabus": block["syllabus"],
                        "prerequisites": block["prerequisites"],
                        "topic_ids": [],
                    }),
                ],
                "aal1",
            )
            .await?;
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(run),
                    financial(&before["source_revision"], true),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("stale source_revision must fail");
            assert!(err.matches("course_run_source_changed"), "{err}");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            count += 1;
            println!("PASS Changed source preview rejects creation instead of silently using edited content");
        }

        // 7. A complete offer reuses the real run/customer/template/session IDs with private role-specific net rounding
        let request_id = random_uuid();
        let payload: Value;
        let job: String;
        {
            let defaults = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await?;
            let counts = db
                .sql("select (select count(*) from public.organisations)||','||(select count(*) from public.course_templates)||','||(select count(*) from public.course_runs)")
                .await?;
            payload = financial(&defaults["source_revision"], true);
            let job_val = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(run),
                    payload.clone(),
                    Value::Null,
                    json!(request_id),
                ],
                "aal1",
            )
            .await?;
            job = job_val.as_str().expect("job id").to_owned();
            assert_eq!(
                db.sql(&format!("select course_run_id from public.jobs where id={}", q(&job)))
                    .await?,
                run
            );
            assert_eq!(
                db.sql("select (select count(*) from public.organisations)||','||(select count(*) from public.course_templates)||','||(select count(*) from public.course_runs)")
                    .await?,
                counts
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions js join public.course_sessions cs on cs.id=js.course_session_id and cs.course_run_id={} and cs.starts_at=js.starts_at and cs.ends_at=js.ends_at where js.job_id={}",
                    q(&run),
                    q(&job)
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select amount||','||total_amount from public.jobs where id={}",
                    q(&job)
                ))
                .await?,
                "0.00,0.00"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.client_course_requests where job_id={}",
                    q(&job)
                ))
                .await?,
                "1"
            );
            count += 1;
            println!("PASS A complete offer reuses the real run/customer/template/session IDs with private role-specific net rounding");
        }

        // 8. Identical retries reuse the offer, and a fresh key creates another offer without terms
        {
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![
                        json!(run),
                        payload.clone(),
                        Value::Null,
                        json!(request_id),
                    ],
                    "aal1",
                )
                .await?,
                json!(job)
            );
            let mut conflicting = payload.clone();
            conflicting
                .as_object_mut()
                .expect("payload object")
                .insert("gross_total_amount".to_owned(), json!(250));
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![json!(run), conflicting, Value::Null, json!(request_id)],
                "aal1",
            )
            .await
            .expect_err("idempotency conflict must fail");
            assert!(err.matches("idempotency conflict"), "{err}");

            let mut optional_payload = payload.clone();
            optional_payload
                .as_object_mut()
                .expect("payload object")
                .remove("terms");
            let another_id = random_uuid();
            let another_val = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(run),
                    optional_payload.clone(),
                    Value::Null,
                    json!(another_id),
                ],
                "aal1",
            )
            .await?;
            let another = another_val.as_str().expect("another job id").to_owned();
            assert_ne!(another, job);
            assert_eq!(
                db.sql(&format!("select length(terms) from public.jobs where id={}", q(&another)))
                    .await?,
                "0"
            );
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![
                        json!(run),
                        optional_payload,
                        Value::Null,
                        json!(another_id),
                    ],
                    "aal1",
                )
                .await?,
                json!(another)
            );
            count += 1;
            println!("PASS Identical retries reuse the offer, and a fresh key creates another offer without terms");
        }

        // 9. Run/source/job linkage and exact source versions freeze after the first offer
        {
            let alias = block["sources"]
                .as_array()
                .expect("sources")
                .iter()
                .find(|item| item["is_primary"].as_bool() == Some(false))
                .expect("non-primary alias source");
            let alias_id = alias["id"].as_str().expect("alias id");

            let err = db
                .sql(&format!(
                    "update public.course_templates set building_block_source_id={} where id={}",
                    q(alias_id),
                    q(&template)
                ))
                .await
                .expect_err("template source freeze");
            assert!(err.matches("immutable"), "{err}");

            let err = db
                .sql(&format!(
                    "update public.course_runs set template_id={} where id={}",
                    q(&source_template),
                    q(&run)
                ))
                .await
                .expect_err("run template freeze");
            assert!(err.matches("immutable"), "{err}");

            let err = db
                .sql(&format!("update public.jobs set course_run_id=null where id={}", q(&job)))
                .await
                .expect_err("job run freeze");
            assert!(err.matches("immutable"), "{err}");

            let err = db
                .sql(&format!(
                    "update public.building_block_sources set sha256=repeat('f',64) where id={}",
                    q(&source_id)
                ))
                .await
                .expect_err("source sha256 freeze");
            assert!(err.matches("immutable"), "{err}");

            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "lecturer",
                    "job_building_block_reference",
                    vec![json!(job)],
                    "aal1",
                )
                .await?["source_id"],
                json!(source_id)
            );
            let err = rpc(
                &db,
                &ids,
                "participant",
                "job_building_block_reference",
                vec![json!(job)],
                "aal1",
            )
            .await
            .expect_err("participant job_building_block_reference");
            assert!(err.matches("unavailable"), "{err}");
            count += 1;
            println!("PASS Run/source/job linkage and exact source versions freeze after the first offer");
        }

        // 10. Linked run venue and visibility can change while job and session references stay intact
        {
            let before = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await?;
            let stripped_sessions: Vec<Value> = before["sessions"]
                .as_array()
                .expect("sessions")
                .iter()
                .map(|s| json!({ "starts_at": s["starts_at"], "ends_at": s["ends_at"] }))
                .collect();
            let run_payload = json!({
                "template_id": template,
                "organisation_id": org,
                "time_zone": before["time_zone"],
                "delivery_type": before["delivery_type"],
                "venue": "Updated fictional course access",
                "published": true,
                "sessions": stripped_sessions,
            });
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "save_course_run",
                    vec![json!(run), run_payload.clone()],
                    "aal1",
                )
                .await?,
                json!(run)
            );
            let after = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(run)],
                "aal1",
            )
            .await?;
            assert_eq!(after["location"], run_payload["venue"]);
            assert_eq!(after["sessions"], before["sessions"]);
            assert_eq!(
                db.sql(&format!("select location from public.jobs where id={}", q(&job)))
                    .await?,
                before["location"].as_str().expect("before location")
            );

            let mut shorter_sessions = run_payload.clone();
            shorter_sessions["sessions"] = json!([stripped_sessions[0]]);
            let err = rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![json!(run), shorter_sessions],
                "aal1",
            )
            .await
            .expect_err("course_locked on session removal");
            assert!(err.matches("course_locked"), "{err}");

            let mut archived_payload = run_payload;
            archived_payload
                .as_object_mut()
                .expect("run_payload object")
                .insert("archived".to_owned(), json!(true));
            let err = rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![json!(run), archived_payload],
                "aal1",
            )
            .await
            .expect_err("course_locked on archive");
            assert!(err.matches("course_locked"), "{err}");

            count += 1;
            println!("PASS Linked run venue and visibility can change while job and session references stay intact");
        }

        // 11. Company template library exposes only its own drafts and rejects foreign run links
        {
            let other_org = random_uuid();
            let other_client = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional second company');\
                 insert into auth.users(id,email) values({},'template-peer@example.invalid');\
                 insert into public.user_roles(user_id,role) values({},'client');\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
                q(&other_org),
                q(&other_client),
                q(&other_client),
                q(&other_client),
                q(&other_org),
            ))
            .await?;

            let own_val = rpc(
                &db,
                &ids,
                "admin",
                "save_course_template",
                vec![
                    Value::Null,
                    json!({
                        "title": "Fictional company-only template",
                        "owner_organisation_id": org,
                    }),
                ],
                "aal1",
            )
            .await?;
            let own = own_val.as_str().expect("own template id").to_owned();

            let count_templates = |user_id: String| {
                let db = db.clone();
                let own = own.clone();
                async move {
                    db.actor(
                        &user_id,
                        &format!("select count(*) from public.course_templates where id={}", q(&own)),
                    )
                    .await
                }
            };
            assert_eq!(count_templates(ids["client"].clone()).await?, "1");
            assert_eq!(count_templates(other_client.clone()).await?, "0");
            assert_eq!(count_templates(ids["management"].clone()).await?, "1");

            let planned_run = create_run(&db, &ids, &org, &own, 14, "admin").await?;
            let read_draft = |user_id: String| {
                let db = db.clone();
                let planned_run = planned_run.clone();
                let org = org.clone();
                async move {
                    db.actor(
                        &user_id,
                        &format!(
                            "select count(*) from public.course_runs where id={} and organisation_id={} and not published",
                            q(&planned_run),
                            q(&org),
                        ),
                    )
                    .await
                }
            };
            assert_eq!(read_draft(ids["admin"].clone()).await?, "1");
            assert_eq!(read_draft(ids["management"].clone()).await?, "1");
            assert_eq!(read_draft(ids["client"].clone()).await?, "1");
            assert_eq!(read_draft(other_client.clone()).await?, "0");

            let err = create_run(&db, &ids, &org, &own, 15, "client")
                .await
                .expect_err("company framework contract required");
            assert!(
                err.matches("PT403: Company framework contract required"),
                "{err}"
            );

            takeover_company_fixture(&db, &ids["management"], &org).await?;
            let company_run = create_run(&db, &ids, &org, &own, 15, "client").await?;

            let read_origin = |user_id: String, course_id: String| {
                let db = db.clone();
                async move {
                    db.actor(
                        &user_id,
                        &format!("select creation_origin from public.course_runs where id={}", q(&course_id)),
                    )
                    .await
                }
            };
            assert_eq!(
                read_origin(ids["management"].clone(), planned_run.clone()).await?,
                "staff"
            );
            assert_eq!(
                read_origin(ids["management"].clone(), company_run.clone()).await?,
                "company"
            );
            assert_eq!(
                read_origin(ids["admin"].clone(), company_run.clone()).await?,
                "company"
            );
            assert_eq!(read_origin(other_client, company_run.clone()).await?, "");

            db.sql(&format!(
                "update public.course_runs set creation_origin='staff' where id={}",
                q(&company_run)
            ))
            .await?;
            assert_eq!(
                read_origin(ids["admin"].clone(), company_run).await?,
                "company"
            );

            // The local fixture and trusted imports write directly as service_role.
            // An organisation and a supplied value cannot establish a human origin.
            let imported = random_uuid();
            assert_eq!(
                db.sql(&format!(
                    "begin; set local role service_role;\
                     set local request.jwt.claims='{{\"role\":\"service_role\"}}';\
                     insert into public.course_runs(id,template_id,organisation_id,creation_origin)\
                     values({},{},{},'staff') returning creation_origin;\
                     rollback",
                    q(&imported),
                    q(&own),
                    q(&org),
                ))
                .await?,
                "unknown"
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('service_role','private.has_permission(text)', 'EXECUTE')"
                )
                .await?,
                "f"
            );
            let err = db
                .sql(&format!(
                    "insert into public.course_runs(template_id,organisation_id) values({},{})",
                    q(&own),
                    q(&other_org)
                ))
                .await
                .expect_err("foreign run link must fail");
            assert!(err.matches("belongs to another company"), "{err}");

            count += 1;
            println!("PASS Company template library exposes only its own drafts and rejects foreign run links");
        }

        // 12. Client portal sees the linked course and original company fee until membership is withdrawn
        {
            let requests = rpc(&db, &ids, "client", "client_requests", vec![], "aal1").await?;
            let req_arr = requests.as_array().expect("client_requests array");
            assert_eq!(req_arr.len(), 2);
            let matched = req_arr
                .iter()
                .find(|r| r["job_id"].as_str() == Some(job.as_str()))
                .expect("matching request");
            assert_eq!(matched["gross_total_amount"].as_f64(), Some(200.02));
            assert_eq!(
                db.actor(
                    &ids["client"],
                    &format!("select count(*) from public.building_blocks where id={}", q(&block_id))
                )
                .await?,
                "0"
            );
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={}",
                q(&ids["client"])
            ))
            .await?;
            assert_eq!(
                rpc(&db, &ids, "client", "client_requests", vec![], "aal1").await?,
                json!([])
            );
            assert_eq!(
                db.actor(&ids["client"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            count += 1;
            println!("PASS Client portal sees the linked course and original company fee until membership is withdrawn");
        }

        // 13. Management net offers cannot configure/read gross, and preserve unknown historical gross
        {
            let net_run = create_run(&db, &ids, &org, &template, 10, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "management",
                "course_run_job_defaults",
                vec![json!(net_run)],
                "aal1",
            )
            .await?;
            let err = rpc(
                &db,
                &ids,
                "management",
                "create_course_run_job",
                vec![
                    json!(net_run),
                    financial(&preview["source_revision"], true),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("management gross offer must fail");
            assert!(err.matches("Gross finance permission"), "{err}");

            let net_job_val = rpc(
                &db,
                &ids,
                "management",
                "create_course_run_job",
                vec![
                    json!(net_run),
                    financial(&preview["source_revision"], false),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await?;
            let net_job = net_job_val.as_str().expect("net_job id");
            let report = rpc(&db, &ids, "admin", "commission_report", vec![], "aal1").await?;
            let row = report
                .as_array()
                .expect("commission_report array")
                .iter()
                .find(|item| item["job_id"].as_str() == Some(net_job))
                .expect("net_job in commission_report");
            assert_eq!(row["pricing_model"], json!("legacy_net"));
            assert_eq!(row["gross_total_amount"], Value::Null);
            assert_eq!(row["lecturer_net_total_amount"].as_f64(), Some(100.0));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.client_course_requests where job_id={}",
                    q(net_job)
                ))
                .await?,
                "0"
            );
            let err = db
                .actor_with_aal(
                    &ids["management"],
                    "aal1",
                    "select * from private.course_run_job_requests",
                )
                .await
                .expect_err("management select private.course_run_job_requests");
            assert!(err.matches("permission denied"), "{err}");
            count += 1;
            println!("PASS Management net offers cannot configure/read gross, and preserve unknown historical gross");
        }

        // 14. Management sets a scoped explicit price on an own offer linked to an existing run
        {
            let own_run = create_run(&db, &ids, &org, &template, 17, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "management",
                "course_run_job_defaults",
                vec![json!(own_run)],
                "aal1",
            )
            .await?;
            let key = random_uuid();
            let own_payload = financial(&preview["source_revision"], true);
            let made_val = rpc(
                &db,
                &ids,
                "management",
                "create_course_run_job",
                vec![
                    json!(own_run),
                    own_payload.clone(),
                    json!(25.5),
                    json!(key),
                ],
                "aal1",
            )
            .await?;
            let made = made_val.as_str().expect("made job id").to_owned();
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "management",
                    "create_course_run_job",
                    vec![
                        json!(own_run),
                        own_payload.clone(),
                        json!(25.5),
                        json!(key),
                    ],
                    "aal1",
                )
                .await?,
                json!(made)
            );
            let pricing = rpc(
                &db,
                &ids,
                "management",
                "commission_offer_policy",
                vec![json!(made)],
                "aal1",
            )
            .await?;
            assert_eq!(pricing["platform_percent_override"].as_f64(), Some(25.5));
            assert_eq!(
                pricing["gross_total_amount"].as_f64(),
                own_payload["gross_total_amount"].as_f64()
            );
            let err = rpc(
                &db,
                &ids,
                "management",
                "commission_offer_policy",
                vec![json!(job)],
                "aal1",
            )
            .await
            .expect_err("foreign offer policy must fail");
            assert!(err.matches("42501"), "{err}");

            let offers = rpc(&db, &ids, "lecturer", "job_offers", vec![], "aal1").await?;
            let lecture_offer = offers
                .as_array()
                .expect("job_offers array")
                .iter()
                .find(|item| item["id"].as_str() == Some(made.as_str()))
                .expect("made offer in job_offers");
            assert_eq!(lecture_offer["total_amount"].as_f64(), Some(149.01));
            rpc(
                &db,
                &ids,
                "management",
                "set_job_commission",
                vec![json!(made), json!(100), json!(200), json!(20)],
                "aal1",
            )
            .await?;
            let updated_pricing = rpc(
                &db,
                &ids,
                "management",
                "commission_offer_policy",
                vec![json!(made)],
                "aal1",
            )
            .await?;
            assert_eq!(
                updated_pricing["platform_percent_override"].as_f64(),
                Some(20.0)
            );
            count += 1;
            println!("PASS Management sets a scoped explicit price on an own offer linked to an existing run");
        }

        // 15. One active course draft survives concurrent saves and remains editable
        {
            let draft_run = create_run(&db, &ids, &org, &template, 82, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(draft_run)],
                "aal1",
            )
            .await?;
            let mut draft_admin = financial(&preview["source_revision"], true);
            draft_admin
                .as_object_mut()
                .expect("object")
                .insert("status".to_owned(), json!("draft"));
            let mut draft_mgmt = financial(&preview["source_revision"], false);
            draft_mgmt
                .as_object_mut()
                .expect("object")
                .insert("status".to_owned(), json!("draft"));

            let reqs = [
                ("admin", draft_admin, random_uuid()),
                ("management", draft_mgmt, random_uuid()),
            ];
            let (res0, res1) = tokio::join!(
                rpc(
                    &db,
                    &ids,
                    reqs[0].0,
                    "create_course_run_job",
                    vec![
                        json!(draft_run),
                        reqs[0].1.clone(),
                        Value::Null,
                        json!(reqs[0].2),
                    ],
                    "aal1",
                ),
                rpc(
                    &db,
                    &ids,
                    reqs[1].0,
                    "create_course_run_job",
                    vec![
                        json!(draft_run),
                        reqs[1].1.clone(),
                        Value::Null,
                        json!(reqs[1].2),
                    ],
                    "aal1",
                ),
            );
            let attempts = [res0, res1];
            let winner_idx = attempts
                .iter()
                .position(Result::is_ok)
                .expect("one concurrent draft save must win");
            let loser_idx = 1 - winner_idx;
            let saved = attempts[winner_idx]
                .as_ref()
                .expect("winner")
                .as_str()
                .expect("saved id")
                .to_owned();
            let loser_err = attempts[loser_idx]
                .as_ref()
                .expect_err("second concurrent draft save must lose");
            assert!(loser_err.matches("course_run_draft_exists"), "{loser_err}");

            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    reqs[winner_idx].0,
                    "create_course_run_job",
                    vec![
                        json!(draft_run),
                        reqs[winner_idx].1.clone(),
                        Value::Null,
                        json!(reqs[winner_idx].2),
                    ],
                    "aal1",
                )
                .await?,
                json!(saved)
            );
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(draft_run),
                    financial(&preview["source_revision"], true),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("create while draft exists");
            assert!(err.matches("course_run_draft_exists"), "{err}");

            let err = db
                .sql(&format!(
                    "insert into public.jobs (\
                     course_run_id,title,customer_name,delivery_type,amount,total_amount,currency,rate_unit,terms\
                     ) values ({},'Second draft','Fictional academy','online',10,10,'EUR','fixed_total','')",
                    q(&draft_run)
                ))
                .await
                .expect_err("jobs_one_course_draft_idx");
            assert!(err.matches("jobs_one_course_draft_idx"), "{err}");

            let version: i64 = db
                .sql(&format!(
                    "select lifecycle_version from public.jobs where id={}",
                    q(&saved)
                ))
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse lifecycle_version: {e}")))?;
            rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(saved),
                    json!("published"),
                    json!(version),
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await?;
            let next = rpc(
                &db,
                &ids,
                reqs[loser_idx].0,
                "create_course_run_job",
                vec![
                    json!(draft_run),
                    reqs[loser_idx].1.clone(),
                    Value::Null,
                    json!(reqs[loser_idx].2),
                ],
                "aal1",
            )
            .await?;
            assert_ne!(next, json!(saved));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where course_run_id={} and status='draft'",
                    q(&draft_run)
                ))
                .await?,
                "1"
            );
            let current_version: i64 = db
                .sql(&format!(
                    "select lifecycle_version from public.jobs where id={}",
                    q(&saved)
                ))
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse current lifecycle_version: {e}")))?;
            let err = rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(saved),
                    json!("draft"),
                    json!(current_version),
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await
            .expect_err("re-drafting when draft exists");
            assert!(err.matches("jobs_one_course_draft_idx"), "{err}");

            count += 1;
            println!("PASS One active course draft survives concurrent saves and remains editable");
        }

        // 16. Two independent management actors can publish separate whole-block offers for one run
        {
            let race_run = create_run(&db, &ids, &org, &template, 20, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(race_run)],
                "aal1",
            )
            .await?;
            let (r1, r2) = tokio::join!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![
                        json!(race_run),
                        financial(&preview["source_revision"], true),
                        Value::Null,
                        json!(random_uuid()),
                    ],
                    "aal1",
                ),
                rpc(
                    &db,
                    &ids,
                    "management",
                    "create_course_run_job",
                    vec![
                        json!(race_run),
                        financial(&preview["source_revision"], false),
                        Value::Null,
                        json!(random_uuid()),
                    ],
                    "aal1",
                ),
            );
            r1?;
            r2?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where course_run_id={}",
                    q(&race_run)
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions where job_id in(select id from public.jobs where course_run_id={})",
                    q(&race_run)
                ))
                .await?,
                "4"
            );
            count += 1;
            println!("PASS Two independent management actors can publish separate whole-block offers for one run");
        }

        // 17. Closed offer payload rejects forged source/schedule, malformed rates and missing/expired data
        {
            let invalid_run = create_run(&db, &ids, &org, &template, 30, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(invalid_run)],
                "aal1",
            )
            .await?;
            let base = financial(&preview["source_revision"], true);
            let bad_extras = [
                json!({ "template_id": random_uuid() }),
                json!({ "sessions": [] }),
                json!({ "source_revision": Value::Null }),
                json!({ "gross_amount": "100" }),
                json!({ "gross_amount": -1 }),
                json!({ "currency": "GBP" }),
                json!({ "claim_deadline": "2037-01-01T09:00" }),
                json!({ "claim_deadline": "2020-01-01T09:00:00Z" }),
                json!({ "requires_contract": "false" }),
            ];
            for extra in bad_extras {
                let mut merged = base.clone();
                let map = merged.as_object_mut().expect("base object");
                for (k, v) in extra.as_object().expect("extra object") {
                    map.insert(k.clone(), v.clone());
                }
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![
                        json!(invalid_run),
                        merged,
                        Value::Null,
                        json!(random_uuid()),
                    ],
                    "aal1",
                )
                .await
                .expect_err("invalid closed offer payload must fail");
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where course_run_id={}",
                    q(&invalid_run)
                ))
                .await?,
                "0"
            );
            let mut chf_payload = base;
            let chf_map = chf_payload.as_object_mut().expect("base object");
            chf_map.insert("currency".to_owned(), json!("CHF"));
            chf_map.insert("status".to_owned(), json!("draft"));
            let chf_offer = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(invalid_run),
                    chf_payload,
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await?;
            let chf_id = chf_offer.as_str().expect("chf offer id");
            assert_eq!(
                db.sql(&format!("select currency from public.jobs where id={}", q(chf_id)))
                    .await?,
                "CHF"
            );
            count += 1;
            println!("PASS Closed offer payload rejects forged source/schedule, malformed rates and missing/expired data");
        }

        // 18. A plain unlinked preview has no catalogue or customer record and only its linked offer can be created
        {
            let plain_tpl_val = rpc(
                &db,
                &ids,
                "admin",
                "save_course_template",
                vec![Value::Null, json!({ "title": "Fictional ordinary template" })],
                "aal1",
            )
            .await?;
            let plain_template = plain_tpl_val.as_str().expect("plain template id");
            let start_ms = now_ms() + 160 * 86_400_000;
            let plain_run_val = rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![
                    Value::Null,
                    json!({
                        "template_id": plain_template,
                        "sessions": [{
                            "starts_at": format_utc_millis(start_ms)?,
                            "ends_at": format_utc_millis(start_ms + 3_600_000)?,
                        }],
                    }),
                ],
                "aal1",
            )
            .await?;
            let plain_run = plain_run_val.as_str().expect("plain run id");
            let preview = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(plain_run)],
                "aal1",
            )
            .await?;
            assert_eq!(preview["organisation_id"], Value::Null);
            assert_eq!(preview["customer_name"], json!(""));
            assert_eq!(preview["building_block_id"], Value::Null);
            assert_eq!(preview["building_block_source_id"], Value::Null);
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(plain_run),
                    financial(&preview["source_revision"], true),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("plain unlinked run requires customer");
            assert!(err.matches("course_run_customer_required"), "{err}");

            let linked_run = create_run(&db, &ids, &org, plain_template, 65, "admin").await?;
            let current = rpc(
                &db,
                &ids,
                "management",
                "course_run_job_defaults",
                vec![json!(linked_run)],
                "aal1",
            )
            .await?;
            let linked_job = rpc(
                &db,
                &ids,
                "management",
                "create_course_run_job",
                vec![
                    json!(linked_run),
                    financial(&current["source_revision"], false),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "management",
                    "job_building_block_reference",
                    vec![linked_job],
                    "aal1",
                )
                .await?,
                Value::Null
            );
            count += 1;
            println!("PASS A plain unlinked preview has no catalogue or customer record and only its linked offer can be created");
        }

        // 19. Participant accounts cannot access source blocks even when historical enrolment remains
        {
            let participant_id = db
                .sql(&format!(
                    "update auth.users set email_confirmed_at=now() where id={};\
                     select luminovia_user_id from public.profiles where id={};",
                    q(&ids["participant"]),
                    q(&ids["participant"]),
                ))
                .await?;
            rpc(
                &db,
                &ids,
                "admin",
                "request_company_participant_link",
                vec![json!(org), json!(participant_id), json!(random_uuid())],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &ids,
                "participant",
                "accept_company_participant_invitation",
                vec![json!(org), json!(1), json!(random_uuid())],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &ids,
                "admin",
                "manage_course_enrolment",
                vec![json!(run), json!(ids["participant"]), json!("enrolled")],
                "aal1",
            )
            .await?;
            assert_eq!(
                db.actor(&ids["participant"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            assert_eq!(
                db.actor(&ids["stranger"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            rpc(
                &db,
                &ids,
                "admin",
                "manage_course_enrolment",
                vec![json!(run), json!(ids["participant"]), json!("removed")],
                "aal1",
            )
            .await?;
            assert_eq!(
                db.actor(&ids["participant"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            count += 1;
            println!("PASS Participant accounts cannot access source blocks even when historical enrolment remains");
        }

        // 20. Actual whole-block claim fixes lecturer compensation independently of later offer values
        {
            let version: i64 = db
                .actor(
                    &ids["lecturer"],
                    &format!(
                        "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'={}",
                        q(&job)
                    ),
                )
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse terms_version: {e}")))?;
            let claim = rpc(
                &db,
                &ids,
                "lecturer",
                "claim_job",
                vec![json!(job), json!(random_uuid()), json!(version)],
                "aal1",
            )
            .await?;
            assert_eq!(claim["status"], json!("confirmed"));
            let claim_id = claim["claim_id"].as_str().expect("claim_id");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={}",
                    q(claim_id)
                ))
                .await?,
                "2"
            );
            // The fixture configures a 31% lecturer share. Round the accepted
            // full-block charge of 200.02 EUR once and persist that exact quote.
            assert_eq!(
                db.sql(&format!(
                    "select gross_total_amount||','||lecturer_net_total_amount from private.claim_revenue_ledger where claim_id={}",
                    q(claim_id)
                ))
                .await?,
                "200.02,62.01"
            );
            db.sql(&format!(
                "update public.jobs set amount=7,total_amount=14 where id={}",
                q(&job)
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select total_amount from public.job_claims where id={}",
                    q(claim_id)
                ))
                .await?,
                "62.01"
            );
            let err = rpc(
                &db,
                &ids,
                "admin",
                "set_job_commission",
                vec![json!(job), json!(900), json!(1800), Value::Null],
                "aal1",
            )
            .await
            .expect_err("set_job_commission after claim");
            assert!(err.matches("unaccepted offers"), "{err}");
            count += 1;
            println!("PASS Actual whole-block claim fixes lecturer compensation independently of later offer values");
        }

        // 21. Assigning a company retains exact session IDs when the schedule has not changed
        {
            let draft = json!({
                "template_id": template,
                "organisation_id": Value::Null,
                "time_zone": "UTC",
                "delivery_type": "online",
                "venue": "",
                "published": false,
                "sessions": [
                    { "starts_at": "2060-02-01T10:00:00Z", "ends_at": "2060-02-01T14:00:00Z" },
                    { "starts_at": "2060-02-02T10:00:00Z", "ends_at": "2060-02-02T14:00:00Z" },
                ],
            });
            let target_val = rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![Value::Null, draft.clone()],
                "aal1",
            )
            .await?;
            let target = target_val.as_str().expect("target run id").to_owned();
            let before = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(target)],
                "aal1",
            )
            .await?;

            let mut assigned = draft;
            let assigned_map = assigned.as_object_mut().expect("assigned object");
            assigned_map.insert("organisation_id".to_owned(), json!(org));
            assigned_map.insert("time_zone".to_owned(), json!("Europe/Berlin"));
            assigned_map.insert("venue".to_owned(), json!("Fictional course room"));
            assigned_map.insert(
                "sessions".to_owned(),
                json!([
                    { "starts_at": "2060-02-02T11:00:00+01:00", "ends_at": "2060-02-02T15:00:00+01:00" },
                    { "starts_at": "2060-02-01T11:00:00+01:00", "ends_at": "2060-02-01T15:00:00+01:00" },
                ]),
            );
            rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![json!(target), assigned.clone()],
                "aal1",
            )
            .await?;
            let updated = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(target)],
                "aal1",
            )
            .await?;
            assert_eq!(updated["organisation_id"], json!(org));
            assert_eq!(updated["time_zone"], assigned["time_zone"]);
            assert_eq!(updated["location"], assigned["venue"]);
            assert_eq!(updated["sessions"], before["sessions"]);

            let mut overlapping = assigned.clone();
            overlapping["venue"] = json!("Invalid save must roll back");
            overlapping["sessions"] = json!([assigned["sessions"][0], assigned["sessions"][0]]);
            let err = rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![json!(target), overlapping],
                "aal1",
            )
            .await
            .expect_err("overlapping sessions must fail");
            assert!(err.matches("Invalid or overlapping sessions"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "course_run_job_defaults",
                    vec![json!(target)],
                    "aal1",
                )
                .await?,
                updated
            );

            let mut modified_session0 = assigned["sessions"][0].clone();
            modified_session0["ends_at"] = json!("2060-02-02T16:00:00+01:00");
            let mut resched_payload = assigned;
            resched_payload["sessions"] = json!([modified_session0, resched_payload["sessions"][1]]);
            rpc(
                &db,
                &ids,
                "admin",
                "save_course_run",
                vec![json!(target), resched_payload],
                "aal1",
            )
            .await?;
            let rescheduled = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(target)],
                "aal1",
            )
            .await?;
            assert_eq!(rescheduled["sessions"][0], updated["sessions"][0]);
            assert_eq!(
                rescheduled["sessions"][1]["starts_at"],
                updated["sessions"][1]["starts_at"]
            );
            assert_eq!(
                parse_rfc3339_ms(
                    rescheduled["sessions"][1]["ends_at"]
                        .as_str()
                        .expect("ends_at")
                )?,
                parse_rfc3339_ms("2060-02-02T15:00:00Z")?
            );
            assert_ne!(
                rescheduled["sessions"][1]["source_course_session_id"],
                updated["sessions"][1]["source_course_session_id"]
            );
            count += 1;
            println!("PASS Assigning a company retains exact session IDs when the schedule has not changed");
        }

        // 22. Marketplace copy is independent of course content and editable only before a claim
        {
            let copy_run = create_run(&db, &ids, &org, &template, 81, "admin").await?;
            let preview = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(copy_run)],
                "aal1",
            )
            .await?;
            let mut settings = financial(&preview["source_revision"], true);
            settings
                .as_object_mut()
                .expect("settings object")
                .insert("status".to_owned(), json!("draft"));

            for bad in [
                json!({ "title": Value::Null }),
                json!({ "title": " \t " }),
                json!({ "title": "x".repeat(201) }),
                json!({ "description": false }),
                json!({ "description": "x".repeat(12_001) }),
                json!({ "sessions": [] }),
                json!({ "organisation_id": random_uuid() }),
            ] {
                let mut merged = settings.clone();
                let map = merged.as_object_mut().expect("merged object");
                for (k, v) in bad.as_object().expect("bad object") {
                    map.insert(k.clone(), v.clone());
                }
                let err = rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![json!(copy_run), merged, Value::Null, json!(random_uuid())],
                    "aal1",
                )
                .await
                .expect_err("invalid listing payload must fail 22023");
                assert!(err.matches("22023"), "{err}");
            }

            let mut draft_copy = settings;
            let dc_map = draft_copy.as_object_mut().expect("draft_copy object");
            dc_map.insert(
                "title".to_owned(),
                json!("  Fictional marketplace listing  "),
            );
            dc_map.insert("description".to_owned(), json!(""));

            let err = rpc(
                &db,
                &ids,
                "lecturer",
                "create_course_run_job",
                vec![
                    json!(copy_run),
                    draft_copy.clone(),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("lecturer cannot create_course_run_job");
            assert!(err.matches("42501"), "{err}");

            let key = random_uuid();
            let listing_val = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(copy_run),
                    draft_copy.clone(),
                    Value::Null,
                    json!(key),
                ],
                "aal1",
            )
            .await?;
            let listing = listing_val.as_str().expect("listing id").to_owned();
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![
                        json!(copy_run),
                        draft_copy.clone(),
                        Value::Null,
                        json!(key),
                    ],
                    "aal1",
                )
                .await?,
                json!(listing)
            );
            let mut changed_retry = draft_copy;
            changed_retry["title"] = json!("Changed retry");
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![json!(copy_run), changed_retry, Value::Null, json!(key)],
                "aal1",
            )
            .await
            .expect_err("idempotency conflict on title change");
            assert!(
                err.message
                    .to_ascii_lowercase()
                    .contains("idempotency conflict"),
                "{err}"
            );

            let stored = || {
                let db = db.clone();
                let listing = listing.clone();
                async move {
                    db.sql_json(&format!(
                        "select jsonb_build_object('title',title,'description',description,'status',status,'version',lifecycle_version) from public.jobs where id={}",
                        q(&listing)
                    ))
                    .await
                }
            };
            let s = stored().await?;
            assert_eq!(
                json!({
                    "title": s["title"],
                    "description": s["description"],
                    "status": s["status"],
                }),
                json!({
                    "title": "Fictional marketplace listing",
                    "description": "",
                    "status": "draft",
                })
            );
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "course_run_job_defaults",
                    vec![json!(copy_run)],
                    "aal1",
                )
                .await?,
                preview
            );
            let source_request = db
                .sql_json(&format!(
                    "select payload from private.client_course_requests where job_id={}",
                    q(&listing)
                ))
                .await?;
            assert_eq!(source_request["title"], preview["title"]);
            assert_eq!(source_request["description"], preview["description"]);

            let err = rpc(
                &db,
                &ids,
                "lecturer",
                "job_detail",
                vec![json!(listing)],
                "aal1",
            )
            .await
            .expect_err("lecturer cannot read draft job_detail");
            assert!(err.matches("42501"), "{err}");

            let edit = json!({
                "title": "Fictional published training offer",
                "description": "x".repeat(12_000),
            });
            let initial_version = s["version"].clone();
            let err = rpc(
                &db,
                &ids,
                "lecturer",
                "manage_job_offer",
                vec![
                    json!(listing),
                    json!("edit"),
                    initial_version.clone(),
                    json!(random_uuid()),
                    edit.clone(),
                ],
                "aal1",
            )
            .await
            .expect_err("lecturer cannot edit job offer");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(listing),
                    json!("edit"),
                    initial_version.clone(),
                    json!(random_uuid()),
                    edit.clone(),
                ],
                "aal1",
            )
            .await?;

            let err = rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(listing),
                    json!("published"),
                    initial_version,
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await
            .expect_err("stale lifecycle_version must fail 40001");
            assert!(err.matches("40001"), "{err}");

            let next_ver = stored().await?["version"].clone();
            rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(listing),
                    json!("published"),
                    next_ver,
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await?;

            let published = rpc(
                &db,
                &ids,
                "lecturer",
                "job_detail",
                vec![json!(listing)],
                "aal1",
            )
            .await?;
            assert_eq!(published["title"], edit["title"]);
            assert_eq!(published["description"], edit["description"]);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions js \
                     join public.course_sessions cs on cs.id=js.course_session_id \
                     where js.job_id={} and cs.course_run_id={} \
                       and cs.starts_at=js.starts_at and cs.ends_at=js.ends_at",
                    q(&listing),
                    q(&copy_run),
                ))
                .await?,
                "2"
            );
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "lecturer",
                    "claim_job",
                    vec![
                        json!(listing),
                        json!(random_uuid()),
                        published["terms_version"].clone(),
                    ],
                    "aal1",
                )
                .await?["status"],
                json!("confirmed")
            );
            let claimed_ver = stored().await?["version"].clone();
            let err = rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(listing),
                    json!("edit"),
                    claimed_ver,
                    json!(random_uuid()),
                    json!({ "title": "Attempt to rewrite accepted listing" }),
                ],
                "aal1",
            )
            .await
            .expect_err("cannot edit claimed listing");
            let lower = err.message.to_ascii_lowercase();
            assert!(
                lower.contains("cancel confirmed work") || lower.contains("accepted history"),
                "{err}"
            );
            assert_eq!(stored().await?["title"], edit["title"]);
            count += 1;
            println!("PASS Marketplace copy is independent of course content and editable only before a claim");
        }

        // 23. Suspended sessions lose catalogue/API access and every exposed table retains RLS
        {
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&ids["lecturer"])
            ))
            .await?;
            assert_eq!(
                db.actor(&ids["lecturer"], "select count(*) from public.building_blocks")
                    .await?,
                "0"
            );
            let err = rpc(
                &db,
                &ids,
                "lecturer",
                "job_building_block_reference",
                vec![json!(job)],
                "aal1",
            )
            .await
            .expect_err("suspended lecturer job_building_block_reference");
            assert!(err.matches("unavailable"), "{err}");
            assert_eq!(
                db.sql("select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity")
                    .await?,
                "0"
            );
            count += 1;
            println!("PASS Suspended sessions lose catalogue/API access and every exposed table retains RLS");
        }

        // 24. Direct internal staffing is scoped per offer, with an aggregate versioned publication preview
        {
            let own_tpl_val = rpc(
                &db,
                &ids,
                "admin",
                "save_course_template",
                vec![
                    Value::Null,
                    json!({ "title": "Fictional internal staffing", "topic_ids": [] }),
                ],
                "aal1",
            )
            .await?;
            let own_template = own_tpl_val.as_str().expect("own_template id");
            let own_run = create_run(&db, &ids, &org, own_template, 91, "admin").await?;
            let defaults = rpc(
                &db,
                &ids,
                "admin",
                "course_run_job_defaults",
                vec![json!(own_run)],
                "aal1",
            )
            .await?;
            assert_eq!(defaults["has_company_lecturers"], json!(false));

            let position = json!({
                "source_revision": defaults["source_revision"],
                "own_lecturers_only": true,
                "status": "draft",
            });
            let err = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(own_run),
                    position.clone(),
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("course_offer_roster_required");
            assert!(err.matches("course_offer_roster_required"), "{err}");

            let assigned = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'staffing-linked@example.invalid');\
                 insert into public.user_roles(user_id,role) values({},'lecturer');",
                q(&assigned),
                q(&assigned),
            ))
            .await?;
            rpc(
                &db,
                &ids,
                "admin",
                "set_company_lecturer",
                vec![json!(org), json!(assigned), json!(false)],
                "aal1",
            )
            .await?;

            let request = random_uuid();
            let internal_val = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![json!(own_run), position.clone(), Value::Null, json!(request)],
                "aal1",
            )
            .await?;
            let internal = internal_val.as_str().expect("internal job id").to_owned();
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "create_course_run_job",
                    vec![json!(own_run), position, Value::Null, json!(request)],
                    "aal1",
                )
                .await?,
                json!(internal)
            );
            assert_eq!(
                rpc(
                    &db,
                    &ids,
                    "admin",
                    "course_offer_publication_preview",
                    vec![json!(internal)],
                    "aal1",
                )
                .await?["eligible"],
                json!(false)
            );
            takeover_lecturer_fixtures(&db, &[&assigned], true).await?;

            let before = rpc(
                &db,
                &ids,
                "admin",
                "course_offer_publication_preview",
                vec![json!(internal)],
                "aal1",
            )
            .await?;
            let expected_version: i64 = db
                .sql(&format!(
                    "select lifecycle_version from public.jobs where id={}",
                    q(&internal)
                ))
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse lifecycle_version: {e}")))?;
            assert_eq!(
                before,
                json!({
                    "version": expected_version,
                    "audience": "company",
                    "billable": false,
                    "eligible": true,
                    "ready": true,
                })
            );
            let err = db
                .actor(
                    &assigned,
                    &format!("select public.course_offer_publication_preview({})", q(&internal)),
                )
                .await
                .expect_err("assigned lecturer cannot call publication preview");
            assert!(err.matches("42501"), "{err}");

            // A claim may already hold the lecturer lock while publication has
            // the job row. A waiting roster update must leave the company unlocked.
            let advisory = format!("pg_catalog.hashtextextended({},0)", q(&assigned));
            let claim_lock = tokio::spawn({
                let db = db.clone();
                let advisory = advisory.clone();
                async move {
                    db.sql(&format!(
                        "begin; select pg_advisory_xact_lock({advisory}); select pg_sleep(3); commit;"
                    ))
                    .await
                }
            });
            let mut remove_handle = None;
            let lock_res: Result<(), QaError> = async {
                wait_for(&db, &format!("select not pg_try_advisory_xact_lock({advisory})")).await?;
                let rh = tokio::spawn({
                    let db = db.clone();
                    let ids = ids.clone();
                    let org = org.clone();
                    let assigned = assigned.clone();
                    async move {
                        rpc(
                            &db,
                            &ids,
                            "admin",
                            "set_company_lecturer",
                            vec![json!(org), json!(assigned), json!(true)],
                            "aal1",
                        )
                        .await
                    }
                });
                remove_handle = Some(rh);
                wait_for(
                    &db,
                    &format!(
                        "select exists(select 1 from pg_stat_activity \
                         where wait_event_type='Lock' and wait_event='advisory' \
                           and strpos(query, {}) > 0 \
                           and strpos(query, 'public.set_company_lecturer') > 0)",
                        q(&assigned)
                    ),
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "begin; select id from public.organisations where id={} for share nowait; rollback;",
                        q(&org)
                    ))
                    .await?,
                    org
                );
                Ok(())
            }
            .await;
            let claim_res = claim_lock
                .await
                .map_err(|e| QaError::new(format!("claimLock task panicked: {e}")))?;
            let remove_res = match remove_handle {
                Some(rh) => Some(
                    rh.await
                        .map_err(|e| QaError::new(format!("remove task panicked: {e}")))?,
                ),
                None => None,
            };
            lock_res?;
            claim_res?;
            if let Some(res) = remove_res {
                res?;
            }

            let removed = rpc(
                &db,
                &ids,
                "admin",
                "course_offer_publication_preview",
                vec![json!(internal)],
                "aal1",
            )
            .await?;
            let mut expected_removed = before.clone();
            expected_removed["eligible"] = json!(false);
            expected_removed["ready"] = json!(false);
            assert_eq!(removed, expected_removed);

            let err = rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(internal),
                    json!("published"),
                    before["version"].clone(),
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await
            .expect_err("course_offer_roster_required on publish");
            assert!(err.matches("course_offer_roster_required"), "{err}");

            rpc(
                &db,
                &ids,
                "admin",
                "set_company_lecturer",
                vec![json!(org), json!(assigned), json!(false)],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &ids,
                "admin",
                "manage_job_offer",
                vec![
                    json!(internal),
                    json!("published"),
                    before["version"].clone(),
                    json!(random_uuid()),
                    json!({}),
                ],
                "aal1",
            )
            .await?;

            let mut external_payload = financial(&defaults["source_revision"], true);
            let ext_map = external_payload.as_object_mut().expect("external payload");
            ext_map.insert("status".to_owned(), json!("published"));
            ext_map.insert("requires_contract".to_owned(), json!(false));
            let external_val = rpc(
                &db,
                &ids,
                "admin",
                "create_course_run_job",
                vec![
                    json!(own_run),
                    external_payload,
                    Value::Null,
                    json!(random_uuid()),
                ],
                "aal1",
            )
            .await?;
            let external = external_val.as_str().expect("external job id");

            let outsider = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'staffing-outsider@example.invalid');\
                 insert into public.user_roles(user_id,role) values({},'lecturer');",
                q(&outsider),
                q(&outsider),
            ))
            .await?;
            // Raw job rows include protected customer data; lecturers use the scoped offer RPCs.
            assert_eq!(
                db.actor(
                    &outsider,
                    &format!(
                        "select count(*) from public.jobs where id in ({},{})",
                        q(&internal),
                        q(external)
                    )
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &outsider,
                    &format!("select count(*) from public.jobs where id = {}", q(external))
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_commission_offers where job_id = {}",
                    q(&internal)
                ))
                .await?,
                "0"
            );
            count += 1;
            println!("PASS Direct internal staffing is scoped per offer, with an aggregate versioned publication preview");
        }

        println!("\n{count} course building-block curriculum/source/run-offer PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_course_building_blocks failed");
}

#[tokio::test]
async fn db_course_draft_upgrade() {
    if !qa::require_portal_test_mode("db_course_draft_upgrade") {
        return;
    }

    with_test_database(
        "course_draft_upgrade",
        TestDatabaseOptions::migrations_through("20261123073248"),
        |db: Arc<TestDatabase>| async move {
            let template = random_uuid();
            let run = random_uuid();
            let other_run = random_uuid();
            let old = random_uuid();
            let newest = random_uuid();
            let other = random_uuid();
            let published = random_uuid();

            db.sql(&format!(
                "insert into public.course_templates(id,title) values ({},'Fictional course');\
                 insert into public.course_runs(id,template_id) values ({},{}), ({},{});\
                 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,\
                                         amount,total_amount,currency,rate_unit,terms,status,created_at)\
                 values\
                   ({}, {}, 'Earlier text','Fictional academy','online',10,10,'EUR','fixed_total','Original terms','draft','2026-06-01'),\
                   ({}, {}, 'Latest text','Fictional academy','online',12,12,'EUR','fixed_total','Updated terms','draft','2026-06-02'),\
                   ({}, {}, 'Other course','Fictional academy','online',10,10,'EUR','fixed_total','','draft','2026-06-01'),\
                   ({}, {}, 'Listed','Fictional academy','online',20,20,'EUR','fixed_total','','published','2026-06-01');",
                q(&template),
                q(&run),
                q(&template),
                q(&other_run),
                q(&template),
                q(&old),
                q(&run),
                q(&newest),
                q(&run),
                q(&other),
                q(&other_run),
                q(&published),
                q(&run),
            ))
            .await?;

            let migration_sql =
                read_migration_text("20261123085923_single_active_course_offer_draft.sql")?;
            db.sql(migration_sql).await?;

            let rows = db
                .sql_json(&format!(
                    "select jsonb_object_agg(id, jsonb_build_array(status,title,terms,lifecycle_version)) \
                     from public.jobs where id in ({},{},{},{})",
                    q(&old),
                    q(&newest),
                    q(&other),
                    q(&published),
                ))
                .await?;
            assert_eq!(
                rows,
                json!({
                    old: ["archived", "Earlier text", "Original terms", 2],
                    newest: ["draft", "Latest text", "Updated terms", 1],
                    other: ["draft", "Other course", "", 1],
                    published: ["published", "Listed", "", 1],
                })
            );
            println!("PASS Existing duplicate drafts are archived without losing text and terms or changing other jobs.");
            Ok(())
        },
    )
    .await
    .expect("db_course_draft_upgrade failed");
}
