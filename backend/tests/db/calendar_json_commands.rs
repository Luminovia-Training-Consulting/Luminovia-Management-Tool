//! Ported from `scripts/calendar-json-commands-db-tests.mjs`.
//! Exercise JSON calendar commands on real PostgreSQL with fictional actor data.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    takeover::takeover_lecturer_fixtures,
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn parse_timestamp(raw: &str) -> OffsetDateTime {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .unwrap_or_else(|err| panic!("invalid timestamp {raw:?}: {err}"))
}

fn create_op(values: Value) -> Value {
    json!({ "action": "create", "values": values })
}

fn update_op(id: &str, version: i64, values: Value) -> Value {
    json!({
        "action": "update",
        "id": id,
        "expected_version": version,
        "values": values,
    })
}

fn lifecycle_op(action: &str, id: &str, version: i64) -> Value {
    json!({
        "action": action,
        "id": id,
        "expected_version": version,
    })
}

async fn rpc(db: &TestDatabase, who: &str, query: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, "aal2", &format!("select to_jsonb(public.{query})"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn snapshot(
    db: &TestDatabase,
    who: &str,
    scope: &str,
    range_start: &str,
    range_end: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!(
            "json_calendar_snapshot({},{},{})",
            q(scope),
            q(range_start),
            q(range_end)
        ),
    )
    .await
}

async fn apply(
    db: &TestDatabase,
    who: &str,
    scope: &str,
    operations: Vec<Value>,
    request: &str,
) -> Result<Value, QaError> {
    let body = json!({
        "format": "luminovia.calendar.commands",
        "version": 1,
        "scope": scope,
        "operations": operations,
    });
    rpc(
        db,
        who,
        &format!(
            "apply_json_calendar_commands({},{}::jsonb)",
            q(request),
            q(&body.to_string())
        ),
    )
    .await
}

fn merge_obj(base: &Value, patch: Value) -> Value {
    let mut map = base.as_object().expect("base object").clone();
    if let Value::Object(p) = patch {
        for (k, v) in p {
            map.insert(k, v);
        }
    }
    Value::Object(map)
}

#[tokio::test]
async fn db_calendar_json_commands() {
    if !qa::require_portal_test_mode("db_calendar_json_commands") {
        return;
    }

    with_default_test_database("calendar_json_commands", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let management = random_uuid();
        let lecturer = random_uuid();
        let participant = random_uuid();
        let identities = [
            (&admin, "admin"),
            (&management, "management"),
            (&lecturer, "lecturer"),
            (&participant, "participant"),
        ];

        let user_values = identities
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = identities
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {user_values};
    insert into public.user_roles(user_id,role) values
      {role_values};
  "
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let from = "2064-03-01T00:00:00Z";
        let to = "2064-04-04T00:00:00Z";
        let dates_starts_at = "2064-03-30T01:30:00+01:00";
        let dates_ends_at = "2064-03-30T04:30:00+02:00";
        let dates = json!({
            "starts_at": dates_starts_at,
            "ends_at": dates_ends_at,
            "time_zone": "Europe/Berlin",
        });
        let secret = "Fictional private detail";
        let meeting = "https://meeting.example.invalid/private-session";
        let personal_values = merge_obj(
            &dates,
            json!({
                "title": "Fictional personal appointment",
                "description": secret,
                "meeting_url": meeting,
            }),
        );

        // Authenticated wrappers scope even administrative actors to their own records.
        let err = db
            .sql(&format!(
                "begin;set local role anon;select public.json_calendar_snapshot('personal',{},{});commit;",
                q(from),
                q(to)
            ))
            .await
            .expect_err("anon json_calendar_snapshot must fail");
        assert!(err.matches("42501"), "{err}");

        for scope in ["availability", "global"] {
            let err = snapshot(&db, &participant, scope, from, to)
                .await
                .expect_err("participant snapshot must fail");
            assert!(err.matches("42501"), "{err}");

            let err = apply(
                &db,
                &participant,
                scope,
                vec![create_op(personal_values.clone())],
                &random_uuid(),
            )
            .await
            .expect_err("participant apply must fail");
            assert!(err.matches("42501"), "{err}");
        }

        let err = snapshot(&db, &lecturer, "personal", from, "2065-01-01T00:00:00Z")
            .await
            .expect_err("excessive range must fail");
        assert!(err.matches("22023"), "{err}");

        let personal_request = random_uuid();
        let created = apply(
            &db,
            &lecturer,
            "personal",
            vec![create_op(personal_values.clone())],
            &personal_request,
        )
        .await?;
        let event_id = created["results"][0]["id"]
            .as_str()
            .expect("created event id")
            .to_owned();
        assert_eq!(
            created,
            json!({
                "scope": "personal",
                "results": [{ "action": "create", "id": event_id, "version": 1 }],
            })
        );
        assert_eq!(
            apply(
                &db,
                &lecturer,
                "personal",
                vec![create_op(personal_values.clone())],
                &personal_request,
            )
            .await?,
            created
        );

        let err = apply(
            &db,
            &lecturer,
            "personal",
            vec![create_op(merge_obj(
                &personal_values,
                json!({ "title": "Different input" }),
            ))],
            &personal_request,
        )
        .await
        .expect_err("idempotency key reuse with different payload must fail");
        assert!(
            err.matches("Calendar request conflict"),
            "unexpected error: {err}"
        );

        let private_snapshot = snapshot(&db, &lecturer, "personal", from, to).await?;
        assert_eq!(private_snapshot["format"], "luminovia.calendar.snapshot");
        assert_eq!(private_snapshot["version"], 1);
        let private_items = private_snapshot["items"].as_array().expect("items array");
        assert_eq!(private_items.len(), 1);
        let booked = &private_items[0];
        assert_eq!(booked["id"], event_id);
        assert_eq!(booked["description"], secret);
        assert_eq!(booked["meeting_url"], meeting);
        assert_eq!(booked["time_zone"], "Europe/Berlin");
        assert_eq!(
            parse_timestamp(booked["starts_at"].as_str().expect("starts_at")),
            parse_timestamp("2064-03-30T00:30:00.000Z")
        );
        assert_eq!(
            parse_timestamp(booked["ends_at"].as_str().expect("ends_at")),
            parse_timestamp("2064-03-30T02:30:00.000Z")
        );
        assert!(booked.get("user_id").is_none());
        assert!(booked.get("recurrence_series_id").is_none());

        assert_eq!(
            snapshot(&db, &lecturer, "personal", dates_ends_at, to).await?["items"],
            json!([])
        );
        assert_eq!(
            snapshot(&db, &admin, "personal", from, to).await?["items"],
            json!([])
        );

        let err = apply(
            &db,
            &admin,
            "personal",
            vec![update_op(&event_id, 1, json!({ "title": "Cross actor" }))],
            &random_uuid(),
        )
        .await
        .expect_err("cross actor update must fail");
        assert!(err.matches("42501"), "{err}");

        for bad_patch in [
            json!({ "user_id": admin }),
            json!({ "starts_at": "2064-03-30T01:30:00" }),
            json!({ "time_zone": "Invalid/Zone" }),
            json!({ "meeting_url": "http://example.invalid" }),
        ] {
            let err = apply(
                &db,
                &lecturer,
                "personal",
                vec![create_op(merge_obj(&personal_values, bad_patch))],
                &random_uuid(),
            )
            .await
            .expect_err("invalid create payload must fail");
            assert!(err.matches("22023"), "{err}");
        }

        assert_eq!(
            db.sql(&format!(
                "select strpos(result::text,{}) from private.calendar_json_command_receipts where actor_id={}",
                q(secret),
                q(&lecturer)
            ))
            .await?,
            "0"
        );

        // Existing GUI writes advance the same revision. Competing JSON writers on a
        // reviewed version can produce exactly one committed change.
        db.actor_with_aal(
            &lecturer,
            "aal2",
            &format!(
                "update public.personal_events set title='Ordinary calendar edit' where id={}",
                q(&event_id)
            ),
        )
        .await?;

        let err = apply(
            &db,
            &lecturer,
            "personal",
            vec![update_op(&event_id, 1, json!({ "title": "Stale edit" }))],
            &random_uuid(),
        )
        .await
        .expect_err("stale edit must fail");
        assert!(err.matches("40001"), "{err}");

        let req_a = random_uuid();
        let req_b = random_uuid();
        let (race_a, race_b) = tokio::join!(
            apply(
                &db,
                &lecturer,
                "personal",
                vec![update_op(
                    &event_id,
                    2,
                    json!({ "title": "Concurrent change A" })
                )],
                &req_a,
            ),
            apply(
                &db,
                &lecturer,
                "personal",
                vec![update_op(
                    &event_id,
                    2,
                    json!({ "title": "Concurrent change B" })
                )],
                &req_b,
            ),
        );
        let (winner, loser) = match (race_a, race_b) {
            (Ok(w), Err(l)) | (Err(l), Ok(w)) => (w, l),
            (Ok(_), Ok(_)) => panic!("expected exactly one concurrent winner, got two successes"),
            (Err(e1), Err(e2)) => {
                panic!("expected one concurrent winner, got two errors: {e1}; {e2}")
            }
        };
        let _ = winner;
        assert!(loser.matches("40001"), "expected 40001, got {loser}");

        let retained_snapshot = snapshot(&db, &lecturer, "personal", from, to).await?;
        let retained = &retained_snapshot["items"][0];
        assert_eq!(retained["version"], 3);
        assert_eq!(retained["description"], secret);
        assert_eq!(retained["starts_at"], booked["starts_at"]);

        // A later forbidden or conflicting operation rolls back earlier writes.
        let err = apply(
            &db,
            &lecturer,
            "personal",
            vec![
                create_op(personal_values.clone()),
                lifecycle_op("delete", &random_uuid(), 1),
            ],
            &random_uuid(),
        )
        .await
        .expect_err("batch with forbidden delete must roll back");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            snapshot(&db, &lecturer, "personal", from, to).await?["items"]
                .as_array()
                .expect("items array")
                .len(),
            1
        );

        let lesson = json!({
            "starts_at": "2064-03-31T08:00:00+02:00",
            "ends_at": "2064-03-31T09:00:00+02:00",
        });
        let job_body = json!({
            "title": "Fictional conflict fixture",
            "customer_name": "Fictional calendar customer",
            "delivery_type": "online",
            "status": "published",
            "amount": 100,
            "total_amount": 100,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "terms": "Fictional calendar fixture terms",
            "sessions": [lesson],
        });
        let job_val = rpc(
            &db,
            &admin,
            &format!("create_job({}::jsonb)", q(&job_body.to_string())),
        )
        .await?;
        let job_id = job_val.as_str().expect("job id string").to_owned();
        let claim = rpc(
            &db,
            &lecturer,
            &format!("claim_job({},{},1)", q(&job_id), q(&random_uuid())),
        )
        .await?;
        assert_eq!(claim["status"], "confirmed");

        let err = apply(
            &db,
            &lecturer,
            "personal",
            vec![
                update_op(&event_id, 3, json!({ "title": "Do not retain" })),
                create_op(merge_obj(&personal_values, lesson)),
            ],
            &random_uuid(),
        )
        .await
        .expect_err("conflicting lesson batch must fail with 23P01");
        assert!(err.matches("23P01"), "{err}");
        assert_eq!(
            snapshot(&db, &lecturer, "personal", from, to).await?["items"][0]["version"],
            3
        );

        let delete_request = random_uuid();
        let deleted = apply(
            &db,
            &lecturer,
            "personal",
            vec![lifecycle_op("delete", &event_id, 3)],
            &delete_request,
        )
        .await?;
        assert_eq!(
            deleted["results"],
            json!([{ "action": "delete", "id": event_id, "version": Value::Null }])
        );
        assert_eq!(
            apply(
                &db,
                &lecturer,
                "personal",
                vec![lifecycle_op("delete", &event_id, 3)],
                &delete_request,
            )
            .await?,
            deleted
        );
        assert_eq!(
            snapshot(&db, &lecturer, "personal", from, to).await?["items"],
            json!([])
        );

        // Availability keeps native lifecycle and sharing. Management gets no other
        // person's notes through the JSON interface even after explicit sharing.
        let next_dates = json!({
            "starts_at": "2064-04-01T12:00:00+10:00",
            "ends_at": "2064-04-01T15:00:00+10:00",
            "time_zone": "Australia/Brisbane",
        });
        let window = apply(
            &db,
            &lecturer,
            "availability",
            vec![create_op(merge_obj(
                &next_dates,
                json!({
                    "kind": "unavailable",
                    "share_with_management": true,
                    "notes": secret,
                }),
            ))],
            &random_uuid(),
        )
        .await?;
        let availability_id = window["results"][0]["id"]
            .as_str()
            .expect("availability id")
            .to_owned();
        let avail_snap = snapshot(&db, &lecturer, "availability", from, to).await?;
        let availability = &avail_snap["items"][0];
        assert_eq!(availability["notes"], secret);
        assert_eq!(availability["share_with_management"], true);
        assert_eq!(availability["time_zone"], "Australia/Brisbane");
        assert_eq!(
            parse_timestamp(availability["starts_at"].as_str().expect("starts_at")),
            parse_timestamp("2064-04-01T02:00:00.000Z")
        );
        assert_eq!(
            snapshot(&db, &management, "availability", from, to).await?["items"],
            json!([])
        );
        let shared = rpc(
            &db,
            &management,
            &format!("shared_availability({},{})", q(from), q(to)),
        )
        .await?;
        let shared_window = shared
            .as_array()
            .expect("shared_availability array")
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(availability_id.as_str()))
            .expect("shared availability window");
        assert!(shared_window.get("notes").is_none());

        let err = apply(
            &db,
            &admin,
            "availability",
            vec![update_op(&availability_id, 1, json!({ "notes": "cross actor" }))],
            &random_uuid(),
        )
        .await
        .expect_err("admin cross actor availability update must fail");
        assert!(err.matches("42501"), "{err}");

        let revised = apply(
            &db,
            &lecturer,
            "availability",
            vec![update_op(&availability_id, 1, json!({ "notes": "Revised" }))],
            &random_uuid(),
        )
        .await?;
        assert_eq!(revised["results"][0]["version"], 2);

        let err = apply(
            &db,
            &lecturer,
            "availability",
            vec![lifecycle_op("delete", &availability_id, 1)],
            &random_uuid(),
        )
        .await
        .expect_err("stale availability delete must fail");
        assert!(err.matches("40001"), "{err}");

        apply(
            &db,
            &lecturer,
            "availability",
            vec![lifecycle_op("delete", &availability_id, 2)],
            &random_uuid(),
        )
        .await?;
        assert_eq!(
            snapshot(&db, &lecturer, "availability", from, to).await?["items"],
            json!([])
        );

        // Global scope reuses the full versioned publishing workflow, while public
        // readers retain their separate published-only endpoint.
        let draft = apply(
            &db,
            &management,
            "global",
            vec![create_op(merge_obj(
                &dates,
                json!({
                    "title": "Fictional global appointment",
                    "link_url": meeting,
                }),
            ))],
            &random_uuid(),
        )
        .await?;
        let global_id = draft["results"][0]["id"]
            .as_str()
            .expect("global id")
            .to_owned();
        let global_snapshot = || async {
            let snap = snapshot(&db, &management, "global", from, to).await?;
            Ok::<Value, QaError>(snap["items"][0].clone())
        };
        let public_globals = || async {
            let val = rpc(
                &db,
                &lecturer,
                &format!("global_calendar_events({},{},false)", q(from), q(to)),
            )
            .await?;
            Ok::<Value, QaError>(val["items"].clone())
        };

        let first_global = global_snapshot().await?;
        assert_eq!(first_global["published"], false);
        assert_eq!(first_global["archived"], false);
        assert_eq!(public_globals().await?, json!([]));

        let published = apply(
            &db,
            &management,
            "global",
            vec![lifecycle_op("publish", &global_id, 1)],
            &random_uuid(),
        )
        .await?;
        assert_eq!(published["results"][0]["version"], 2);
        assert_eq!(public_globals().await?[0]["id"], global_id);

        let snap = global_snapshot().await?;
        let mut current_global = snap.as_object().expect("global snapshot object").clone();
        let id = current_global
            .remove("id")
            .and_then(|v| v.as_str().map(str::to_owned))
            .expect("id");
        let version = current_global
            .remove("version")
            .and_then(|v| v.as_i64())
            .expect("version");
        let published_state = current_global.remove("published").expect("published");
        let archived = current_global.remove("archived").expect("archived");
        assert_eq!(published_state, true);
        assert_eq!(archived, false);

        let unchanged = apply(
            &db,
            &management,
            "global",
            vec![update_op(&id, version, Value::Object(current_global))],
            &random_uuid(),
        )
        .await?;
        assert_eq!(unchanged["results"][0]["version"], 2);
        assert_eq!(global_snapshot().await?["published"], true);

        let err = apply(
            &db,
            &management,
            "global",
            vec![lifecycle_op("delete", &global_id, 2)],
            &random_uuid(),
        )
        .await
        .expect_err("published global delete must fail");
        assert!(err.matches("22023"), "{err}");

        let rewritten = apply(
            &db,
            &management,
            "global",
            vec![update_op(
                &global_id,
                2,
                json!({ "title": "Revised global title" }),
            )],
            &random_uuid(),
        )
        .await?;
        assert_eq!(rewritten["results"][0]["version"], 3);
        assert_eq!(global_snapshot().await?["published"], false);
        assert_eq!(public_globals().await?, json!([]));

        apply(
            &db,
            &management,
            "global",
            vec![lifecycle_op("archive", &global_id, 3)],
            &random_uuid(),
        )
        .await?;
        assert_eq!(global_snapshot().await?["archived"], true);

        apply(
            &db,
            &management,
            "global",
            vec![lifecycle_op("recover", &global_id, 4)],
            &random_uuid(),
        )
        .await?;
        let recovered = global_snapshot().await?;
        assert_eq!(recovered["archived"], false);
        assert_eq!(recovered["published"], false);

        db.sql(&format!(
            "update public.profiles set active = false where id = {}",
            q(&lecturer)
        ))
        .await?;
        let err = apply(
            &db,
            &lecturer,
            "personal",
            vec![create_op(personal_values)],
            &personal_request,
        )
        .await
        .expect_err("suspended lecturer must fail");
        assert!(err.matches("42501"), "{err}");

        println!("Calendar JSON scope, versions, retries, rollback and native lifecycle verified.");
        Ok(())
    })
    .await
    .expect("db_calendar_json_commands failed");
}
