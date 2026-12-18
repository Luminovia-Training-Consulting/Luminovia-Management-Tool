//! Ported from `scripts/academy-timetable-db-tests.mjs`.
//! Exercises the dedicated timetable with exact course memberships and civil-date windows.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
        format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
    },
    contracts::assert_zod_schema,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

const ENDPOINT: &str = "academy_timetable";

fn gate(name: &str, method: &str) -> String {
    format!(
        "set local request.path={};set local request.method={};select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
    )
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let ts = jiff::Timestamp::from_str(raw)
        .map_err(|e| QaError::new(format!("invalid timestamp '{raw}': {e}")))?;
    let ms = i64::try_from(ts.as_nanosecond() / 1_000_000)
        .map_err(|_| QaError::new("timestamp ms out of i64 range"))?;
    format_utc_millis(ms)
}

fn row_session_ids(timetable: &Value) -> Result<Vec<String>, QaError> {
    let rows = timetable["rows"]
        .as_array()
        .ok_or_else(|| QaError::new("timetable.rows must be array"))?;
    rows.iter()
        .map(|row| {
            row["session_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("row.session_id must be string"))
        })
        .collect()
}

async fn read_timetable(
    db: &TestDatabase,
    who: &str,
    from: &str,
    until: &str,
    method: &str,
    cursor: Option<(&str, &str)>,
) -> Result<Value, QaError> {
    let cursor_sql = match cursor {
        Some((start, id)) => format!(",{},{}", q(start), q(id)),
        None => String::new(),
    };
    let stmt = format!(
        "{}select public.academy_timetable({},{}{cursor_sql})",
        gate(ENDPOINT, method),
        q(from),
        q(until),
    );
    let value = db.actor_json(who, &stmt).await?;
    assert_zod_schema("academyTimetableSchema", &value)?;
    Ok(value)
}

async fn run_academy_timetable_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_timetable", move |db: Arc<TestDatabase>| async move {
        let today = jiff::tz::TimeZone::UTC
            .to_datetime(jiff::Timestamp::now())
            .date();
        let year = today.year() + 2;
        let march_ending = jiff::civil::date(year, 3, 31);
        let sunday_zero = i8::try_from(march_ending.weekday().to_monday_one_offset() % 7)
            .map_err(|_| QaError::new("weekday offset out of range"))?;
        let spring_sunday = 31 - sunday_zero;
        let spring_date = jiff::civil::date(year, 3, spring_sunday);
        let day = spring_date.to_string();
        let before = spring_date
            .yesterday()
            .map_err(|e| QaError::new(format!("yesterday date error: {e}")))?
            .to_string();
        let after = spring_date
            .tomorrow()
            .map_err(|e| QaError::new(format!("tomorrow date error: {e}")))?
            .to_string();

        let installation = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();
        let foreign_client = random_uuid();
        let learner = random_uuid();
        let outsider = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let other_template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let archived_run = random_uuid();
        let overnight = random_uuid();
        let transition = random_uuid();
        let prior_local_day = random_uuid();
        let honolulu_midnight = random_uuid();
        let archive = random_uuid();

        let now = now_ms();
        let time = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition_owned,
            release_commit: "ab".repeat(20),
            issued_at: time(-7)?,
            starts_at: time(-6)?,
            expires_at: time(3)?,
            grace_until: time(4)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 30,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };
        let keys = AcademyKeyPair::generate()?;
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: sign_academy_licence(&terms, &keys.signing_key)?,
                public_key: keys.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        let configure = |enabled: bool| {
            let db = db.clone();
            let stmt = format!(
                "select private.configure_academy_course_access({},{},{enabled})",
                q(&installation),
                q(&terms.release_commit),
            );
            async move { db.sql(&stmt).await }
        };
        let apply_licence_patch = |patch: Value| {
            let db = db.clone();
            let terms = terms.clone();
            async move {
                let mut merged = serde_json::to_value(&terms)?;
                if let (Some(base_obj), Some(patch_obj)) =
                    (merged.as_object_mut(), patch.as_object())
                {
                    for (k, v) in patch_obj {
                        base_obj.insert(k.clone(), v.clone());
                    }
                }
                let stmt = format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&merged.to_string()),
                );
                db.sql(&stmt).await
            }
        };

        let accounts = [
            (manager.as_str(), "admin"),
            (lecturer.as_str(), "lecturer"),
            (client.as_str(), "client"),
            (foreign_client.as_str(), "client"),
            (learner.as_str(), "participant"),
            (outsider.as_str(), "lecturer"),
        ];
        let users_sql = accounts
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let membership = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values\n      {users_sql};\n      insert into public.user_roles(user_id,role) values\n      {roles_sql};\n      insert into public.organisations(id,name) values({},'Fictional Academy'),({},'Fictional other academy');\n      insert into public.client_organisation_memberships(organisation_id,user_id) values ({},{}),({},{});\n      insert into public.course_templates(id,title) values({},'Fictional Berlin course'),({},'Fictional Honolulu course');\n      insert into public.course_runs(id,template_id,organisation_id,time_zone,venue,archived_at) values\n        ({},{},{},'Europe/Berlin','Fictional classroom',null),\n        ({},{},{},'Pacific/Honolulu','',null),\n        ({},{},{},'Europe/Berlin','',now());\n      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values\n        ({},{},{},{}),\n        ({},{},{},{}),\n        ({},{},{},{}),\n        ({},{},{},{}),\n        ({},{},{},{});\n      insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)\n        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'\n        from public.profiles where id={};\n      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)\n        values({},{},'active',{},{},now());\n      insert into public.course_enrolments(course_run_id,user_id,enrolled_by,status) values\n        ({},{},{},'enrolled');\n      insert into public.personal_events(user_id,title,starts_at,ends_at) values\n        ({},'Fictional private event',{},{});\n      insert into public.global_events(title,starts_at,ends_at,published) values\n        ('Fictional internal event',{},{},true);",
            q(&org),
            q(&other_org),
            q(&org),
            q(&client),
            q(&other_org),
            q(&foreign_client),
            q(&template),
            q(&other_template),
            q(&run),
            q(&template),
            q(&org),
            q(&other_run),
            q(&other_template),
            q(&other_org),
            q(&archived_run),
            q(&template),
            q(&org),
            q(&overnight),
            q(&run),
            q(&format!("{before}T22:30:00Z")),
            q(&format!("{day}T00:30:00Z")),
            q(&transition),
            q(&run),
            q(&format!("{day}T00:45:00Z")),
            q(&format!("{day}T02:00:00Z")),
            q(&prior_local_day),
            q(&other_run),
            q(&format!("{day}T09:30:00Z")),
            q(&format!("{day}T09:55:00Z")),
            q(&honolulu_midnight),
            q(&other_run),
            q(&format!("{day}T10:00:00Z")),
            q(&format!("{day}T11:00:00Z")),
            q(&archive),
            q(&archived_run),
            q(&format!("{day}T08:00:00Z")),
            q(&format!("{day}T09:00:00Z")),
            q(&membership),
            q(&org),
            q(&manager),
            q(&random_uuid()),
            q(&learner),
            q(&org),
            q(&learner),
            q(&membership),
            q(&manager),
            q(&run),
            q(&learner),
            q(&manager),
            q(&manager),
            q(&format!("{day}T08:00:00Z")),
            q(&format!("{day}T09:00:00Z")),
            q(&format!("{day}T08:00:00Z")),
            q(&format!("{day}T09:00:00Z")),
        ))
        .await?;

        assert_rejects_with(
            read_timetable(&db, &manager, &day, &day, "POST", None).await,
            "42501",
        );
        assert_rejects_with(
            db.actor(
                &manager,
                &format!("select public.academy_timetable({},{})", q(&day), q(&day)),
            )
            .await,
            "42501",
        );
        configure(true).await?;
        let assignment = db
            .actor_json(
                &manager,
                &format!(
                    "{}select public.academy_assign_course_instructor({},{},{})",
                    gate("academy_assign_course_instructor", "POST"),
                    q(&run),
                    q(&lecturer),
                    q(&random_uuid()),
                ),
            )
            .await?;
        assert_eq!(assignment["status"], json!("confirmed"));

        assert_eq!(
            row_session_ids(&read_timetable(&db, &manager, &day, &day, "POST", None).await?)?,
            vec![
                overnight.clone(),
                transition.clone(),
                honolulu_midnight.clone(),
            ]
        );
        assert_eq!(
            row_session_ids(&read_timetable(&db, &client, &day, &day, "POST", None).await?)?,
            vec![overnight.clone(), transition.clone()]
        );
        assert_eq!(
            row_session_ids(&read_timetable(&db, &lecturer, &day, &day, "GET", None).await?)?,
            vec![overnight.clone(), transition.clone()]
        );
        assert_eq!(
            row_session_ids(
                &read_timetable(&db, &foreign_client, &day, &day, "POST", None).await?
            )?,
            vec![honolulu_midnight.clone()]
        );
        assert_eq!(
            row_session_ids(&read_timetable(&db, &outsider, &day, &day, "POST", None).await?)?,
            Vec::<String>::new()
        );

        let learner_schedule = read_timetable(&db, &learner, &day, &day, "POST", None).await?;
        assert_eq!(
            row_session_ids(&learner_schedule)?,
            vec![overnight.clone(), transition.clone()]
        );
        assert_eq!(learner_schedule["rows"][0]["local_day"], json!(day));
        assert_eq!(
            learner_schedule["rows"][0]["time_zone"],
            json!("Europe/Berlin")
        );
        assert_eq!(
            to_utc_iso_millis(
                learner_schedule["rows"][0]["starts_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("starts_at missing"))?
            )?,
            format!("{before}T22:30:00.000Z")
        );
        assert_eq!(
            to_utc_iso_millis(
                learner_schedule["rows"][1]["ends_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("ends_at missing"))?
            )?,
            format!("{day}T02:00:00.000Z")
        );
        assert_eq!(
            row_session_ids(
                &read_timetable(&db, &learner, &before, &before, "POST", None).await?
            )?,
            vec![overnight.clone()]
        );
        assert_eq!(
            row_session_ids(&read_timetable(&db, &learner, &after, &after, "POST", None).await?)?,
            Vec::<String>::new()
        );
        assert_eq!(
            row_session_ids(
                &read_timetable(&db, &foreign_client, &before, &before, "POST", None).await?
            )?,
            vec![prior_local_day]
        );

        assert_rejects_with(
            read_timetable(&db, &manager, &after, &day, "POST", None).await,
            "22023",
        );
        assert_rejects_with(
            read_timetable(
                &db,
                &manager,
                &format!("{year}-03-01"),
                &format!("{year}-04-01"),
                "POST",
                None,
            )
            .await,
            "22023",
        );
        assert_rejects_with(
            read_timetable(&db, &manager, &day, "infinity", "POST", None).await,
            "22023",
        );
        assert_rejects_with(
            read_timetable(&db, &manager, &day, &day, "PATCH", None).await,
            "42501",
        );
        assert_rejects_with(
            db.actor(
                &manager,
                &format!(
                    "{}select public.academy_timetable({},{},{})",
                    gate(ENDPOINT, "POST"),
                    q(&day),
                    q(&day),
                    q(&format!("{day}T00:00:00Z")),
                ),
            )
            .await,
            "22023",
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n      where user_id={} and organisation_id={};\n      update private.company_participant_memberships set status='removed',removed_at=now()\n      where user_id={} and organisation_id={};",
            q(&client),
            q(&org),
            q(&learner),
            q(&org),
        ))
        .await?;
        assert_eq!(
            row_session_ids(&read_timetable(&db, &learner, &day, &day, "POST", None).await?)?,
            Vec::<String>::new()
        );
        assert_eq!(
            row_session_ids(&read_timetable(&db, &client, &day, &day, "POST", None).await?)?,
            Vec::<String>::new()
        );
        let claim_id = assignment["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("assignment missing claim_id"))?;
        db.actor(
            &manager,
            &format!(
                "{}select public.academy_release_course_instructor({},{},'Fictional teaching allocation ended',{})",
                gate("academy_release_course_instructor", "POST"),
                q(&run),
                q(claim_id),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(
            row_session_ids(&read_timetable(&db, &lecturer, &day, &day, "POST", None).await?)?,
            Vec::<String>::new()
        );
        db.sql(&format!(
            "update public.organisations set archived_at=now() where id={};",
            q(&other_org)
        ))
        .await?;
        assert_eq!(
            row_session_ids(&read_timetable(&db, &manager, &day, &day, "POST", None).await?)?,
            vec![overnight, transition]
        );

        db.sql(&format!(
            "insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      select {},{},{} from generate_series(1,103);",
            q(&run),
            q(&format!("{day}T10:00:00Z")),
            q(&format!("{day}T11:00:00Z")),
        ))
        .await?;
        let page1 = read_timetable(&db, &manager, &day, &day, "POST", None).await?;
        let page1_rows = page1["rows"]
            .as_array()
            .ok_or_else(|| QaError::new("page1.rows must be array"))?;
        assert_eq!(page1_rows.len(), 100);
        assert_eq!(
            page1["next"]["id"],
            page1_rows
                .last()
                .ok_or_else(|| QaError::new("page1 empty"))?["session_id"]
        );
        let next_start = page1["next"]["start"]
            .as_str()
            .ok_or_else(|| QaError::new("page1.next.start missing"))?;
        let next_id = page1["next"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("page1.next.id missing"))?;
        let page2 = read_timetable(
            &db,
            &manager,
            &day,
            &day,
            "POST",
            Some((next_start, next_id)),
        )
        .await?;
        assert_eq!(page2["rows"].as_array().map(Vec::len), Some(5));
        assert_eq!(page2["next"], Value::Null);
        let unique_ids: HashSet<String> = row_session_ids(&page1)?
            .into_iter()
            .chain(row_session_ids(&page2)?)
            .collect();
        assert_eq!(unique_ids.len(), 105);

        configure(false).await?;
        assert_rejects_with(
            read_timetable(&db, &manager, &day, &day, "POST", None).await,
            "42501",
        );
        configure(true).await?;
        apply_licence_patch(json!({
            "issued_at": time(-6)?,
            "expires_at": time(-2)?,
        }))
        .await?;
        assert_eq!(
            read_timetable(&db, &manager, &day, &day, "POST", None).await?,
            page1
        );
        apply_licence_patch(json!({
            "issued_at": time(-5)?,
            "starts_at": time(-5)?,
            "expires_at": time(-2)?,
            "grace_until": time(-1)?,
        }))
        .await?;
        assert_rejects_with(
            read_timetable(&db, &manager, &day, &day, "POST", None).await,
            "42501",
        );

        println!(
            "PASS {} timetable role scopes, DST civil-day overlaps, revocation, grace and stable pagination",
            terms.edition
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_timetable() {
    if !qa::require_portal_test_mode("db_academy_timetable") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_academy_timetable_edition(edition)
            .await
            .expect("db_academy_timetable failed");
    }
}
