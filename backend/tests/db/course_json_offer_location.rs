//! Ported from `scripts/course-json-offer-location-db-tests.mjs`.
//! Check portable linked location through the normal SQL offer editors and import APIs.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn json_arg(value: &Value) -> Result<String, QaError> {
    Ok(format!("{}::jsonb", q(&serde_json::to_string(value)?)))
}

async fn rpc(db: &TestDatabase, admin: &str, name: &str, args: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            admin,
            "aal2",
            &format!(
                "set local request.path={};set local request.method='POST';\n      select public.require_portal_access();select to_jsonb(public.{name}({args}));",
                q(&format!("/rpc/{name}")),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn load(
    db: &TestDatabase,
    admin: &str,
    organisation: &str,
    value: &Value,
    publish: bool,
    request: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        admin,
        "import_course_json",
        &format!(
            "{},{},{},{publish}",
            q(request),
            q(organisation),
            json_arg(value)?
        ),
    )
    .await
}

async fn dump(db: &TestDatabase, admin: &str, job: &str) -> Result<Value, QaError> {
    rpc(
        db,
        admin,
        "course_json_export",
        &format!("null,null,{},false,false,false", q(job)),
    )
    .await
}

async fn snapshot(db: &TestDatabase, admin: &str, job: &str) -> Result<Value, QaError> {
    rpc(db, admin, "job_direct_edit_snapshot", &q(job)).await
}

async fn edit(db: &TestDatabase, admin: &str, job: &str, location: &str) -> Result<Value, QaError> {
    let current = snapshot(db, admin, job).await?;
    let version = current["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("snapshot.version must be i64"))?;
    rpc(
        db,
        admin,
        "manage_job_offer",
        &format!(
            "{},'edit',{version},{},{}",
            q(job),
            q(&random_uuid()),
            json_arg(&json!({ "location": location }))?
        ),
    )
    .await
}

async fn venue_state(db: &TestDatabase, job: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select job.location || '|' || run.venue\n    from public.jobs job join public.course_runs run on run.id=job.course_run_id where job.id={}",
        q(job)
    ))
    .await
}

async fn job_and_run_counts(db: &TestDatabase) -> Result<(String, String), QaError> {
    tokio::try_join!(
        db.sql("select count(*) from public.jobs"),
        db.sql("select count(*) from public.course_runs"),
    )
}

fn package_for(day: &str) -> Value {
    json!({
        "format": "luminovia.course",
        "version": 1,
        "course": { "title": "Fictional onsite JSON course" },
        "run": {
            "delivery_type": "onsite",
            "time_zone": "Australia/Brisbane",
            "venue": "Fictional course building",
            "sessions": [
                {
                    "starts_at": format!("2069-01-{day}T08:30:00+10:00"),
                    "ends_at": format!("2069-01-{day}T11:00:00+10:00"),
                },
            ],
        },
        "offer": {
            "linked_course": true,
            "audience": "marketplace",
            "terms": "Fictional original onsite terms",
            "requires_contract": false,
            "pricing": {
                "basis": "gross",
                "amount": 600,
                "total_amount": 600,
                "rate_unit": "fixed_total",
                "currency": "AUD",
                "platform_percent": 36.5,
            },
        },
    })
}

fn assert_key_omitted(parent: &Value, key: &str) {
    assert!(
        parent.as_object().is_some_and(|obj| !obj.contains_key(key)),
        "expected '{key}' to be omitted from {parent}"
    );
}

