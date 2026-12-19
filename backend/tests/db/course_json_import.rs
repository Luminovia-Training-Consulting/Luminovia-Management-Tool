//! Exercise exact retries, safe projections and transactional course file binding.
//!
//! Ported from `scripts/course-json-import-db-tests.mjs`.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use unicode_normalization::UnicodeNormalization;

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, sha256_hex};

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("Invalid RFC3339 timestamp '{raw}': {e}")))?;
    let ms = (dt.unix_timestamp_nanos() / 1_000_000) as i64;
    format_utc_millis(ms)
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &str,
    method: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "\n    set local request.path = {};\n    set local request.method = {};\n    select public.require_portal_access();\n    select public.{name}({args})\n  ",
            q(&format!("/rpc/{name}")),
            q(method),
        ),
    )
    .await
}

async fn save_import(
    db: &TestDatabase,
    who: &str,
    id: &str,
    organisation: Option<&str>,
    payload: &Value,
    publish: bool,
) -> Result<Value, QaError> {
    let org_sql = match organisation {
        Some(org) => q(org),
        None => "null".to_owned(),
    };
    let payload_str = serde_json::to_string(payload)?;
    rpc(
        db,
        who,
        "import_course_json",
        &format!("{},{org_sql},{}::jsonb,{publish}", q(id), q(&payload_str)),
        "POST",
    )
    .await
}

async fn export_run(
    db: &TestDatabase,
    who: &str,
    id: &str,
    budget: bool,
    materials: bool,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_json_export",
        &format!("null,{},null,{budget},{materials},false", q(id)),
        "POST",
    )
    .await
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got {err}"
    );
}

