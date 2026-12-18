//! Ported from `scripts/platform-json-settings-db-tests.mjs`.
//! Test the private settings adapter through existing native gates on isolated PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn parameter(value: Option<&str>) -> String {
    match value {
        None => "null".to_owned(),
        Some(v) => q(v),
    }
}

fn invoke(
    action: &str,
    kind: &str,
    id: Option<&str>,
    revision: Option<&str>,
    values: &Value,
    request: &str,
) -> String {
    format!(
        "select private.platform_json_settings({},{},{},{},{}::jsonb,{})",
        q(action),
        q(kind),
        parameter(id),
        parameter(revision),
        q(&values.to_string()),
        q(request),
    )
}

fn iso_utc_millis(raw: &str) -> Result<String, QaError> {
    let ts: jiff::Timestamp = raw
        .parse()
        .map_err(|err| QaError::new(format!("Invalid timestamp '{raw}': {err}")))?;
    let ms = (ts.as_nanosecond() / 1_000_000) as i64;
    format_utc_millis(ms)
}

#[tokio::test]
async fn db_platform_json_settings() {
    if !qa::require_portal_test_mode("db_platform_json_settings") {
        return;
    }

    with_default_test_database("platform_json_settings", |db| async move {
        let admin = random_uuid();
        let outside_admin = random_uuid();
        let manager = random_uuid();
        let client = random_uuid();
        let identities = [
            (&admin, "admin"),
            (&outside_admin, "admin"),
            (&manager, "management"),
            (&client, "client"),
        ];
        let room = random_uuid();
        let job = random_uuid();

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
    insert into public.chat_rooms(id,kind,title,owner_id)
      values({room},'topic','Fictional retention room',{admin});
    insert into public.chat_members(room_id,user_id) values({room},{admin});
    insert into private.notification_preferences(user_id)
      values({admin}),({manager}) on conflict (user_id) do nothing;
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({job},'Fictional reviewed publication','Fictional customer','online','draft',
        100,'EUR','fixed_total',100,'Terms');
    insert into public.job_sessions(job_id,starts_at,ends_at)
      values ({job},'2064-05-01T10:00:00Z','2064-05-01T11:00:00Z');
  ",
            room = q(&room),
            admin = q(&admin),
            manager = q(&manager),
            job = q(&job),
        ))
        .await?;

        // The driver is deliberately ungranted. Invoke with the same SQL role as the
        // dispatcher while retaining the real signed actor for the native checks.
        let call = |who: &str,
                    action: &str,
                    kind: &str,
                    id: Option<&str>,
                    revision: Option<&str>,
                    values: Value| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = invoke(action, kind, id, revision, &values, &random_uuid());
            async move {
                let claims = json!({
                    "sub": who,
                    "role": "authenticated",
                    "aal": "aal2",
                })
                .to_string();
                db.sql_json(&format!(
                    "begin;set local request.jwt.claims={};\n      {};commit;",
                    q(&claims),
                    stmt
                ))
                .await
            }
        };
        let read = |who: &str, kind: &str, id: Option<&str>| {
            call(who, "read", kind, id, None, json!({}))
        };
        let save = |who: &str, kind: &str, snapshot: &Value, values: Value| {
            let id = snapshot.get("id").and_then(Value::as_str);
            let rev = snapshot.get("revision").and_then(Value::as_str);
            call(who, "update", kind, id, rev, values)
        };

        let visibility = read(&manager, "assignment_customer_visibility", None).await?;
        let vis_rev = visibility["revision"]
            .as_str()
            .expect("visibility revision string");
        assert!(
            vis_rev.len() == 64 && vis_rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "expected 64-char hex revision, got {vis_rev}"
        );
        let mut vis_keys: Vec<&str> = visibility
            .as_object()
            .expect("visibility object")
            .keys()
            .map(String::as_str)
            .collect();
        vis_keys.sort();
        assert_eq!(vis_keys, vec!["revision", "values"]);

        let err = read(&client, "assignment_customer_visibility", None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = read(&manager, "assignment_customer_visibility", Some(&job))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = db
            .actor_with_aal(
                &admin,
                "aal2",
                &invoke(
                    "read",
                    "assignment_customer_visibility",
                    None,
                    None,
                    &json!({}),
                    &random_uuid(),
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let revised_visibility = save(
            &manager,
            "assignment_customer_visibility",
            &visibility,
            json!({ "lead_hours": 72 }),
        )
        .await?;
        assert_eq!(revised_visibility["values"]["lead_hours"], 72);
        assert_eq!(
            revised_visibility["values"]["mode"],
            visibility["values"]["mode"]
        );
        assert_ne!(revised_visibility["revision"], visibility["revision"]);

        let err = save(
            &manager,
            "assignment_customer_visibility",
            &visibility,
            json!({ "lead_hours": 96 }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        let err = save(
            &manager,
            "assignment_customer_visibility",
            &revised_visibility,
            json!({ "lead_hours": "72" }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = call(
            &manager,
            "read",
            "assignment_customer_visibility",
            None,
            None,
            json!({ "lead_hours": 96 }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let native_raw = db
            .actor_with_aal(
                &manager,
                "aal2",
                "select public.assignment_customer_settings()",
            )
            .await?;
        let native_visibility: Value = serde_json::from_str(&native_raw)?;
        let native_rev = native_visibility["revision"]
            .as_i64()
            .expect("native revision integer");
        db.actor_with_aal(
            &manager,
            "aal2",
            &format!("select public.save_assignment_customer_settings('on_confirmation',72,{native_rev})"),
        )
        .await?;
        let err = save(
            &manager,
            "assignment_customer_visibility",
            &revised_visibility,
            json!({ "lead_hours": 96 }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = read(&manager, "chat_retention", None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = read(&outside_admin, "chat_retention", Some(&room))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let room_retention = read(&admin, "chat_retention", Some(&room)).await?;
        assert_eq!(room_retention["values"], json!({ "hours": null }));
        let retained = save(
            &admin,
            "chat_retention",
            &room_retention,
            json!({ "hours": 168 }),
        )
        .await?;
        assert_eq!(retained["values"], json!({ "hours": 168 }));
        let inherited = save(
            &admin,
            "chat_retention",
            &retained,
            json!({ "hours": null }),
        )
        .await?;
        assert_eq!(inherited["values"], json!({ "hours": null }));
        let installation_retention = read(&admin, "chat_retention", None).await?;
        let err = save(
            &admin,
            "chat_retention",
            &installation_retention,
            json!({ "hours": null }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let configured_retention = save(
            &admin,
            "chat_retention",
            &installation_retention,
            json!({ "hours": 336 }),
        )
        .await?;
        assert_eq!(configured_retention["values"], json!({ "hours": 336 }));

        let err = read(&manager, "lecturer_compensation_policy", None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let policy = read(&admin, "lecturer_compensation_policy", None).await?;
        let err = save(
            &admin,
            "lecturer_compensation_policy",
            &policy,
            json!({
                "regular_lecturer_percent": 67,
                "senior_lecturer_percent": 49,
            }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let shares = save(
            &admin,
            "lecturer_compensation_policy",
            &policy,
            json!({
                "regular_lecturer_percent": 58.5,
                "senior_lecturer_percent": 71,
            }),
        )
        .await?;
        let share_obj = shares["values"]
            .as_object()
            .expect("shares values object");
        assert_eq!(share_obj.len(), 2);
        assert_eq!(
            share_obj
                .get("regular_lecturer_percent")
                .and_then(Value::as_f64),
            Some(58.5)
        );
        assert_eq!(
            share_obj
                .get("senior_lecturer_percent")
                .and_then(Value::as_f64),
            Some(71.0)
        );

        let notifications = read(&manager, "notification_channels", None).await?;
        let admin_notifications = read(&admin, "notification_channels", None).await?;
        assert_ne!(admin_notifications["revision"], notifications["revision"]);
        let err = read(&manager, "notification_channels", Some(&admin))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = save(
            &manager,
            "notification_channels",
            &notifications,
            json!({ "channels": { "smtp": { "active": true } } }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let selected = save(
            &manager,
            "notification_channels",
            &notifications,
            json!({ "channels": { "email": { "chat": false } } }),
        )
        .await?;
        assert_eq!(selected["values"]["channels"]["email"]["chat"], false);
        assert_eq!(
            selected["values"]["channels"]["email"]["forum"],
            notifications["values"]["channels"]["email"]["forum"]
        );
        assert_eq!(
            selected["values"]["channels"]["push"],
            notifications["values"]["channels"]["push"]
        );
        assert_eq!(
            read(&admin, "notification_channels", None).await?["values"],
            admin_notifications["values"]
        );

        let err = read(&manager, "course_chat_protection", None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let protection = read(&admin, "course_chat_protection", None).await?;
        let protection_enabled = protection["values"]["enabled"]
            .as_bool()
            .expect("protection enabled bool");
        let updated_protection = save(
            &admin,
            "course_chat_protection",
            &protection,
            json!({ "enabled": !protection_enabled }),
        )
        .await?;
        assert_ne!(updated_protection["revision"], protection["revision"]);
        assert_eq!(
            updated_protection["values"]["enabled"],
            !protection_enabled
        );

        let plan = read(&manager, "job_publication_window", Some(&job)).await?;
        assert_eq!(plan["values"]["state"], Value::Null);
        let operation = json!({
            "operation": "schedule",
            "audience": "marketplace",
            "lecturer_ids": [],
        });
        let err = save(&manager, "job_publication_window", &plan, operation)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = save(
            &manager,
            "job_publication_window",
            &plan,
            json!({
                "operation": "schedule",
                "audience": "marketplace",
                "lecturer_ids": [],
                "opens_at": "2064-04-15T12:00:00",
            }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let scheduled = save(
            &manager,
            "job_publication_window",
            &plan,
            json!({
                "operation": "schedule",
                "audience": "marketplace",
                "lecturer_ids": [],
                "opens_at": "2064-04-15T12:00:00+02:00",
            }),
        )
        .await?;
        assert_eq!(scheduled["values"]["state"], "scheduled");
        let opens_at = scheduled["values"]["opens_at"]
            .as_str()
            .expect("opens_at string");
        assert_eq!(iso_utc_millis(opens_at)?, "2064-04-15T10:00:00.000Z");
        assert_eq!(
            db.sql(&format!("select status from public.jobs where id={}", q(&job)))
                .await?,
            "draft"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={}",
                q(&job)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            save(
                &manager,
                "job_publication_window",
                &scheduled,
                json!({ "operation": "cancel" }),
            )
            .await?["values"]["state"],
            "cancelled"
        );

        let topic = call(
            &manager,
            "create",
            "taxonomy_topic",
            None,
            None,
            json!({
                "label_de": "Fiktiver JSON-Begriff",
                "label_en": "Fictional JSON term",
                "kind": "topic",
            }),
        )
        .await?;
        assert_eq!(topic["values"]["archived"], false);
        assert_eq!(topic["values"]["aliases"], json!([]));
        let described = save(
            &manager,
            "taxonomy_topic",
            &topic,
            json!({ "description_en": "Fictional description" }),
        )
        .await?;
        assert_eq!(
            described["values"]["description_en"],
            "Fictional description"
        );
        let err = save(
            &manager,
            "taxonomy_topic",
            &described,
            json!({
                "archived": true,
                "description_en": "No mixed change",
            }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let archived = save(
            &manager,
            "taxonomy_topic",
            &described,
            json!({ "archived": true }),
        )
        .await?;
        assert_eq!(archived["values"]["archived"], true);
        assert_eq!(
            save(
                &manager,
                "taxonomy_topic",
                &archived,
                json!({ "archived": false }),
            )
            .await?["values"]["archived"],
            false
        );

        let draft = call(
            &admin,
            "create",
            "announcement_draft",
            None,
            None,
            json!({
                "title_de": "Fiktive Meldung",
                "title_en": "Fictional announcement",
                "body_de": "Dies ist ein fiktiver Entwurf.",
                "body_en": "This is a fictional draft.",
                "starts_at": "2020-05-01T10:00:00Z",
                "ends_at": "2064-05-01T10:00:00Z",
            }),
        )
        .await?;
        assert_eq!(draft["values"]["time_zone"], "Europe/Berlin");
        assert_eq!(draft["values"]["important"], false);
        assert_eq!(draft["values"]["audience_roles"], json!([]));
        let hidden = save(
            &admin,
            "announcement_draft",
            &draft,
            json!({ "archived": true }),
        )
        .await?;
        let recovered = save(
            &admin,
            "announcement_draft",
            &hidden,
            json!({ "archived": false }),
        )
        .await?;
        assert_eq!(recovered["values"]["archived"], false);
        assert_eq!(
            db.sql("select count(*) from private.announcement_publications")
                .await?,
            "0"
        );

        let draft_id = draft["id"].as_str().expect("draft id").to_owned();
        db.actor_with_aal(
            &admin,
            "aal2",
            &format!(
                "select public.manage_announcement({},'publish',3,{},'{{}}')",
                q(&draft_id),
                q(&random_uuid())
            ),
        )
        .await?;
        let published = read(&admin, "announcement_draft", Some(&draft_id)).await?;
        let edited = save(
            &admin,
            "announcement_draft",
            &published,
            json!({ "body_en": "A new draft with no publication." }),
        )
        .await?;
        assert_eq!(
            edited["values"]["body_en"],
            "A new draft with no publication."
        );
        assert_eq!(
            db.sql("select count(*) from private.announcement_publications")
                .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select revision.body_en from private.portal_announcements notice
      join private.announcement_revisions revision on revision.id = notice.published_revision_id where notice.id = {}",
                q(&draft_id)
            ))
            .await?,
            "This is a fictional draft."
        );
        let err = save(
            &admin,
            "announcement_draft",
            &edited,
            json!({ "archived": true }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql("select count(*) from public.notifications where kind='portal_announcement'")
                .await?,
            "0"
        );
        println!(
            "Settings scopes, exact revisions, audited native edits and draft-only automation verified."
        );
        Ok(())
    })
    .await
    .expect("db_platform_json_settings failed");
}
