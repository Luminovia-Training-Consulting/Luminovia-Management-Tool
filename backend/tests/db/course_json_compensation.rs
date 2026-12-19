//! Ported from `scripts/course-json-compensation-db-tests.mjs`.
//! Verifies lossless configured offer compensation across distinct native job sessions.

use std::str::FromStr;

use jiff::Timestamp;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, repo_root};

fn json_eq_js(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if let (Some(ia), Some(ib)) = (na.as_i128(), nb.as_i128()) {
                return ia == ib;
            }
            if let (Some(fa), Some(fb)) = (na.as_f64(), nb.as_f64()) {
                return fa == fb;
            }
            false
        }
        (Value::Array(aa), Value::Array(bb)) => {
            aa.len() == bb.len() && aa.iter().zip(bb).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(ma), Value::Object(mb)) => {
            ma.len() == mb.len()
                && ma
                    .iter()
                    .all(|(k, va)| mb.get(k).is_some_and(|vb| json_eq_js(va, vb)))
        }
        _ => false,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq_js(actual, expected),
        "JSON mismatch:\n  actual:   {actual}\n  expected: {expected}"
    );
}

fn normalize_interval_array(arr: &mut Value) {
    if let Some(items) = arr.as_array_mut() {
        for entry in items {
            if let Some(obj) = entry.as_object_mut() {
                for key in ["starts_at", "ends_at"] {
                    if let Some(raw) = obj.get(key).and_then(Value::as_str) {
                        let ts = Timestamp::from_str(raw)
                            .unwrap_or_else(|e| panic!("invalid timestamp {raw}: {e}"));
                        obj.insert(key.to_owned(), Value::String(ts.to_string()));
                    }
                }
            }
        }
    }
}

fn canonical(value: &Value) -> Value {
    let mut portable = value.clone();
    if let Some(unpaid) = portable.get_mut("unpaid_breaks") {
        normalize_interval_array(unpaid);
    }
    if let Some(physical) = portable.get_mut("physical_sessions") {
        normalize_interval_array(physical);
    }
    if let Some(components) = portable
        .get_mut("configuration")
        .and_then(|c| c.get_mut("components"))
        .and_then(Value::as_array_mut)
    {
        for component in components {
            if let Some(rates) = component.get_mut("session_rates") {
                normalize_interval_array(rates);
            }
        }
    }
    portable
}