#[tokio::test]
async fn db_course_json_import() {
    if !qa::require_portal_test_mode("db_course_json_import") {
        return;
    }

    with_default_test_database("course_json_import", |db| async move {
        let admin = random_uuid();
        let lecturer = random_uuid();
        let setup_admin = random_uuid();
        let company = random_uuid();
        let destination = random_uuid();
        let topic = random_uuid();
        let doc = random_uuid();
        let version = random_uuid();
        let job_doc = random_uuid();
        let job_version = random_uuid();
        let hash = "a".repeat(64);
        let job_request = random_uuid();

        let staged_key_input = [
            "course-json-material-v1",
            job_request.as_str(),
            "job_before",
            "Outline.pdf",
            "application/pdf",
            hash.as_str(),
        ]
        .join("\0");
        let staged_key_hex = sha256_hex(staged_key_input.as_bytes());
        let variant_nibble = (u8::from_str_radix(&staged_key_hex[16..17], 16)
            .map_err(|e| QaError::new(format!("hex nibble: {e}")))?
            & 3)
            | 8;
        let staged_key = format!(
            "{}-{}-8{}-{:x}{}-{}",
            &staged_key_hex[0..8],
            &staged_key_hex[8..12],
            &staged_key_hex[13..16],
            variant_nibble,
            &staged_key_hex[17..20],
            &staged_key_hex[20..32],
        );

        db.sql(&format!(
            "\n    insert into auth.users(id) values ({}),({}),({});\n    insert into public.user_roles(user_id,role) values ({},'management'),({},'lecturer'),({},'admin');\n    insert into public.organisations(id,name) values ({},'Fictional source'),({},'Fictional destination');\n    insert into public.topics(id,kind,label_de,label_en) values ({},'topic','Fiktives tragbares Modul','Fictional portable module');\n    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n      values ({},{},{},'personal','material','Material.pdf','application/pdf',10,'clean',{}),\n        ({},{},{},'personal','material','Outline.pdf','application/pdf',10,'clean',{});\n    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n      values ({},{},{},{},1,{},'Material.pdf','application/pdf',10,'clean',{}),\n        ({},{},{},{},1,{},'Outline.pdf','application/pdf',10,'clean',{});\n    update public.documents set current_version_id = {} where id = {};\n    update public.documents set current_version_id = {} where id = {};\n  ",
            q(&admin),
            q(&lecturer),
            q(&setup_admin),
            q(&admin),
            q(&lecturer),
            q(&setup_admin),
            q(&company),
            q(&destination),
            q(&topic),
            q(&doc),
            q(&admin),
            q(&admin),
            q(&random_uuid()),
            q(&job_doc),
            q(&admin),
            q(&admin),
            q(&staged_key),
            q(&version),
            q(&doc),
            q(&admin),
            q(&random_uuid()),
            q(&format!("fixture/{version}")),
            q(&hash),
            q(&job_version),
            q(&job_doc),
            q(&admin),
            q(&staged_key),
            q(&format!("fixture/{job_version}")),
            q(&hash),
            q(&version),
            q(&doc),
            q(&job_version),
            q(&job_doc),
        ))
        .await?;

        db.actor(
            &setup_admin,
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&company),
                q(&random_uuid())
            ),
        )
        .await?;

        let session = json!({
            "starts_at": "2042-06-07T08:30:00+02:00",
            "ends_at": "2042-06-07T12:15:00+02:00",
        });
        let template = json!({
            "format": "luminovia.course",
            "version": 1,
            "organisation_name": "Fictional destination",
            "course": {
                "title": "Portable SQL fixture",
                "description": "Custom description",
                "syllabus": "Two modules",
                "prerequisites": "No prerequisite",
                "exam_required": true,
                "topics": [{ "kind": "topic", "label_de": "Fiktives tragbares Modul", "label_en": "Fictional portable module" }],
                "planning_budget": { "amount": 425.5, "currency": "EUR", "rate_unit": "per_day" },
            },
        });
        let payload = json!({
            "format": "luminovia.course",
            "version": 1,
            "organisation_name": "Fictional destination",
            "course": template["course"],
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "online",
                "venue": "Private local value",
                "teaching_language": "de",
                "exam_required": false,
                "sessions": [session],
                "delivery": { "defaults": { "mode": "online", "meeting_platform": "meet" }, "overrides_enabled": false },
            },
            "materials": [{ "version_id": version, "sha256": hash, "audience": "staff", "category": "material" }],
        });

        let request = random_uuid();
        assert_rejects_match(
            save_import(&db, &lecturer, &request, Some(&company), &payload, false).await,
            "42501",
        );
        let mut bad_sha_payload = payload.clone();
        bad_sha_payload["materials"][0]["sha256"] = json!("b".repeat(64));
        assert_rejects_match(
            save_import(&db, &admin, &request, Some(&company), &bad_sha_payload, false).await,
            "42501",
        );
        assert_eq!(
            db.sql("select count(*) from public.course_templates where title='Portable SQL fixture'")
                .await?,
            "0"
        );

        let result = save_import(&db, &admin, &request, Some(&company), &payload, false).await?;
        assert_eq!(
            save_import(&db, &admin, &request, Some(&company), &payload, false).await?,
            result
        );
        assert_rejects_match(
            save_import(&db, &admin, &request, Some(&destination), &payload, false).await,
            "PT409",
        );
        assert_eq!(result.get("job_id"), Some(&Value::Null));
        assert_eq!(result["published"], false);

        let course_run_id = result["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing course_run_id"))?;
        let template_id = result["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing template_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id={}",
                q(course_run_id)
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select owner_organisation_id from public.course_templates where id={}",
                q(template_id)
            ))
            .await?,
            company
        );

        assert_rejects_match(
            export_run(&db, &lecturer, course_run_id, true, true).await,
            "42501",
        );

        let manifest = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!("p_run_id => {}", q(course_run_id)),
            "GET",
        )
        .await?;
        assert_eq!(manifest["course"]["title"], template["course"]["title"]);
        assert!(manifest["course"].get("planning_budget").is_none());
        assert_eq!(manifest["materials"], json!([]));

        let exported = export_run(&db, &admin, course_run_id, true, true).await?;
        assert_eq!(exported["organisation_name"], "Fictional source");
        assert_eq!(exported["course"], template["course"]);
        assert!(exported["run"].get("venue").is_none());
        assert_eq!(exported["run"]["exam_required"], false);
        assert_eq!(exported["run"]["teaching_language"], "de");
        assert_eq!(
            exported["run"]["delivery"]["defaults"]["meeting_platform"],
            "meet"
        );
        let exported_start = exported["run"]["sessions"][0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing exported starts_at"))?;
        let session_start = session["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing session starts_at"))?;
        assert_eq!(
            to_utc_iso_millis(exported_start)?,
            to_utc_iso_millis(session_start)?
        );

        let exported_materials: Vec<Value> = exported["materials"]
            .as_array()
            .ok_or_else(|| QaError::new("exported materials must be array"))?
            .iter()
            .map(|m| {
                json!({
                    "name": m["name"],
                    "sha256": m["sha256"],
                    "size_bytes": m["size_bytes"],
                    "audience": m["audience"],
                    "category": m["category"],
                })
            })
            .collect();
        assert_eq!(
            exported_materials,
            vec![json!({
                "name": "Material.pdf",
                "sha256": hash,
                "size_bytes": 10,
                "audience": "staff",
                "category": "material",
            })]
        );

        let basic = export_run(&db, &admin, course_run_id, false, false).await?;
        assert!(basic["course"].get("planning_budget").is_none());
        assert_eq!(basic["materials"], json!([]));
        assert_eq!(basic.get("offer"), Some(&Value::Null));

        let only_template = save_import(&db, &admin, &random_uuid(), None, &template, false).await?;
        assert_eq!(only_template.get("course_run_id"), Some(&Value::Null));
        let only_template_id = only_template["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing only_template.template_id"))?;
        let template_export = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!(
                "p_template_id => {}, p_include_budget => true",
                q(only_template_id)
            ),
            "GET",
        )
        .await?;
        assert_eq!(template_export.get("run"), Some(&Value::Null));
        assert_eq!(template_export.get("offer"), Some(&Value::Null));
        assert_eq!(template_export["course"], template["course"]);

        let template_copy = save_import(
            &db,
            &admin,
            &random_uuid(),
            Some(&destination),
            &template_export,
            false,
        )
        .await?;
        assert_ne!(template_copy["template_id"], only_template["template_id"]);
        let template_copy_id = template_copy["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing template_copy.template_id"))?;
        let template_copy_export = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!(
                "p_template_id => {}, p_include_budget => true",
                q(template_copy_id)
            ),
            "GET",
        )
        .await?;
        assert_eq!(template_copy.get("course_run_id"), Some(&Value::Null));
        assert_eq!(template_copy_export["course"], template_export["course"]);

        let run_copy = save_import(
            &db,
            &admin,
            &random_uuid(),
            Some(&destination),
            &basic,
            false,
        )
        .await?;
        let run_copy_id = run_copy["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing run_copy.course_run_id"))?;
        let run_copy_export = export_run(&db, &admin, run_copy_id, false, false).await?;
        assert_ne!(run_copy["course_run_id"], result["course_run_id"]);
        assert_eq!(run_copy_export["run"], basic["run"]);

        let mut invalid_topic = template.clone();
        invalid_topic["course"]["topics"][0]["label_en"] = json!("Unknown label");
        assert_rejects_match(
            save_import(&db, &admin, &random_uuid(), Some(&company), &invalid_topic, false).await,
            "22023",
        );

        let offer = json!({
            "format": "luminovia.course",
            "version": 1,
            "organisation_name": "Fictional destination",
            "course": { "title": template["course"]["title"], "description": template["course"]["description"] },
            "run": { "time_zone": "Europe/Berlin", "delivery_type": "onsite", "venue": "Fictional training centre", "sessions": [session] },
            "offer": {
                "linked_course": false,
                "title": "Standalone SQL fixture",
                "audience": "marketplace",
                "terms": "Fictional assignment terms",
                "pricing": { "basis": "net", "amount": 200, "total_amount": 200, "currency": "EUR", "rate_unit": "fixed_total" },
            },
            "materials": [{ "version_id": job_version, "sha256": hash, "audience": "job_before", "category": "material" }],
        });
        let mut bad_offer = offer.clone();
        bad_offer["course"] = template["course"].clone();
        assert_rejects_match(
            save_import(&db, &admin, &random_uuid(), Some(&company), &bad_offer, false).await,
            "Standalone offers cannot contain course-specific settings",
        );
        assert_rejects_match(
            save_import(&db, &admin, &random_uuid(), Some(&company), &offer, false).await,
            "42501",
        );

        let job = save_import(&db, &admin, &job_request, Some(&company), &offer, false).await?;
        assert_eq!(
            save_import(&db, &admin, &job_request, Some(&company), &offer, false).await?,
            job
        );
        assert_eq!(job.get("course_run_id"), Some(&Value::Null));
        assert_eq!(job.get("template_id"), Some(&Value::Null));
        let job_id = job["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing job.job_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select job_id from public.documents where id={} and scope='job_before'",
                q(&job_doc)
            ))
            .await?,
            job_id
        );
        let exported_job = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!("null,null,{},false,true", q(job_id)),
            "POST",
        )
        .await?;
        assert_eq!(exported_job["offer"]["linked_course"], false);
        assert_eq!(exported_job["run"]["venue"], offer["run"]["venue"]);
        assert_eq!(
            exported_job["materials"],
            json!([{
                "id": job_doc,
                "version_id": job_version,
                "name": "Outline.pdf",
                "sha256": hash,
                "size_bytes": 10,
                "audience": "job_before",
                "category": "material",
            }])
        );

        // The repeated filename, checksum and audience reuse v1 only for the
        // first upload. The second version's key binds its original position 3,
        // not its duplicate count or its position after row-lock sorting.
        let duplicate_request = random_uuid();
        let portable_name = "U\u{0308}bersicht.pdf";
        let mut sorted_versions = [random_uuid(), random_uuid()];
        sorted_versions.sort();
        let [duplicate_version, first_version] = sorted_versions;

        struct DuplicateFile {
            document: String,
            version: String,
            name: &'static str,
            audience: &'static str,
            position: Option<usize>,
        }
        let duplicate_files = [
            DuplicateFile {
                document: random_uuid(),
                version: first_version,
                name: portable_name,
                audience: "job_before",
                position: None,
            },
            DuplicateFile {
                document: random_uuid(),
                version: random_uuid(),
                name: "Wrap-up.pdf",
                audience: "job_after",
                position: None,
            },
            DuplicateFile {
                document: random_uuid(),
                version: duplicate_version,
                name: portable_name,
                audience: "job_before",
                position: Some(3),
            },
        ];

        for item in &duplicate_files {
            let stored_name: String = item.name.nfc().collect();
            let stored_name = stored_name.trim().to_owned();
            let mut key_fields = vec![
                if item.position.is_some() {
                    "course-json-material-v2".to_owned()
                } else {
                    "course-json-material-v1".to_owned()
                },
                duplicate_request.clone(),
                item.audience.to_owned(),
                stored_name.clone(),
                "application/pdf".to_owned(),
                hash.clone(),
            ];
            if let Some(pos) = item.position {
                key_fields.push(pos.to_string());
            }
            let digest = Sha256::digest(key_fields.join("\0").as_bytes());
            let mut bytes: [u8; 16] = digest[..16]
                .try_into()
                .map_err(|_| QaError::new("digest slice"))?;
            bytes[6] = (bytes[6] & 15) | 128;
            bytes[8] = (bytes[8] & 63) | 128;
            let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();

            db.sql(&format!(
                "\n      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n        values ({},{},{},'personal','material',{},'application/pdf',10,'clean',{});\n      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n        values ({},{},{},{},1,{},{},'application/pdf',10,'clean',{});\n      update public.documents set current_version_id={} where id={};\n    ",
                q(&item.document),
                q(&admin),
                q(&admin),
                q(&stored_name),
                q(&key),
                q(&item.version),
                q(&item.document),
                q(&admin),
                q(&key),
                q(&format!("fixture/{}", item.version)),
                q(&stored_name),
                q(&hash),
                q(&item.version),
                q(&item.document),
            ))
            .await?;
        }

        let materials: Vec<Value> = duplicate_files
            .iter()
            .map(|item| {
                json!({
                    "version_id": item.version,
                    "sha256": hash,
                    "audience": item.audience,
                    "category": "material",
                })
            })
            .collect();

        let mut reordered_offer = offer.clone();
        reordered_offer["materials"] = json!([materials[0], materials[2], materials[1]]);
        assert_rejects_match(
            save_import(
                &db,
                &admin,
                &duplicate_request,
                Some(&company),
                &reordered_offer,
                false,
            )
            .await,
            "42501",
        );

        let doc_in_list = duplicate_files
            .iter()
            .map(|f| q(&f.document))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.documents where scope='personal' and id in ({doc_in_list})"
            ))
            .await?,
            "3"
        );

        let mut duplicate_offer = offer.clone();
        duplicate_offer["materials"] = json!(materials);
        let saved_duplicate = save_import(
            &db,
            &admin,
            &duplicate_request,
            Some(&company),
            &duplicate_offer,
            false,
        )
        .await?;
        assert_eq!(
            save_import(
                &db,
                &admin,
                &duplicate_request,
                Some(&company),
                &duplicate_offer,
                false,
            )
            .await?,
            saved_duplicate
        );

        let saved_dup_job_id = saved_duplicate["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing saved_duplicate.job_id"))?;
        let exported_duplicate = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!("null,null,{},false,true", q(saved_dup_job_id)),
            "POST",
        )
        .await?;
        let exported_dup_materials = exported_duplicate["materials"]
            .as_array()
            .ok_or_else(|| QaError::new("exported_duplicate.materials must be array"))?;
        let mut actual_version_ids: Vec<&str> = exported_dup_materials
            .iter()
            .filter_map(|m| m["version_id"].as_str())
            .collect();
        actual_version_ids.sort();
        let mut expected_version_ids: Vec<&str> = materials
            .iter()
            .filter_map(|m| m["version_id"].as_str())
            .collect();
        expected_version_ids.sort();
        assert_eq!(actual_version_ids, expected_version_ids);

        let nfc_name: String = portable_name.nfc().collect();
        let nfc_count = exported_dup_materials
            .iter()
            .filter(|m| {
                m["name"].as_str() == Some(nfc_name.as_str())
                    && m["audience"].as_str() == Some("job_before")
            })
            .count();
        assert_eq!(nfc_count, 2);

        Ok(())
    })
    .await
    .expect("db_course_json_import failed");
}

