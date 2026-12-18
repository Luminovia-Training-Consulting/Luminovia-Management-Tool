//! Real upgrade rehearsal: neutral catalogue labels preserve authored/history data.
//!
//! Ported from `scripts/course-catalogue-preservation-db-tests.mjs`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{migration_names, random_uuid, read_migration_text};

const CATALOGUE_JSON: &str = include_str!("../../../data/course-building-blocks.json");

/// Pure-Rust port of `originalCatalogue()` from `scripts/course-catalogue.mjs`.
fn original_catalogue() -> Result<Value, QaError> {
    let name = migration_names()?
        .into_iter()
        .find(|file| file.starts_with("20261115155208_"))
        .ok_or_else(|| {
            QaError::new(
                "Original catalogue provenance is unavailable. Reading historical labels requires the reviewed migration history.",
            )
        })?;
    let source = read_migration_text(name)?;
    let marker = "declare catalogue jsonb := $";
    let start = source
        .find(marker)
        .ok_or_else(|| QaError::new("Original catalogue payload is missing"))?;
    let after_dollar = &source[start + marker.len() - 1..];
    let tag_end = after_dollar[1..]
        .find('$')
        .ok_or_else(|| QaError::new("Original catalogue payload delimiter missing"))?
        + 2;
    let delim = &after_dollar[..tag_end];
    let body_start = start + marker.len() - 1 + delim.len();
    let close_pat = format!("{delim}::jsonb");
    let body_rel_end = source[body_start..]
        .find(&close_pat)
        .ok_or_else(|| QaError::new("Original catalogue payload end missing"))?;
    let json_str = &source[body_start..body_start + body_rel_end];
    Ok(serde_json::from_str(json_str)?)
}

fn format_rpc_arg(value: &Value) -> Result<String, QaError> {
    match value {
        Value::Null => Ok("null".to_owned()),
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(q(s)),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Array(_) | Value::Object(_) => Ok(q(&serde_json::to_string(value)?)),
    }
}

async fn rpc(
    db: &TestDatabase,
    id: &str,
    name: &str,
    args: &[Value],
    aal: &str,
) -> Result<Value, QaError> {
    let mut rendered = Vec::with_capacity(args.len());
    for arg in args {
        rendered.push(format_rpc_arg(arg)?);
    }
    let result = db
        .actor_with_aal(
            id,
            aal,
            &format!("select public.{name}({})", rendered.join(",")),
        )
        .await?;
    Ok(serde_json::from_str::<Value>(&result).unwrap_or(Value::String(result)))
}