#[tokio::test]
async fn db_course_json_offer_location() {
    if !qa::require_portal_test_mode("db_course_json_offer_location") {
        return;
    }

    with_default_test_database("course_json_offer_location", |db| async move {
        let admin = random_uuid();
        let organisation = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id) values ({});\n    insert into public.user_roles(user_id,role) values ({},'admin');\n    insert into public.organisations(id,name) values ({},'Fictional JSON venues');",
            q(&admin),
            q(&admin),
            q(&organisation),
        ))
        .await?;

        let legacy = load(
            &db,
            &admin,
            &organisation,
            &package_for("03"),
            false,
            &random_uuid(),
        )
        .await?;
        let legacy_job_id = legacy["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("legacy.job_id must be string"))?
            .to_owned();
        let legacy_course_run_id = legacy["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("legacy.course_run_id must be string"))?
            .to_owned();
        assert_eq!(
            venue_state(&db, &legacy_job_id).await?,
            "Fictional course building|Fictional course building"
        );
        edit(
            &db,
            &admin,
            &legacy_job_id,
            "Fictional assignment entrance, Room 6",
        )
        .await?;
        assert_eq!(
            venue_state(&db, &legacy_job_id).await?,
            "Fictional assignment entrance, Room 6|Fictional course building"
        );
        let manifest = dump(&db, &admin, &legacy_job_id).await?;
        assert_eq!(manifest["run"]["venue"], "Fictional course building");
        assert_eq!(
            manifest["offer"]["location"],
            "Fictional assignment entrance, Room 6"
        );

        let request = random_uuid();
        let published = load(&db, &admin, &organisation, &manifest, true, &request).await?;
        assert_eq!(
            load(&db, &admin, &organisation, &manifest, true, &request).await?,
            published
        );
        let published_job_id = published["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("published.job_id must be string"))?;
        let published_course_run_id = published["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("published.course_run_id must be string"))?;
        assert_eq!(
            venue_state(&db, published_job_id).await?,
            "Fictional assignment entrance, Room 6|Fictional course building"
        );
        assert_eq!(
            snapshot(&db, &admin, published_job_id).await?["fields"]["status"],
            "published"
        );
        assert_eq!(
            dump(&db, &admin, published_job_id).await?["offer"]["location"],
            manifest["offer"]["location"]
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_sessions slot\n    join public.course_sessions course on course.id=slot.course_session_id\n    where slot.job_id={} and course.course_run_id={}\n      and (slot.starts_at,slot.ends_at)=(course.starts_at,course.ends_at)",
                q(published_job_id),
                q(published_course_run_id),
            ))
            .await?,
            "1"
        );

        let mut blank_package = package_for("04");
        blank_package["offer"]["location"] = json!("");
        let blank = load(
            &db,
            &admin,
            &organisation,
            &blank_package,
            false,
            &random_uuid(),
        )
        .await?;
        let blank_job_id = blank["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("blank.job_id must be string"))?;
        assert_eq!(
            venue_state(&db, blank_job_id).await?,
            "|Fictional course building"
        );
        assert_eq!(dump(&db, &admin, blank_job_id).await?["offer"]["location"], "");

        let mut inherited_package = package_for("08");
        inherited_package["offer"]["location"] = inherited_package["run"]["venue"].clone();
        let inherited = load(
            &db,
            &admin,
            &organisation,
            &inherited_package,
            false,
            &random_uuid(),
        )
        .await?;
        let inherited_job_id = inherited["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("inherited.job_id must be string"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events\n    where action='job.lifecycle.edit' and resource_id={}",
                q(inherited_job_id),
            ))
            .await?,
            "0"
        );
        println!(
            "PASS Linked onsite location round trips separately from the course venue, including blank and legacy omission"
        );

        let unsafe_values = [
            "https://example.invalid/fictional-meeting",
            "www.example.invalid/fictional-room",
            "data:text/plain,fictional-entry",
            "Fictional room, Passwort: synthetic-example",
            "Fictional room, PIN 1234",
        ];
        let counts = job_and_run_counts(&db).await?;
        for unsafe_val in unsafe_values {
            let mut invalid = package_for("05");
            invalid["offer"]["location"] = json!(unsafe_val);
            let loc_err = load(&db, &admin, &organisation, &invalid, false, &random_uuid())
                .await
                .expect_err("expected course_json_offer_location_invalid");
            assert!(
                loc_err.matches("course_json_offer_location_invalid"),
                "{loc_err}"
            );

            invalid["offer"]
                .as_object_mut()
                .expect("offer object")
                .remove("location");
            invalid["run"]["venue"] = json!(unsafe_val);
            let venue_err = load(&db, &admin, &organisation, &invalid, false, &random_uuid())
                .await
                .expect_err("expected Invalid course schedule");
            assert!(
                venue_err.matches("Invalid course schedule"),
                "{venue_err}"
            );

            // Historical records remain editable under the ordinary rules, while
            // portable manifests suppress their unsafe free-text location.
            edit(&db, &admin, &legacy_job_id, unsafe_val).await?;
            db.sql(&format!(
                "update public.course_runs set venue={} where id={}",
                q(unsafe_val),
                q(&legacy_course_run_id),
            ))
            .await?;
            let redacted = dump(&db, &admin, &legacy_job_id).await?;
            assert_key_omitted(&redacted["offer"], "location");
            assert_key_omitted(&redacted["run"], "venue");
        }

        let mut wrong_type = package_for("05");
        wrong_type["offer"]["location"] = Value::Null;
        let wrong_type_err = load(
            &db,
            &admin,
            &organisation,
            &wrong_type,
            false,
            &random_uuid(),
        )
        .await
        .expect_err("expected course_json_offer_location_invalid for null location");
        assert!(
            wrong_type_err.matches("course_json_offer_location_invalid"),
            "{wrong_type_err}"
        );

        let mut standalone = package_for("05");
        standalone["offer"]["linked_course"] = json!(false);
        standalone["offer"]["location"] = json!("Fictional standalone place");
        let standalone_err = load(
            &db,
            &admin,
            &organisation,
            &standalone,
            false,
            &random_uuid(),
        )
        .await
        .expect_err("expected course_json_offer_location_invalid for standalone offer");
        assert!(
            standalone_err.matches("course_json_offer_location_invalid"),
            "{standalone_err}"
        );
        standalone["offer"]
            .as_object_mut()
            .expect("offer object")
            .remove("location");

        let mut online = package_for("06");
        online["run"]["delivery_type"] = json!("online");
        online["run"]
            .as_object_mut()
            .expect("run object")
            .remove("venue");
        online["offer"]["location"] = json!("Fictional online place");
        let online_err = load(&db, &admin, &organisation, &online, false, &random_uuid())
            .await
            .expect_err("expected course_json_offer_location_invalid for online offer");
        assert!(
            online_err.matches("course_json_offer_location_invalid"),
            "{online_err}"
        );
        assert_eq!(job_and_run_counts(&db).await?, counts);

        online["offer"]
            .as_object_mut()
            .expect("offer object")
            .remove("location");
        let standalone_job = load(
            &db,
            &admin,
            &organisation,
            &standalone,
            false,
            &random_uuid(),
        )
        .await?;
        let standalone_job_id = standalone_job["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("standalone_job.job_id must be string"))?;
        let exported_standalone = dump(&db, &admin, standalone_job_id).await?;
        assert_eq!(exported_standalone["run"]["venue"], standalone["run"]["venue"]);
        assert_key_omitted(&exported_standalone["offer"], "location");
        edit(
            &db,
            &admin,
            standalone_job_id,
            "Fictional standby room, Meeting ID 1234",
        )
        .await?;
        assert_key_omitted(&dump(&db, &admin, standalone_job_id).await?["run"], "venue");

        let online_job = load(&db, &admin, &organisation, &online, false, &random_uuid()).await?;
        let online_job_id = online_job["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("online_job.job_id must be string"))?;
        edit(
            &db,
            &admin,
            online_job_id,
            "Fictional online location only kept locally",
        )
        .await?;
        assert_key_omitted(&dump(&db, &admin, online_job_id).await?["offer"], "location");
        println!(
            "PASS Portable locations omit legacy credentials and reject unsafe input without partial writes"
        );

        let mut new_run_package = package_for("07");
        let mut offer = new_run_package
            .as_object_mut()
            .and_then(|obj| obj.remove("offer"))
            .ok_or_else(|| QaError::new("package_for missing offer"))?;
        let existing = load(
            &db,
            &admin,
            &organisation,
            &new_run_package,
            false,
            &random_uuid(),
        )
        .await?;
        let existing_course_run_id = existing["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("existing.course_run_id must be string"))?;

        let run_plan = |operation: Value| {
            let db = db.clone();
            let admin = admin.clone();
            async move {
                let body = json!({
                    "format": "luminovia.platform.plan",
                    "version": 1,
                    "operations": [operation],
                });
                rpc(
                    &db,
                    &admin,
                    "platform_json_plan",
                    &format!("{},{},true", json_arg(&body)?, q(&random_uuid())),
                )
                .await
            }
        };

        let read = run_plan(json!({
            "key": "course",
            "kind": "course_run",
            "action": "read",
            "id": existing_course_run_id,
        }))
        .await?;
        offer["location"] = json!("Fictional platform venue");
        let create = run_plan(json!({
            "key": "assignment",
            "kind": "job",
            "action": "create",
            "values": {
                "organisation_id": organisation,
                "run_id": existing_course_run_id,
                "run_revision": read["results"][0]["revision"],
                "offer": offer,
            },
        }))
        .await?;
        let created_job_id = create["results"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("create.results[0].id must be string"))?;
        assert_eq!(
            venue_state(&db, created_job_id).await?,
            "Fictional platform venue|Fictional course building"
        );
        println!(
            "PASS Platform plan creates a linked offer with a separate onsite location on the reviewed existing run"
        );
        Ok(())
    })
    .await
    .expect("db_course_json_offer_location failed");
}