async fn export_with_options(
    db: &TestDatabase,
    who: &str,
    named_target: &str,
    budget: bool,
    materials: bool,
    assignee: bool,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_json_export",
        &format!(
            "{named_target}, p_include_budget => {budget}, \
             p_include_materials => {materials}, p_include_assignee => {assignee}"
        ),
        "POST",
    )
    .await
}

async fn sql_utc_offset(db: &TestDatabase, interval: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select to_char((now() + interval {}) at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
        q(interval),
    ))
    .await
}

async fn actor_id_list(db: &TestDatabase, who: &str, table: &str) -> Result<Vec<String>, QaError> {
    let value = db
        .actor_json(
            who,
            &format!("select coalesce(jsonb_agg(id order by id), '[]'::jsonb) from {table}"),
        )
        .await?;
    value
        .as_array()
        .ok_or_else(|| QaError::new(format!("expected JSON array from {table}, got {value}")))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new(format!("expected UUID string in {table}: {item}")))
        })
        .collect()
}

fn str_field<'a>(val: &'a Value, key: &str) -> Result<&'a str, QaError> {
    val.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new(format!("missing string field '{key}' in {val}")))
}

fn assert_json_number_eq(actual: &Value, expected: f64, label: &str) {
    let num = actual
        .as_f64()
        .unwrap_or_else(|| panic!("expected numeric JSON for {label}, got {actual}"));
    assert!(
        (num - expected).abs() < 1e-6,
        "numeric mismatch for {label}: got {num}, expected {expected}"
    );
}