async fn table_snapshot(db: &TestDatabase, table: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select coalesce(jsonb_agg(to_jsonb(t) order by to_jsonb(t)::text),'[]'::jsonb) from {table} t"
    ))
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
async fn db_course_catalogue_preservation() {
    if !qa::require_portal_test_mode("db_course_catalogue_preservation") {
        return;
    }

    let catalogue: Value = serde_json::from_str(CATALOGUE_JSON).expect("catalogue JSON must parse");
    let original = original_catalogue().expect("original catalogue must load");
    let migration = read_migration_text("20261116032005_customer_neutral_course_catalogue.sql")
        .expect("neutral catalogue migration must load");

    with_test_database(
        "course_catalogue_upgrade",
        TestDatabaseOptions::migrations_through("20261115213550"),
        move |db| async move {
            let mut checks = 0_usize;
            let admin = random_uuid();
            let teacher = random_uuid();
            let clients = [random_uuid(), random_uuid()];

            let user_values = [&admin, &teacher, &clients[0], &clients[1]]
                .iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let client_roles = clients
                .iter()
                .map(|id| format!("({},'client')", q(id)))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id, email)\n                   values {user_values};\n    insert into public.user_roles(user_id,role) values({},'admin'),({},'lecturer'),{client_roles};",
                q(&admin),
                q(&teacher),
            ))
            .await?;
            db.apply_password_only_permission_policy().await?;

            // Check 1: Upgrade starts with the original complete canonical catalogue
            assert_eq!(
                db.sql("select count(*) from public.building_blocks").await?,
                "22"
            );
            assert_eq!(
                db.sql("select count(*) from public.building_block_sources")
                    .await?,
                "24"
            );
            assert_eq!(
                db.sql("select provider from public.building_blocks limit 1")
                    .await?,
                original["provider"]
                    .as_str()
                    .ok_or_else(|| QaError::new("missing original.provider"))?
            );
            checks += 1;
            println!("PASS Upgrade starts with the original complete canonical catalogue");

            let blocks = catalogue["blocks"]
                .as_array()
                .ok_or_else(|| QaError::new("catalogue.blocks must be array"))?;
            let mut edited: Vec<String> = blocks
                .iter()
                .take(7)
                .map(|b| {
                    b["default_template_id"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| QaError::new("missing default_template_id"))
                })
                .collect::<Result<Vec<_>, _>>()?;

            db.sql(&format!(
                "update public.course_templates set title='Fictional authored title' where id={};\n    update public.course_templates set description='Fictional authored description' where id={};\n    update public.course_templates set syllabus='Fictional authored syllabus' where id={};\n    update public.course_templates set prerequisites='Fictional authored prerequisites' where id={};\n    update public.course_templates set archived_at=now() where id={};\n    insert into public.audit_events(actor_id,action,resource_id,details) values({},'course.template.saved',{},'{{}}');\n    insert into public.topics(id,label_de,label_en,kind) values('c5500000-0000-4000-a000-000000000001','Fiktives Kursthema','Fictional course topic','topic');\n    insert into public.course_template_topics(template_id,topic_id) values({},'c5500000-0000-4000-a000-000000000001');",
                q(&edited[0]),
                q(&edited[1]),
                q(&edited[2]),
                q(&edited[3]),
                q(&edited[4]),
                q(&admin),
                q(&edited[5]),
                q(&edited[6]),
            ))
            .await?;

            let copy_val = rpc(
                &db,
                &admin,
                "duplicate_course_template",
                &[
                    blocks[8]["default_template_id"].clone(),
                    json!("Fictional authored copy"),
                ],
                "aal1",
            )
            .await?;
            let copy = copy_val
                .as_str()
                .ok_or_else(|| QaError::new("duplicate_course_template must return id"))?
                .to_owned();
            edited.push(copy);

            let edited_in_list = edited.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
            let edited_before = db
                .sql(&format!(
                    "select jsonb_agg(to_jsonb(t) order by id) from public.course_templates t where id in({edited_in_list})"
                ))
                .await?;

            let used_template = blocks
                .iter()
                .find(|b| b["code"].as_str() == Some("LPC3"))
                .ok_or_else(|| QaError::new("missing LPC3 block"))?;
            let pristine = blocks
                .iter()
                .find(|b| b["code"].as_str() == Some("LPC4"))
                .ok_or_else(|| QaError::new("missing LPC4 block"))?;
            let used_template_id = used_template["default_template_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing used_template.default_template_id"))?;
            let pristine_id = pristine["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing pristine.id"))?;
            let pristine_template_id = pristine["default_template_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing pristine.default_template_id"))?;
            let pristine_code = pristine["code"]
                .as_str()
                .ok_or_else(|| QaError::new("missing pristine.code"))?;
            let pristine_title = pristine["title"]
                .as_str()
                .ok_or_else(|| QaError::new("missing pristine.title"))?;
            let pristine_description = pristine["description"]
                .as_str()
                .ok_or_else(|| QaError::new("missing pristine.description"))?;

            let mut offers = Vec::with_capacity(2);
            for (index, client_id) in clients.iter().enumerate() {
                let organisation = random_uuid();
                db.sql(&format!(
                    "insert into public.organisations(id,name) values({},{});\n      insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
                    q(&organisation),
                    q(&format!("Fictional independent customer {}", index + 1)),
                    q(client_id),
                    q(&organisation),
                ))
                .await?;
                let run_val = rpc(
                    &db,
                    &admin,
                    "save_course_run",
                    &[
                        Value::Null,
                        json!({
                            "template_id": used_template_id,
                            "organisation_id": organisation,
                            "time_zone": "Europe/Berlin",
                            "delivery_type": "online",
                            "venue": "Fictional classroom",
                            "published": false,
                            "sessions": [{
                                "starts_at": format!("2044-07-{}T08:00:00Z", 10 + index),
                                "ends_at": format!("2044-07-{}T14:00:00Z", 10 + index),
                            }],
                        }),
                    ],
                    "aal1",
                )
                .await?;
                let run_id = run_val
                    .as_str()
                    .ok_or_else(|| QaError::new("save_course_run must return id"))?
                    .to_owned();
                let preview =
                    rpc(&db, &admin, "course_run_job_defaults", &[json!(run_id)], "aal1").await?;
                assert_eq!(preview["organisation_id"], organisation);
                let offer_val = rpc(
                    &db,
                    &admin,
                    "create_course_run_job",
                    &[
                        json!(run_id),
                        json!({
                            "source_revision": preview["source_revision"],
                            "gross_amount": 100,
                            "gross_total_amount": 100,
                            "currency": "EUR",
                            "rate_unit": "per_day",
                            "terms": "Fictional accepted terms",
                            "requires_contract": false,
                            "status": "published",
                        }),
                        json!(50),
                        json!(random_uuid()),
                    ],
                    "aal1",
                )
                .await?;
                let offer_id = offer_val
                    .as_str()
                    .ok_or_else(|| QaError::new("create_course_run_job must return id"))?
                    .to_owned();
                offers.push(offer_id);
            }

            // Check 2: One reusable template produces independent offers for two freely added customers
            assert_eq!(
                db.sql(&format!(
                    "select count(distinct organisation_id) from public.course_runs where template_id={}",
                    q(used_template_id)
                ))
                .await?,
                "2"
            );
            for (index, client_id) in clients.iter().enumerate() {
                let rows = db
                    .actor_json(
                        client_id,
                        "select coalesce(jsonb_agg(t),'[]'::jsonb) from public.client_requests() t",
                    )
                    .await?;
                let job_ids: Vec<&str> = rows
                    .as_array()
                    .ok_or_else(|| QaError::new("client_requests must be array"))?
                    .iter()
                    .filter_map(|row| row["job_id"].as_str())
                    .collect();
                assert_eq!(job_ids, vec![offers[index].as_str()]);
            }
            checks += 1;
            println!("PASS One reusable template produces independent offers for two freely added customers");

            let quote: i64 = db
                .actor(
                    &teacher,
                    &format!("select terms_version from public.jobs where id={}", q(&offers[0])),
                )
                .await?
                .trim()
                .parse()
                .map_err(|e| QaError::new(format!("parse terms_version: {e}")))?;
            let claimed = rpc(
                &db,
                &teacher,
                "claim_job",
                &[json!(offers[0]), json!(random_uuid()), json!(quote)],
                "aal1",
            )
            .await?;
            assert_eq!(claimed["status"], "confirmed");

            let used_before = db
                .sql(&format!(
                    "select to_jsonb(t) from public.course_templates t where id={}",
                    q(used_template_id)
                ))
                .await?;

            let unchanged_tables = [
                "public.building_block_sources",
                "public.organisations",
                "public.profiles",
                "public.user_roles",
                "public.client_organisation_memberships",
                "public.course_runs",
                "public.course_sessions",
                "public.jobs",
                "public.job_sessions",
                "public.job_claims",
                "public.assignment_sessions",
                "private.claim_revenue_ledger",
                "private.course_run_job_requests",
                "private.client_course_requests",
                "private.job_commission_offers",
            ];
            let mut before = BTreeMap::new();
            for table in unchanged_tables {
                before.insert(table, table_snapshot(&db, table).await?);
            }

            db.sql(migration).await?;

            // Check 3: Upgrade changes pristine labels and keeps all exact source revisions
            assert_eq!(
                db.sql("select count(*) from public.building_blocks where provider='course-catalogue'")
                    .await?,
                "22"
            );
            assert_eq!(
                db.sql(&format!(
                    "select title from public.course_templates where id={}",
                    q(pristine_template_id)
                ))
                .await?,
                format!("{pristine_code} · {pristine_title}")
            );
            assert_eq!(
                db.sql(&format!(
                    "select description from public.course_templates where id={}",
                    q(pristine_template_id)
                ))
                .await?,
                pristine_description
            );
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(t) from public.course_templates t where id={}",
                    q(used_template_id)
                ))
                .await?,
                used_before
            );
            for table in unchanged_tables {
                assert_eq!(
                    table_snapshot(&db, table).await?,
                    before[table],
                    "{table} changed"
                );
            }
            checks += 1;
            println!("PASS Upgrade changes pristine labels and keeps all exact source revisions");

            // Check 4: Every authored edit, archived/audited template and copy survives byte-for-byte
            assert_eq!(
                db.sql(&format!(
                    "select jsonb_agg(to_jsonb(t) order by id) from public.course_templates t where id in({edited_in_list})"
                ))
                .await?,
                edited_before
            );
            checks += 1;
            println!("PASS Every authored edit, archived/audited template and copy survives byte-for-byte");

            // Check 5: Catalogue provenance supports another neutral namespace without customer restrictions
            let new_id = random_uuid();
            db.sql(&format!(
                "insert into public.building_blocks select (jsonb_populate_record(null::public.building_blocks,to_jsonb(b)||jsonb_build_object('id',{},'provider','fictional-curriculum-2','default_template_id',null))).* from public.building_blocks b where b.id={}",
                q(&new_id),
                q(pristine_id),
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.building_blocks where code={}",
                    q(pristine_code)
                ))
                .await?,
                "2"
            );
            assert_rejects_match(
                db.sql(&format!(
                    "update public.building_blocks set provider=' ' where id={}",
                    q(&new_id)
                ))
                .await,
                "23514",
            );
            assert_rejects_match(
                db.sql(&format!(
                    "update public.building_blocks set provider=repeat('a',81) where id={}",
                    q(&new_id)
                ))
                .await,
                "23514",
            );
            checks += 1;
            println!("PASS Catalogue provenance supports another neutral namespace without customer restrictions");

            println!(
                "\n{checks} course catalogue upgrade and independent-customer PostgreSQL checks passed."
            );
            Ok(())
        },
    )
    .await
    .expect("db_course_catalogue_preservation failed");
}