async fn rpc(db: &TestDatabase, who: &str, query: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, "aal2", &format!("select to_jsonb(public.{query})"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn db_course_json_compensation() {
    if !qa::require_portal_test_mode("db_course_json_compensation") {
        return;
    }

    with_default_test_database("course_json_compensation", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let company = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      ({},'finance@example.invalid',now()),({},'management@example.invalid',now());
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management');
    insert into public.organisations(id,name) values({},'Fictional provider');
    insert into private.compensation_policy(singleton,version,regular_percent,senior_percent,updated_by)
      values(true,1,55,65,{}) on conflict (singleton) do nothing;
  ",
            q(&admin),
            q(&manager),
            q(&admin),
            q(&manager),
            q(&company),
            q(&admin),
        ))
        .await?;

        let first = json!({
            "starts_at": "2064-04-04T10:00:00+02:00",
            "ends_at": "2064-04-04T11:00:00+02:00",
        });
        let second = json!({
            "starts_at": "2064-04-05T10:00:00+02:00",
            "ends_at": "2064-04-05T11:00:00+02:00",
        });

        let mut first_break = first.clone();
        first_break["minutes"] = json!(15);

        let mut second_rate = second.clone();
        second_rate["rate"] = json!("31.25");

        let training = json!({
            "configuration": {
                "unit_minutes": 45,
                "components": [
                    {
                        "kind": "on_site",
                        "label": "Fictional site allowance",
                        "basis": "physical_session",
                        "treatment": "pass_through",
                        "customer_rate": "12.00",
                        "reason": "A different rate for the second day.",
                        "session_rates": [second_rate],
                    },
                    {
                        "kind": "preparation",
                        "label": "Fictional preparation",
                        "basis": "teaching_hour",
                        "treatment": "custom",
                        "customer_rate": "10.00",
                        "agreed_rate": "4.00",
                        "reason": "Fictional agreed split.",
                    },
                ],
            },
            "unpaid_breaks": [first_break],
            "physical_sessions": [first.clone(), second.clone()],
        });

        let package_for = || -> Value {
            json!({
                "format": "luminovia.course",
                "version": 1,
                "course": { "title": "Fictional portable compensation" },
                "run": {
                    "delivery_type": "onsite",
                    "time_zone": "Europe/Berlin",
                    "venue": "Fictional training centre",
                    "sessions": [first.clone(), second.clone()],
                },
                "offer": {
                    "linked_course": false,
                    "audience": "marketplace",
                    "terms": "Fictional portable offer terms.",
                    "pricing": {
                        "basis": "gross",
                        "amount": 100,
                        "total_amount": 200,
                        "currency": "EUR",
                        "rate_unit": "per_hour",
                        "platform_percent": 36.5,
                    },
                    "requires_contract": false,
                    "training_components": training.clone(),
                },
            })
        };

        let load = |pack: &Value, who: &str, publish: bool, request: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let company = company.clone();
            let req = request.map(str::to_owned).unwrap_or_else(random_uuid);
            let pack_str = pack.to_string();
            async move {
                rpc(
                    &db,
                    &who,
                    &format!(
                        "import_course_json({},{},{}::jsonb,{publish})",
                        q(&req),
                        q(&company),
                        q(&pack_str),
                    ),
                )
                .await
            }
        };
        let dump = |job: &str, who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    &format!("course_json_export(null,null,{},false,false,false)", q(&job)),
                )
                .await
            }
        };
        let native_plan = |job: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let job = job.to_owned();
            async move {
                rpc(
                    &db,
                    &admin,
                    &format!("training_offer_compensation({},'read')", q(&job)),
                )
                .await
            }
        };

        // Keep the downloadable commercial example executable as its illustrative
        // dates age. All linked session overrides are moved to the same test year.
        let example_path =
            repo_root().join("scripts/examples/course-json/luminovia-auftrag-verguetung-beispiel.json");
        let shipped_raw = std::fs::read_to_string(&example_path)?.replace("2027-", "2064-");
        let shipped: Value = serde_json::from_str(&shipped_raw)?;
        let shipped_result = load(&shipped, &admin, true, None).await?;
        assert_eq!(shipped_result["published"], true);
        let shipped_job_id = shipped_result["job_id"].as_str().expect("shipped job_id");
        let shipped_export = dump(shipped_job_id, &admin).await?;
        assert_eq!(
            shipped_export["offer"]["location"],
            shipped["offer"]["location"]
        );
        assert_json_eq(
            &canonical(&shipped_export["offer"]["training_components"]),
            &canonical(&shipped["offer"]["training_components"]),
        );

        let imported = load(&package_for(), &admin, false, None).await?;
        let imported_job_id = imported["job_id"].as_str().expect("imported job_id");
        let source = native_plan(imported_job_id).await?;
        let source_first_id = source["sessions"][0]["id"]
            .as_str()
            .expect("source_first id")
            .to_owned();
        let source_second_id = source["sessions"][1]["id"]
            .as_str()
            .expect("source_second id")
            .to_owned();
        assert_eq!(
            source["plan"]["unpaid_breaks"],
            json!({ source_first_id.clone(): 15 })
        );
        assert_eq!(
            source["plan"]["configuration"]["components"][0]["session_rates"],
            json!({ source_second_id.clone(): "31.25" })
        );
        assert_eq!(source["preview"]["physical_days"], 2);
        assert_eq!(source["preview"]["paid_teaching_minutes"].as_f64(), Some(105.0));
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(imported_job_id)
            ))
            .await?,
            "draft"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={}",
                q(imported_job_id)
            ))
            .await?,
            "0"
        );

        let portable = dump(imported_job_id, &admin).await?;
        assert_json_eq(
            &canonical(&portable["offer"]["training_components"]),
            &canonical(&training),
        );
        let portable_str = portable.to_string();
        assert!(!portable_str.contains(&source_first_id));
        assert!(!portable_str.contains(&source_second_id));
        assert!(
            portable["offer"]["training_components"]
                .get("accepted")
                .is_none()
        );
        assert!(
            portable["offer"]["training_components"]
                .get("preview")
                .is_none()
        );

        let request = random_uuid();
        let copy = load(&portable, &admin, false, Some(&request)).await?;
        assert_eq!(load(&portable, &admin, false, Some(&request)).await?, copy);
        let copy_job_id = copy["job_id"].as_str().expect("copy job_id");
        assert_ne!(copy_job_id, imported_job_id);
        let target = native_plan(copy_job_id).await?;
        let target_first_id = target["sessions"][0]["id"]
            .as_str()
            .expect("target_first id");
        let target_second_id = target["sessions"][1]["id"]
            .as_str()
            .expect("target_second id");
        assert_ne!(target_first_id, source_first_id);
        assert_ne!(target_second_id, source_second_id);
        assert_eq!(
            target["plan"]["unpaid_breaks"],
            json!({ target_first_id: 15 })
        );
        assert_eq!(
            target["plan"]["configuration"]["components"][0]["session_rates"],
            json!({ target_second_id: "31.25" })
        );
        assert_eq!(
            target["preview"]["customer_total"],
            source["preview"]["customer_total"]
        );
        assert_eq!(
            target["preview"]["lecturer_total"],
            source["preview"]["lecturer_total"]
        );
        assert_json_eq(
            &dump(copy_job_id, &admin).await?["offer"]["training_components"],
            &portable["offer"]["training_components"],
        );

        let published = load(&portable, &admin, true, None).await?;
        let published_job_id = published["job_id"].as_str().expect("published job_id");
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(published_job_id)
            ))
            .await?,
            "published"
        );
        assert_eq!(
            native_plan(published_job_id).await?["preview"]["customer_total"],
            source["preview"]["customer_total"]
        );

        // Course delivery is installed before offer compensation. A mixed course
        // keeps the on-site rate on its exact physical day after another transfer.
        let mut mixed = package_for();
        mixed["offer"]["linked_course"] = json!(true);
        mixed["offer"]["training_components"]["physical_sessions"] = json!([second.clone()]);
        mixed["run"]["delivery_type"] = json!("online");
        let mut second_override = second.clone();
        second_override["config"] = json!({ "mode": "onsite" });
        mixed["run"]["delivery"] = json!({
            "defaults": { "mode": "online" },
            "overrides_enabled": true,
            "overrides": [second_override],
        });
        let mixed_source = load(&mixed, &admin, false, None).await?;
        let mixed_source_id = mixed_source["job_id"]
            .as_str()
            .expect("mixed_source job_id");
        let mixed_file = dump(mixed_source_id, &admin).await?;
        assert_json_eq(
            &canonical(&mixed_file["offer"]["training_components"])["physical_sessions"],
            &canonical(&mixed["offer"]["training_components"])["physical_sessions"],
        );
        let mixed_target = load(&mixed_file, &admin, false, None).await?;
        let mixed_target_id = mixed_target["job_id"]
            .as_str()
            .expect("mixed_target job_id");
        let mixed_native = native_plan(mixed_target_id).await?;
        let physical_flags: Vec<bool> = mixed_native["sessions"]
            .as_array()
            .expect("mixed_native sessions")
            .iter()
            .map(|s| s["physical"].as_bool().expect("physical bool"))
            .collect();
        assert_eq!(physical_flags, vec![false, true]);
        let mixed_second_id = mixed_native["sessions"][1]["id"]
            .as_str()
            .expect("mixed second session id");
        assert_eq!(
            mixed_native["plan"]["configuration"]["components"][0]["session_rates"],
            json!({ mixed_second_id: "31.25" })
        );
        assert_eq!(mixed_native["preview"]["physical_days"], 1);

        // The narrow delegated percentage authority still works for plain offers,
        // but it must never disclose separately configured finance components.
        let mut plain_pack = package_for();
        plain_pack["offer"]
            .as_object_mut()
            .expect("offer object")
            .remove("training_components");
        let operational_draft = load(&plain_pack, &manager, false, None).await?;
        let operational_job_id = operational_draft["job_id"]
            .as_str()
            .expect("operational job_id");
        let operational_before = dump(operational_job_id, &manager).await?;
        assert!(
            operational_before["offer"]
                .get("training_components")
                .is_none()
        );
        let operational_slots = native_plan(operational_job_id).await?;
        let terms_version = operational_slots["terms_version"]
            .as_i64()
            .expect("terms_version");
        let save_comp_payload = json!({
            "configuration": {
                "unit_minutes": 45,
                "components": [training["configuration"]["components"][1].clone()],
            },
            "unpaid_breaks": {},
        });
        rpc(
            &db,
            &admin,
            &format!(
                "training_offer_compensation({},'save',{terms_version},\n    {}::jsonb)",
                q(operational_job_id),
                q(&save_comp_payload.to_string()),
            ),
        )
        .await?;
        let err = dump(operational_job_id, &manager)
            .await
            .expect_err("expected 42501 when manager exports offer with finance components");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let preserved_count = db.sql("select count(*) from public.jobs").await?;
        let err = load(&portable, &manager, false, None)
            .await
            .expect_err("expected 42501 when manager imports offer with finance components");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let mut unmatched = package_for();
        let mut bad_break = first.clone();
        bad_break["ends_at"] = json!("2064-04-04T10:59:00+02:00");
        bad_break["minutes"] = json!(15);
        unmatched["offer"]["training_components"]["unpaid_breaks"] = json!([bad_break]);
        let err = load(&unmatched, &admin, false, None)
            .await
            .expect_err("expected course_json_training_session_unmatched");
        assert!(
            err.matches("course_json_training_session_unmatched"),
            "expected course_json_training_session_unmatched, got {err}"
        );

        let mut dup_breaks = package_for();
        let first_unpaid = training["unpaid_breaks"][0].clone();
        dup_breaks["offer"]["training_components"]["unpaid_breaks"] =
            json!([first_unpaid.clone(), first_unpaid]);
        let err = load(&dup_breaks, &admin, false, None)
            .await
            .expect_err("expected course_json_training_session_unmatched for duplicate breaks");
        assert!(
            err.matches("course_json_training_session_unmatched"),
            "expected course_json_training_session_unmatched, got {err}"
        );

        let mut online = package_for();
        online["run"]["delivery_type"] = json!("online");
        let err = load(&online, &admin, false, None)
            .await
            .expect_err("expected course_json_training_delivery_mismatch");
        assert!(
            err.matches("course_json_training_delivery_mismatch"),
            "expected course_json_training_delivery_mismatch, got {err}"
        );

        let mut net_pack = package_for();
        net_pack["offer"]["pricing"]["basis"] = json!("net");
        net_pack["offer"]["pricing"]
            .as_object_mut()
            .expect("pricing object")
            .remove("platform_percent");
        let err = load(&net_pack, &admin, false, None)
            .await
            .expect_err("expected course_json_training_gross_required");
        assert!(
            err.matches("course_json_training_gross_required"),
            "expected course_json_training_gross_required, got {err}"
        );

        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            preserved_count
        );

        let lifecycle_ver = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id={}",
                q(copy_job_id)
            ))
            .await?;
        let mut edited_second = second.clone();
        edited_second["ends_at"] = json!("2064-04-05T11:15:00+02:00");
        rpc(
            &db,
            &admin,
            &format!(
                "manage_job_offer({},'edit',{lifecycle_ver},{},{}::jsonb)",
                q(copy_job_id),
                q(&random_uuid()),
                q(&json!({ "sessions": [first, edited_second] }).to_string()),
            ),
        )
        .await?;
        let err = dump(copy_job_id, &admin)
            .await
            .expect_err("expected course_json_training_session_unmatched after session edit");
        assert!(
            err.matches("course_json_training_session_unmatched"),
            "expected course_json_training_session_unmatched, got {err}"
        );

        println!(
            "Portable compensation retained exact slot configuration, finance gates and publishing order."
        );
        Ok(())
    })
    .await
    .expect("db_course_json_compensation failed");
}