fn contains_object_key(value: &Value, keys: &[&str]) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(key, child)| keys.contains(&key.as_str()) || contains_object_key(child, keys)),
        Value::Array(items) => items.iter().any(|item| contains_object_key(item, keys)),
        _ => false,
    }
}

fn assert_workspace_sanitized(workspace: &Value, forbidden_substrings: &[&str]) {
    let restricted_keys = ["planning_budget", "internal_customer_price", "pricing"];
    assert!(
        !contains_object_key(workspace, &restricted_keys),
        "workspace leaked restricted pricing/budget key: {workspace}"
    );
    let serialized = workspace.to_string();
    for needle in forbidden_substrings {
        assert!(
            !serialized.contains(needle),
            "workspace leaked forbidden value '{needle}': {workspace}"
        );
    }
}

#[tokio::test]
async fn db_course_json_export_isolation() {
    if !qa::require_portal_test_mode("db_course_json_export_isolation") {
        return;
    }

    with_default_test_database("course_json_export_isolation", |db| async move {
        let admin = random_uuid();
        let management = random_uuid();
        let company_a = random_uuid();
        let company_b = random_uuid();
        let client_a = random_uuid();
        let client_b = random_uuid();
        let lecturer_1 = random_uuid();
        let lecturer_2 = random_uuid();
        let lecturer_1_name = "Fictional Lecturer One";
        let lecturer_2_name = "Fictional Lecturer Two";

        let accounts = [
            (&admin, "admin"),
            (&management, "management"),
            (&client_a, "client"),
            (&client_b, "client"),
            (&lecturer_1, "lecturer"),
            (&lecturer_2, "lecturer"),
        ];
        let users_values = accounts
            .iter()
            .map(|(id, _)| {
                format!(
                    "({}, {}, now())",
                    q(id),
                    q(&format!("{id}@example.invalid"))
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = accounts
            .iter()
            .map(|(id, role)| format!("({}, {})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {users_values};
             insert into public.user_roles(user_id,role) values {roles_values};
             update public.profiles set display_name = {l1_name} where id = {l1};
             update public.profiles set display_name = {l2_name} where id = {l2};
             insert into public.organisations(id,name,archived_at) values
               ({comp_a},'Isolation Company A',null),
               ({comp_b},'Isolation Company B',null);
             insert into public.client_organisation_memberships(user_id,organisation_id) values
               ({cl_a},{comp_a}),
               ({cl_b},{comp_b});",
            l1_name = q(lecturer_1_name),
            l1 = q(&lecturer_1),
            l2_name = q(lecturer_2_name),
            l2 = q(&lecturer_2),
            comp_a = q(&company_a),
            comp_b = q(&company_b),
            cl_a = q(&client_a),
            cl_b = q(&client_b),
        ))
        .await?;

        assert_eq!(
            db.sql("select edition from private.installation_identity")
                .await?,
            "internal"
        );
        takeover_lecturer_fixtures(&db, &[&lecturer_1, &lecturer_2], true).await?;
        for company in [&company_a, &company_b] {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(company),
                    q(&random_uuid()),
                ),
            )
            .await?;
        }

        // Keep Course A within the default 168h assignment_customer_policy lead window
        // so RLS allows the assigned lecturer to read their own course_runs row.
        let claim_deadline = sql_utc_offset(&db, "1 day").await?;
        let start_a = sql_utc_offset(&db, "2 days").await?;
        let end_a = sql_utc_offset(&db, "2 days 2 hours").await?;
        let start_b = sql_utc_offset(&db, "3 days").await?;
        let end_b = sql_utc_offset(&db, "3 days 2 hours").await?;
        let start_c = sql_utc_offset(&db, "4 days").await?;
        let end_c = sql_utc_offset(&db, "4 days 2 hours").await?;

        // Management (courses.manage + jobs.manage, without finance.gross.read) imports
        // linked net offers so both admin and management can export job_a and job_b.
        let course_a_payload = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": {
                "title": "Isolation Course A",
                "description": "Company A training course",
                "syllabus": "Module A",
                "prerequisites": "None",
                "exam_required": false,
                "planning_budget": { "amount": 425.5, "currency": "EUR", "rate_unit": "per_day" },
            },
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "online",
                "teaching_language": "en",
                "exam_required": false,
                "sessions": [{ "starts_at": start_a, "ends_at": end_a }],
            },
            "offer": {
                "linked_course": true,
                "audience": "marketplace",
                "terms": "Fictional assignment A terms.",
                "requires_contract": false,
                "claim_deadline": claim_deadline,
                "pricing": {
                    "basis": "net",
                    "amount": 125,
                    "total_amount": 250,
                    "currency": "EUR",
                    "rate_unit": "per_hour",
                },
                "assignee": { "display_name": lecturer_1_name },
            },
        });
        let course_b_payload = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": {
                "title": "Isolation Course B",
                "description": "Company B training course",
                "syllabus": "Module B",
                "prerequisites": "None",
                "exam_required": false,
                "planning_budget": { "amount": 675.25, "currency": "EUR", "rate_unit": "per_day" },
            },
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "online",
                "teaching_language": "en",
                "exam_required": false,
                "sessions": [{ "starts_at": start_b, "ends_at": end_b }],
            },
            "offer": {
                "linked_course": true,
                "audience": "marketplace",
                "terms": "Fictional assignment B terms.",
                "requires_contract": false,
                "claim_deadline": claim_deadline,
                "pricing": {
                    "basis": "net",
                    "amount": 150,
                    "total_amount": 300,
                    "currency": "EUR",
                    "rate_unit": "per_hour",
                },
                "assignee": { "display_name": lecturer_2_name },
            },
        });
        let draft_c_payload = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": {
                "title": "Isolation Draft C",
                "description": "Company B unpublished draft course",
                "syllabus": "Module C",
                "prerequisites": "None",
                "exam_required": false,
                "planning_budget": { "amount": 310.0, "currency": "EUR", "rate_unit": "per_day" },
            },
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "online",
                "teaching_language": "de",
                "exam_required": false,
                "sessions": [{ "starts_at": start_c, "ends_at": end_c }],
            },
        });

        let course_a = save_import(
            &db,
            &management,
            &random_uuid(),
            Some(&company_a),
            &course_a_payload,
            true,
        )
        .await?;
        let course_b = save_import(
            &db,
            &management,
            &random_uuid(),
            Some(&company_b),
            &course_b_payload,
            true,
        )
        .await?;
        let draft_c = save_import(
            &db,
            &admin,
            &random_uuid(),
            Some(&company_b),
            &draft_c_payload,
            false,
        )
        .await?;

        let run_a_id = str_field(&course_a, "course_run_id")?;
        let template_a_id = str_field(&course_a, "template_id")?;
        let job_a_id = str_field(&course_a, "job_id")?;
        let run_b_id = str_field(&course_b, "course_run_id")?;
        let template_b_id = str_field(&course_b, "template_id")?;
        let job_b_id = str_field(&course_b, "job_id")?;
        let run_c_id = str_field(&draft_c, "course_run_id")?;
        let template_c_id = str_field(&draft_c, "template_id")?;
        assert_eq!(draft_c.get("job_id"), Some(&Value::Null));
        assert_eq!(draft_c["published"], false);

        db.sql(&format!(
            "update public.course_runs set published = true where id in ({}, {})",
            q(run_a_id),
            q(run_b_id),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id = {}",
                q(run_c_id),
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id = {}",
                q(job_a_id),
            ))
            .await?,
            "filled"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id = {}",
                q(job_b_id),
            ))
            .await?,
            "filled"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims \
                 where (job_id = {} and lecturer_id = {} and status = 'confirmed') \
                    or (job_id = {} and lecturer_id = {} and status = 'confirmed')",
                q(job_a_id),
                q(&lecturer_1),
                q(job_b_id),
                q(&lecturer_2),
            ))
            .await?,
            "2"
        );

        // 1. Admin & management can export Course A, Course B, Draft C (run + template),
        //    Job A, and Job B, including budget, pricing, and assignee when requested.
        for actor in [&admin, &management] {
            let exported_a = export_with_options(
                &db,
                actor,
                &format!("p_run_id => {}", q(run_a_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_eq!(exported_a["organisation_name"], "Isolation Company A");
            assert_eq!(exported_a["course"]["title"], "Isolation Course A");
            assert_json_number_eq(
                &exported_a["course"]["planning_budget"]["amount"],
                425.5,
                "course A planning_budget.amount",
            );
            assert_eq!(exported_a["course"]["planning_budget"]["currency"], "EUR");
            assert_eq!(
                exported_a["course"]["planning_budget"]["rate_unit"],
                "per_day"
            );

            let exported_b = export_with_options(
                &db,
                actor,
                &format!("p_run_id => {}", q(run_b_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_eq!(exported_b["organisation_name"], "Isolation Company B");
            assert_eq!(exported_b["course"]["title"], "Isolation Course B");
            assert_json_number_eq(
                &exported_b["course"]["planning_budget"]["amount"],
                675.25,
                "course B planning_budget.amount",
            );

            let exported_c = export_with_options(
                &db,
                actor,
                &format!("p_run_id => {}", q(run_c_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_eq!(exported_c["organisation_name"], "Isolation Company B");
            assert_eq!(exported_c["course"]["title"], "Isolation Draft C");
            assert_json_number_eq(
                &exported_c["course"]["planning_budget"]["amount"],
                310.0,
                "draft C planning_budget.amount",
            );

            let exported_tpl_c = export_with_options(
                &db,
                actor,
                &format!("p_template_id => {}", q(template_c_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_eq!(exported_tpl_c.get("run"), Some(&Value::Null));
            assert_eq!(exported_tpl_c.get("offer"), Some(&Value::Null));
            assert_eq!(exported_tpl_c["course"]["title"], "Isolation Draft C");

            let exported_job_a = export_with_options(
                &db,
                actor,
                &format!("p_job_id => {}", q(job_a_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_json_number_eq(
                &exported_job_a["course"]["planning_budget"]["amount"],
                425.5,
                "job A planning_budget.amount",
            );
            assert_eq!(exported_job_a["offer"]["linked_course"], true);
            assert_eq!(exported_job_a["offer"]["pricing"]["basis"], "net");
            assert_json_number_eq(
                &exported_job_a["offer"]["pricing"]["amount"],
                125.0,
                "job A pricing.amount",
            );
            assert_json_number_eq(
                &exported_job_a["offer"]["pricing"]["total_amount"],
                250.0,
                "job A pricing.total_amount",
            );
            assert_eq!(exported_job_a["offer"]["pricing"]["currency"], "EUR");
            assert_eq!(exported_job_a["offer"]["pricing"]["rate_unit"], "per_hour");
            assert_eq!(
                exported_job_a["offer"]["assignee"],
                json!({ "display_name": lecturer_1_name })
            );

            let exported_job_b = export_with_options(
                &db,
                actor,
                &format!("p_job_id => {}", q(job_b_id)),
                true,
                false,
                true,
            )
            .await?;
            assert_json_number_eq(
                &exported_job_b["course"]["planning_budget"]["amount"],
                675.25,
                "job B planning_budget.amount",
            );
            assert_eq!(exported_job_b["offer"]["linked_course"], true);
            assert_eq!(exported_job_b["offer"]["pricing"]["basis"], "net");
            assert_json_number_eq(
                &exported_job_b["offer"]["pricing"]["amount"],
                150.0,
                "job B pricing.amount",
            );
            assert_json_number_eq(
                &exported_job_b["offer"]["pricing"]["total_amount"],
                300.0,
                "job B pricing.total_amount",
            );
            assert_eq!(
                exported_job_b["offer"]["assignee"],
                json!({ "display_name": lecturer_2_name })
            );
        }

        let redacted_job_a = export_with_options(
            &db,
            &admin,
            &format!("p_job_id => {}", q(job_a_id)),
            false,
            false,
            false,
        )
        .await?;
        assert!(redacted_job_a["course"].get("planning_budget").is_none());
        assert!(redacted_job_a["offer"].get("assignee").is_none());

        // 2. Company A (client_a) and Lecturer 1 cannot invoke course_json_export at all.
        let restricted_targets = [
            format!("p_run_id => {}", q(run_a_id)),
            format!("p_run_id => {}", q(run_b_id)),
            format!("p_run_id => {}", q(run_c_id)),
            format!("p_template_id => {}", q(template_a_id)),
            format!("p_template_id => {}", q(template_b_id)),
            format!("p_template_id => {}", q(template_c_id)),
            format!("p_job_id => {}", q(job_a_id)),
            format!("p_job_id => {}", q(job_b_id)),
        ];
        for actor in [&client_a, &lecturer_1] {
            for target in &restricted_targets {
                assert_rejects_match(
                    export_with_options(&db, actor, target, true, true, true).await,
                    "42501",
                );
            }
        }

        // 3. Company A (client_a) RLS and workspace isolation.
        assert_eq!(
            actor_id_list(&db, &client_a, "public.course_runs").await?,
            vec![run_a_id.to_owned()]
        );
        assert_eq!(
            actor_id_list(&db, &client_a, "public.course_templates").await?,
            vec![template_a_id.to_owned()]
        );
        assert_eq!(
            actor_id_list(&db, &client_a, "public.job_claims").await?,
            Vec::<String>::new()
        );
        assert_eq!(
            actor_id_list(&db, &client_a, "public.jobs").await?,
            Vec::<String>::new()
        );
        let client_a_ws = rpc(
            &db,
            &client_a,
            "course_workspace",
            &format!("{},'browser_compact'", q(run_a_id)),
            "GET",
        )
        .await?;
        assert_eq!(client_a_ws["id"], run_a_id);
        assert_eq!(client_a_ws["title"], "Isolation Course A");
        assert_workspace_sanitized(
            &client_a_ws,
            &[lecturer_2.as_str(), lecturer_2_name, "425.5", "675.25"],
        );
        for foreign_run in [run_b_id, run_c_id] {
            assert_rejects_match(
                rpc(
                    &db,
                    &client_a,
                    "course_workspace",
                    &format!("{},'browser_compact'", q(foreign_run)),
                    "GET",
                )
                .await,
                "42501",
            );
        }

        // 4. Symmetric Company B (client_b) isolation against Company A.
        assert_rejects_match(
            export_with_options(
                &db,
                &client_b,
                &format!("p_run_id => {}", q(run_a_id)),
                true,
                true,
                true,
            )
            .await,
            "42501",
        );
        let mut expected_b_runs = vec![run_b_id.to_owned(), run_c_id.to_owned()];
        expected_b_runs.sort();
        assert_eq!(
            actor_id_list(&db, &client_b, "public.course_runs").await?,
            expected_b_runs
        );
        let mut expected_b_templates = vec![template_b_id.to_owned(), template_c_id.to_owned()];
        expected_b_templates.sort();
        assert_eq!(
            actor_id_list(&db, &client_b, "public.course_templates").await?,
            expected_b_templates
        );
        assert_eq!(
            actor_id_list(&db, &client_b, "public.job_claims").await?,
            Vec::<String>::new()
        );
        assert_eq!(
            actor_id_list(&db, &client_b, "public.jobs").await?,
            Vec::<String>::new()
        );
        assert_rejects_match(
            rpc(
                &db,
                &client_b,
                "course_workspace",
                &format!("{},'browser_compact'", q(run_a_id)),
                "GET",
            )
            .await,
            "42501",
        );

        // 5. Lecturer 1 RLS and workspace isolation.
        assert_eq!(
            actor_id_list(&db, &lecturer_1, "public.course_runs").await?,
            vec![run_a_id.to_owned()]
        );
        assert_eq!(
            actor_id_list(&db, &lecturer_1, "public.course_templates").await?,
            vec![template_a_id.to_owned()]
        );
        assert_eq!(
            actor_id_list(&db, &lecturer_1, "public.jobs").await?,
            vec![job_a_id.to_owned()]
        );
        let lecturer_claims = db
            .actor_json(
                &lecturer_1,
                "select coalesce(jsonb_agg(jsonb_build_object(\
                 'job_id', job_id, 'lecturer_id', lecturer_id) order by id), '[]'::jsonb) \
                 from public.job_claims",
            )
            .await?;
        assert_eq!(
            lecturer_claims,
            json!([{ "job_id": job_a_id, "lecturer_id": lecturer_1 }])
        );
        for foreign_run in [run_b_id, run_c_id] {
            assert_rejects_match(
                rpc(
                    &db,
                    &lecturer_1,
                    "course_workspace",
                    &format!("{},'browser_compact'", q(foreign_run)),
                    "GET",
                )
                .await,
                "42501",
            );
        }
        let lecturer_ws = rpc(
            &db,
            &lecturer_1,
            "course_workspace",
            &format!("{},'browser_compact'", q(run_a_id)),
            "GET",
        )
        .await?;
        assert_eq!(lecturer_ws["id"], run_a_id);
        assert_eq!(lecturer_ws["title"], "Isolation Course A");
        assert_workspace_sanitized(
            &lecturer_ws,
            &[lecturer_2.as_str(), lecturer_2_name, "425.5", "675.25"],
        );

        Ok(())
    })
    .await
    .expect("db_course_json_export_isolation failed");
}
