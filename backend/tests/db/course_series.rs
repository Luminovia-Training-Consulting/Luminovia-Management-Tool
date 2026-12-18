//! Ported from `scripts/course-series-db-tests.mjs`.
//! Verifies course series creation, scoped pattern revision, stale snapshots,
//! exact session retention and atomic conflict checks across all editions.

use std::str::FromStr;

use jiff::Span;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

const EDITIONS: &[&str] = &["internal", "customer-self-hosted", "customer-managed"];
const ZONE: &str = "Europe/Berlin";

fn parse_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|err| QaError::new(format!("Invalid timestamp '{raw}': {err}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

fn zone_instant_iso(day: Date, hh_mm: &str, tz: &TimeZone) -> Result<String, QaError> {
    let time = Time::from_str(&format!("{hh_mm}:00"))
        .map_err(|err| QaError::new(format!("Invalid time '{hh_mm}': {err}")))?;
    let dt = day.to_datetime(time);
    let zdt = tz
        .to_ambiguous_zoned_datetime(dt)
        .compatible()
        .map_err(|err| QaError::new(format!("Timezone conversion failed: {err}")))?;
    format_utc_millis(zdt.timestamp().as_millisecond())
}

fn build_run(class_id: Option<&str>, venue: &str, starts_at: &str, ends_at: &str) -> Value {
    json!({
        "delivery_type": "onsite",
        "class_id": class_id,
        "venue": venue,
        "sessions": [{ "starts_at": starts_at, "ends_at": ends_at }],
    })
}

fn build_change(
    id: Option<&str>,
    pattern: &Value,
    offsets: &[i64],
    tz: &TimeZone,
) -> Result<Value, QaError> {
    let first_day_str = pattern["first_day"]
        .as_str()
        .ok_or_else(|| QaError::new("pattern.first_day missing"))?;
    let first_day = Date::from_str(first_day_str)
        .map_err(|err| QaError::new(format!("Invalid first_day '{first_day_str}': {err}")))?;
    let start_hm = pattern["start"].as_str().expect("pattern.start");
    let end_hm = pattern["end"].as_str().expect("pattern.end");

    let mut sessions = Vec::with_capacity(offsets.len());
    for &offset in offsets {
        let day = first_day
            .checked_add(Span::new().days(offset))
            .map_err(|err| QaError::new(format!("Date offset overflow: {err}")))?;
        sessions.push(json!({
            "starts_at": zone_instant_iso(day, start_hm, tz)?,
            "ends_at": zone_instant_iso(day, end_hm, tz)?,
        }));
    }
    Ok(json!({
        "id": id,
        "pattern": pattern,
        "sessions": sessions,
    }))
}

fn build_patterned(
    class_id: Option<&str>,
    venue: &str,
    pattern: &Value,
    starts_at: &str,
    ends_at: &str,
    tz: &TimeZone,
) -> Result<Value, QaError> {
    let mut obj = build_run(class_id, venue, starts_at, ends_at)
        .as_object()
        .expect("run object")
        .clone();
    let changed = build_change(None, pattern, &[0], tz)?;
    obj.insert("pattern".to_owned(), pattern.clone());
    obj.insert("sessions".to_owned(), changed["sessions"].clone());
    Ok(Value::Object(obj))
}

async fn run_course_series_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("course_series", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let admin = random_uuid();
        let company = random_uuid();
        let outsider = random_uuid();
        let participant = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let other_template = random_uuid();
        let a = random_uuid();
        let b = random_uuid();
        let foreign = random_uuid();

        let internal = edition == "internal";
        let validator = if internal {
            ContractValidator::portal()
        } else {
            ContractValidator::academy()
        };

        let base_now = now_ms();
        let instant = |days: i64, hours: i64| -> Result<String, QaError> {
            format_utc_millis(base_now + (days * 24 + hours) * 3_600_000)
        };

        if !internal {
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "ae".repeat(20),
                issued_at: instant(-2, 0)?,
                starts_at: instant(-1, 0)?,
                expires_at: instant(4, 0)?,
                grace_until: instant(8, 0)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 20,
                    storage_bytes: 2_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let key = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &key.signing_key)?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(base_now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "select private.configure_academy_course_access({}, {}, true)",
                q(&installation),
                q(&terms.release_commit),
            ))
            .await?;
        }

        let actor_values = [&admin, &company, &outsider, &participant]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {actor_values};\n      insert into public.user_roles(user_id,role) values ({adm},'admin'), ({cmp},'client'), ({out},'client'), ({prt},'participant');\n      insert into public.organisations(id,name) values ({org},'Fictional Training'), ({oorg},'Other Fictional Training');\n      insert into public.client_organisation_memberships(user_id,organisation_id) values ({cmp},{org}), ({out},{oorg});\n      insert into public.course_templates(id,title,owner_organisation_id) values\n        ({tpl},'Fictional course',{org}), ({otpl},'Other fictional course',{oorg});\n      insert into private.course_classes(id,organisation_id,name) values\n        ({a},{org},'Class A'), ({b},{org},'Class B'), ({fgn},{oorg},'Foreign class');",
            adm = q(&admin),
            cmp = q(&company),
            out = q(&outsider),
            prt = q(&participant),
            org = q(&org),
            oorg = q(&other_org),
            tpl = q(&template),
            otpl = q(&other_template),
            a = q(&a),
            b = q(&b),
            fgn = q(&foreign),
        ))
        .await?;

        qa::takeover::takeover_company_fixture(&db, &admin, &org).await?;

        let invoke = |who: &str, endpoint: &str, args: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let path = format!("/rpc/{endpoint}");
            let stmt = format!(
                "set local request.method={}; set local request.path={};\n      select public.require_portal_access(); select public.{endpoint}({args});",
                q(method),
                q(&path),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let classes = |who: &str| {
            let who = who.to_owned();
            let org = org.clone();
            async move {
                let raw = invoke(&who, "course_series_classes", &q(&org), "GET").await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                validator.validate_path_response(
                    "/rest/v1/rpc/course_series_classes",
                    "get",
                    200,
                    &parsed,
                )?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let starts = instant(12, 0)?;
        let ends = format_utc_millis(parse_ms(&starts)? + 3_600_000)?;
        let valid = vec![
            build_run(Some(&a), "Room A", &starts, &ends),
            build_run(Some(&b), "Room B", &starts, &ends),
        ];

        let plan = |who: &str, runs: Vec<Value>, id: Option<&str>, chosen_template: &str| {
            let who = who.to_owned();
            let org = org.clone();
            let chosen_template = chosen_template.to_owned();
            let id_owned = id.map(str::to_owned);
            async move {
                let req_body = json!({
                    "p_organisation_id": org,
                    "p_template_id": chosen_template,
                    "p_time_zone": "Europe/Berlin",
                    "p_runs": runs,
                    "p_request_id": id_owned,
                });
                validator.validate_path_request(
                    "/rest/v1/rpc/plan_course_series",
                    "post",
                    &req_body,
                )?;
                let runs_json = serde_json::to_string(&runs)?;
                let args = [
                    q(&org),
                    q(&chosen_template),
                    q("Europe/Berlin"),
                    q(&runs_json),
                    match id_owned.as_deref() {
                        Some(req_id) => q(req_id),
                        None => "null".to_owned(),
                    },
                ]
                .join(",");
                let raw = invoke(&who, "plan_course_series", &args, "POST").await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                validator.validate_path_response(
                    "/rest/v1/rpc/plan_course_series",
                    "post",
                    200,
                    &parsed,
                )?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let planner = if internal { &company } else { &admin };
        assert_eq!(
            classes(planner).await?,
            json!([
                { "id": a, "name": "Class A" },
                { "id": b, "name": "Class B" },
            ])
        );
        for denied in [
            classes(&outsider).await,
            plan(&participant, valid.clone(), None, &template).await,
            plan(&outsider, valid.clone(), None, &template).await,
            plan(planner, valid.clone(), None, &other_template).await,
            plan(
                planner,
                vec![valid[0].clone(), build_run(Some(&foreign), "Other", &starts, &ends)],
                None,
                &template,
            )
            .await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        assert_eq!(
            plan(planner, valid.clone(), None, &template).await?,
            json!({ "run_ids": [], "conflicts": [] })
        );
        assert_eq!(
            plan(
                planner,
                vec![valid[0].clone(), build_run(Some(&a), "Room C", &starts, &ends)],
                None,
                &template,
            )
            .await?["conflicts"],
            json!([
                { "run_no": 1, "session_no": 1, "reason": "class" },
                { "run_no": 2, "session_no": 1, "reason": "class" },
            ])
        );
        assert_eq!(
            plan(
                planner,
                vec![valid[0].clone(), build_run(Some(&b), " room a ", &starts, &ends)],
                None,
                &template,
            )
            .await?["conflicts"],
            json!([
                { "run_no": 1, "session_no": 1, "reason": "room" },
                { "run_no": 2, "session_no": 1, "reason": "room" },
            ])
        );
        let mut doubled = valid[0].clone();
        let doubled_sessions = vec![
            valid[0]["sessions"][0].clone(),
            valid[0]["sessions"][0].clone(),
        ];
        doubled
            .as_object_mut()
            .unwrap()
            .insert("sessions".to_owned(), Value::Array(doubled_sessions));
        assert_eq!(
            plan(planner, vec![doubled, valid[1].clone()], None, &template)
                .await?["conflicts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            db.sql("select count(*) from public.course_runs").await?,
            "0"
        );

        let id = random_uuid();
        let (first, retry) = tokio::try_join!(
            plan(planner, valid.clone(), Some(&id), &template),
            plan(planner, valid.clone(), Some(&id), &template),
        )?;
        let first_run_ids: Vec<String> = first["run_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(first_run_ids.len(), 2);
        assert_eq!(retry, first);
        assert_eq!(
            db.sql(
                "select count(*) from public.course_runs where not published and archived_at is null",
            )
            .await?,
            "2"
        );
        assert_eq!(
            db.sql("select count(*) from private.course_class_assignments")
                .await?,
            "2"
        );
        assert_eq!(
            db.sql("select count(*) from public.course_enrolments")
                .await?,
            "0"
        );
        let err = plan(
            planner,
            vec![valid[0].clone(), build_run(Some(&b), "Room C", &starts, &ends)],
            Some(&id),
            &template,
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let late_conflict = plan(planner, valid.clone(), Some(&random_uuid()), &template).await?;
        assert_eq!(
            late_conflict["conflicts"],
            json!([
                { "run_no": 1, "session_no": 1, "reason": "class" },
                { "run_no": 2, "session_no": 1, "reason": "class" },
            ])
        );
        assert_eq!(late_conflict["run_ids"], json!([]));
        assert_eq!(
            db.sql("select count(*) from public.course_runs").await?,
            "2"
        );

        let extra = vec![
            build_run(None, "Room D", &starts, &ends),
            build_run(None, "Room E", &starts, &ends),
        ];
        let req_a = random_uuid();
        let req_b = random_uuid();
        let (appr_a, appr_b) = tokio::try_join!(
            plan(planner, extra.clone(), Some(&req_a), &template),
            plan(planner, extra.clone(), Some(&req_b), &template),
        )?;
        let mut counts = vec![
            appr_a["run_ids"].as_array().unwrap().len(),
            appr_b["run_ids"].as_array().unwrap().len(),
        ];
        counts.sort();
        assert_eq!(counts, vec![0, 2]);
        assert_eq!(
            db.sql("select count(*) from public.course_runs").await?,
            "4"
        );

        let tz = TimeZone::get(ZONE).map_err(|err| QaError::new(err.to_string()))?;
        let dated_pattern = |offset: i64| -> Result<Value, QaError> {
            let ts = jiff::Timestamp::from_millisecond(base_now + offset * 86_400_000)
                .map_err(|err| QaError::new(err.to_string()))?;
            let iso_date = tz.to_datetime(ts).date().to_string();
            Ok(json!({
                "first_day": iso_date,
                "days": 1,
                "start": "09:00",
                "end": "10:00",
                "weekdays": [1, 2, 3, 4, 5, 6, 7],
                "excluded_dates": "",
            }))
        };

        let find = |who: &str, course: &str| {
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let raw = invoke(&who, "course_series_for_run", &q(&course), "GET").await?;
                let parsed: Value = if raw.trim().is_empty() {
                    Value::Null
                } else {
                    serde_json::from_str(&raw)?
                };
                validator.validate_path_response(
                    "/rest/v1/rpc/course_series_for_run",
                    "get",
                    200,
                    &parsed,
                )?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let revise = |who: &str, course: &str, revision: &str, changes: Vec<Value>, confirm: bool| {
            let who = who.to_owned();
            let course = course.to_owned();
            let revision = revision.to_owned();
            async move {
                let req_body = json!({
                    "p_course_id": course,
                    "p_revision": revision,
                    "p_changes": changes,
                    "p_confirm": confirm,
                });
                validator.validate_path_request(
                    "/rest/v1/rpc/revise_course_series",
                    "post",
                    &req_body,
                )?;
                let changes_json = serde_json::to_string(&changes)?;
                let args = [
                    q(&course),
                    q(&revision),
                    q(&changes_json),
                    confirm.to_string(),
                ]
                .join(",");
                let raw = invoke(&who, "revise_course_series", &args, "POST").await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                validator.validate_path_response(
                    "/rest/v1/rpc/revise_course_series",
                    "post",
                    200,
                    &parsed,
                )?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let session_rows = |course: &str| {
            let db = db.clone();
            let stmt = format!(
                "select coalesce(jsonb_agg(to_jsonb(s) order by starts_at, id), '[]'::jsonb)\n           from public.course_sessions s where course_run_id={}",
                q(course),
            );
            async move { db.sql_json(&stmt).await }
        };

        let timeline = |who: &str, course: &str| {
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let raw = invoke(&who, "course_timeline", &q(&course), "GET").await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                validator.validate_path_response(
                    "/rest/v1/rpc/course_timeline",
                    "post",
                    200,
                    &parsed,
                )?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let series_events = |course: &str| {
            let admin = admin.clone();
            let course = course.to_owned();
            async move {
                let events = timeline(&admin, &course).await?;
                let filtered: Vec<Value> = events
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| item["kind"].as_str() == Some("series_pattern"))
                    .cloned()
                    .collect();
                Ok::<Vec<Value>, QaError>(filtered)
            }
        };

        db.sql(&format!(
            "update private.course_series_requests set organisation_id = null, time_zone = null\n       where actor_id = {} and request_id = {}",
            q(planner),
            q(&id),
        ))
        .await?;

        let standalone = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id, template_id, organisation_id)\n       values ({},{},{})",
            q(&standalone),
            q(&template),
            q(&org),
        ))
        .await?;
        assert_eq!(find(planner, &standalone).await?, Value::Null);

        let legacy = find(planner, &first_run_ids[1]).await?;
        let legacy_runs = legacy["runs"].as_array().unwrap();
        let legacy_ids: Vec<String> = legacy_runs
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(legacy_ids, first_run_ids);
        assert!(legacy_runs.iter().all(|r| r["pattern"].is_null()));
        assert_eq!(
            parse_ms(legacy_runs[0]["sessions"][0]["starts_at"].as_str().unwrap())?,
            parse_ms(&starts)?,
            "Reading an old receipt preserves the original session instant"
        );

        let legacy_edit = build_change(Some(&first_run_ids[0]), &dated_pattern(35)?, &[0], &tz)?;
        assert_eq!(
            revise(
                planner,
                &first_run_ids[0],
                legacy["revision"].as_str().unwrap(),
                vec![legacy_edit.clone()],
                true,
            )
            .await?,
            json!({ "run_ids": [first_run_ids[0]], "conflicts": [] })
        );
        let revised_legacy = find(planner, &first_run_ids[1]).await?;
        assert_eq!(revised_legacy["runs"][0]["pattern"], legacy_edit["pattern"]);
        assert_eq!(revised_legacy["runs"][1], legacy_runs[1]);

        let patterns = [dated_pattern(40)?, dated_pattern(44)?];
        let saved_planning = vec![
            build_patterned(Some(&a), "Planning room A", &patterns[0], &starts, &ends, &tz)?,
            build_patterned(Some(&b), "Planning room B", &patterns[1], &starts, &ends, &tz)?,
        ];
        let create_id = random_uuid();
        let saved = plan(planner, saved_planning.clone(), Some(&create_id), &template).await?;
        let saved_run_ids: Vec<String> = saved["run_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(saved_run_ids.len(), 2);
        let edit_id = &saved_run_ids[0];
        let sibling_id = &saved_run_ids[1];
        let snapshot = find(planner, sibling_id).await?;
        assert_eq!(snapshot["time_zone"], ZONE);
        let snap_runs = snapshot["runs"].as_array().unwrap();
        let snap_ids: Vec<String> = snap_runs
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(snap_ids, saved_run_ids);
        let snap_patterns: Vec<Value> = snap_runs.iter().map(|r| r["pattern"].clone()).collect();
        assert_eq!(snap_patterns, patterns.to_vec());
        assert!(snap_runs.iter().all(|r| r["editable"] == json!(true)));

        for denied in [find(&outsider, edit_id).await, find(&participant, edit_id).await] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        if !internal {
            let err = find(&company, edit_id).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        assert_eq!(find(&admin, edit_id).await?, snapshot);

        let ts_now = jiff::Timestamp::from_millisecond(base_now)
            .map_err(|err| QaError::new(err.to_string()))?;
        let following_year = tz.to_datetime(ts_now).year() + 1;
        let last_sunday_of = |month: i8| -> Result<String, QaError> {
            let first = jiff::civil::date(following_year, month, 1);
            let month_end = jiff::civil::date(following_year, month, first.days_in_month());
            let offset = i64::from(month_end.weekday().to_monday_one_offset() % 7);
            let sunday = month_end
                .checked_sub(Span::new().days(offset))
                .map_err(|err| QaError::new(err.to_string()))?;
            Ok(sunday.to_string())
        };
        let spring_transition = last_sunday_of(3)?;
        let autumn_transition = last_sunday_of(10)?;
        let snap_rev = snapshot["revision"].as_str().unwrap();

        for first_day in [&spring_transition, &autumn_transition] {
            let mut pat = patterns[0].as_object().unwrap().clone();
            pat.insert("first_day".to_owned(), json!(first_day));
            pat.insert("start".to_owned(), json!("02:10"));
            pat.insert("end".to_owned(), json!("03:30"));
            let ambiguous_or_missing = build_change(Some(edit_id), &Value::Object(pat), &[0], &tz)?;
            let err = revise(planner, edit_id, snap_rev, vec![ambiguous_or_missing], true)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "expected 22023, got {err}");
        }

        let day_before_spring = Date::from_str(&spring_transition)
            .map_err(|err| QaError::new(err.to_string()))?
            .checked_sub(Span::new().days(1))
            .map_err(|err| QaError::new(err.to_string()))?;
        let mut across_pat = patterns[0].as_object().unwrap().clone();
        across_pat.insert("first_day".to_owned(), json!(day_before_spring.to_string()));
        across_pat.insert("days".to_owned(), json!(2));
        let across_transition =
            build_change(Some(edit_id), &Value::Object(across_pat), &[0, 1], &tz)?;
        let t0 = parse_ms(across_transition["sessions"][0]["starts_at"].as_str().unwrap())?;
        let t1 = parse_ms(across_transition["sessions"][1]["starts_at"].as_str().unwrap())?;
        assert_ne!(t1 - t0, 86_400_000);
        assert_eq!(
            revise(planner, edit_id, snap_rev, vec![across_transition], false).await?,
            json!({ "run_ids": [], "conflicts": [] })
        );

        let before = session_rows(edit_id).await?;
        let sibling_before = session_rows(sibling_id).await?;
        let pattern_day = Date::from_str(patterns[0]["first_day"].as_str().unwrap())
            .map_err(|err| QaError::new(err.to_string()))?;
        let weekdays: Vec<i8> = [0, 1, 2]
            .into_iter()
            .map(|offset| {
                pattern_day
                    .checked_add(Span::new().days(offset))
                    .unwrap()
                    .weekday()
                    .to_monday_one_offset()
            })
            .collect();
        let excluded_day = pattern_day
            .checked_add(Span::new().days(1))
            .unwrap()
            .to_string();
        let mut extend_pat = patterns[0].as_object().unwrap().clone();
        extend_pat.insert("days".to_owned(), json!(2));
        extend_pat.insert("weekdays".to_owned(), json!(weekdays));
        extend_pat.insert("excluded_dates".to_owned(), json!(excluded_day));
        let extend = build_change(Some(edit_id), &Value::Object(extend_pat), &[0, 2], &tz)?;

        assert_eq!(
            revise(planner, edit_id, snap_rev, vec![extend.clone()], false).await?,
            json!({ "run_ids": [], "conflicts": [] })
        );
        assert_eq!(find(planner, edit_id).await?, snapshot);
        assert_eq!(session_rows(edit_id).await?, before);
        assert_eq!(series_events(edit_id).await?, Vec::<Value>::new());

        for denied in [
            timeline(&outsider, edit_id).await,
            timeline(&participant, edit_id).await,
            revise(&outsider, edit_id, snap_rev, vec![extend.clone()], true).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        let contender_pattern = dated_pattern(52)?;
        let contender = plan(
            planner,
            vec![
                build_patterned(Some(&a), "Planning room A", &contender_pattern, &starts, &ends, &tz)?,
                build_patterned(
                    Some(&b),
                    "Other planning room",
                    &dated_pattern(58)?,
                    &starts,
                    &ends,
                    &tz,
                )?,
            ],
            Some(&random_uuid()),
            &template,
        )
        .await?;
        let contender_run_ids: Vec<String> = contender["run_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(contender_run_ids.len(), 2);

        let collision = build_change(Some(edit_id), &contender_pattern, &[0], &tz)?;
        let sibling_change = build_change(Some(sibling_id), &dated_pattern(60)?, &[0], &tz)?;

        let mut bad_sibling = sibling_change.clone();
        bad_sibling["pattern"]
            .as_object_mut()
            .unwrap()
            .insert("start".to_owned(), json!("08:00"));
        let err = revise(
            planner,
            edit_id,
            snap_rev,
            vec![extend.clone(), bad_sibling],
            true,
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let err = revise(
            planner,
            edit_id,
            snap_rev,
            vec![extend.clone(), extend.clone()],
            true,
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let foreign_series_change =
            build_change(Some(&contender_run_ids[0]), &dated_pattern(61)?, &[0], &tz)?;
        let err = revise(
            planner,
            edit_id,
            snap_rev,
            vec![extend.clone(), foreign_series_change],
            true,
        )
        .await
        .expect_err("expected 22023|42501");
        assert!(
            err.matches("22023") || err.matches("42501"),
            "expected 22023|42501, got {err}"
        );

        let conflict = json!({
            "run_ids": [],
            "conflicts": [{ "run_no": 1, "session_no": 1, "reason": "class" }],
        });
        assert_eq!(
            revise(
                planner,
                edit_id,
                snap_rev,
                vec![collision.clone(), sibling_change.clone()],
                false,
            )
            .await?,
            conflict
        );
        assert_eq!(
            revise(
                planner,
                edit_id,
                snap_rev,
                vec![collision, sibling_change.clone()],
                true,
            )
            .await?,
            conflict
        );
        assert_eq!(session_rows(edit_id).await?, before);
        assert_eq!(session_rows(sibling_id).await?, sibling_before);
        assert_eq!(find(planner, edit_id).await?, snapshot);

        let edited = revise(planner, edit_id, snap_rev, vec![extend.clone()], true).await?;
        assert_eq!(edited, json!({ "run_ids": [edit_id], "conflicts": [] }));
        assert_eq!(series_events(edit_id).await?.len(), 1);
        assert_eq!(series_events(sibling_id).await?, Vec::<Value>::new());
        let after = session_rows(edit_id).await?;
        let after_arr = after.as_array().unwrap();
        let before_arr = before.as_array().unwrap();
        assert_eq!(after_arr.len(), 2);
        assert_eq!(
            after_arr[0], before_arr[0],
            "The unchanged session must retain its row and identity"
        );
        assert_eq!(
            parse_ms(after_arr[1]["starts_at"].as_str().unwrap())?,
            parse_ms(extend["sessions"][1]["starts_at"].as_str().unwrap())?,
            "The revised schedule must honour the chosen weekdays and excluded day"
        );
        assert_eq!(session_rows(sibling_id).await?, sibling_before);

        let updated = find(planner, sibling_id).await?;
        assert_ne!(updated["revision"], snapshot["revision"]);
        let updated_patterns: Vec<Value> = updated["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["pattern"].clone())
            .collect();
        assert_eq!(updated_patterns, vec![extend["pattern"].clone(), patterns[1].clone()]);

        let err = revise(planner, edit_id, snap_rev, vec![extend.clone()], true)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        assert_eq!(
            plan(planner, saved_planning, Some(&create_id), &template).await?,
            saved
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_class_assignments\n         where (course_id, class_id) in (({e},{a}),({s},{b}))",
                e = q(edit_id),
                a = q(&a),
                s = q(sibling_id),
                b = q(&b),
            ))
            .await?,
            "2"
        );

        db.sql(&format!(
            "update public.course_runs set published = true where id = {}",
            q(sibling_id),
        ))
        .await?;
        let protected_snapshot = find(planner, edit_id).await?;
        assert_eq!(protected_snapshot["runs"][1]["editable"], false);
        assert_eq!(protected_snapshot["runs"][0]["editable"], true);
        let protected_rev = protected_snapshot["revision"].as_str().unwrap();
        let err = revise(
            planner,
            edit_id,
            protected_rev,
            vec![extend, sibling_change],
            true,
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");
        assert_eq!(session_rows(edit_id).await?, after);
        assert_eq!(session_rows(sibling_id).await?, sibling_before);

        let allocated = &contender_run_ids[1];
        let allocated_sessions = session_rows(allocated).await?;
        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id, user_id, enrolled_by)\n       values ({},{},{})",
            q(allocated),
            q(&participant),
            q(planner),
        ))
        .await?;
        let allocated_series = find(planner, allocated).await?;
        assert_eq!(allocated_series["runs"][1]["editable"], false);
        let allocated_change = build_change(Some(allocated), &dated_pattern(62)?, &[0], &tz)?;
        let err = revise(
            planner,
            allocated,
            allocated_series["revision"].as_str().unwrap(),
            vec![allocated_change],
            true,
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");
        assert_eq!(session_rows(allocated).await?, allocated_sessions);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments\n                 where course_run_id = {} and user_id = {}",
                q(allocated),
                q(&participant),
            ))
            .await?,
            "1"
        );

        let sim_a = build_change(Some(edit_id), &dated_pattern(63)?, &[0], &tz)?;
        let sim_b = build_change(Some(edit_id), &dated_pattern(67)?, &[0], &tz)?;
        let (sim_res_a, sim_res_b) = tokio::join!(
            revise(planner, edit_id, protected_rev, vec![sim_a], true),
            revise(planner, edit_id, protected_rev, vec![sim_b], true),
        );
        let mut ok_count = 0_usize;
        let mut err_list = Vec::new();
        for res in [sim_res_a, sim_res_b] {
            match res {
                Ok(_) => ok_count += 1,
                Err(e) => err_list.push(e),
            }
        }
        assert_eq!(ok_count, 1);
        assert_eq!(err_list.len(), 1);
        assert!(
            err_list[0].matches("PT409"),
            "expected PT409, got {}",
            err_list[0]
        );
        assert_eq!(session_rows(sibling_id).await?, sibling_before);

        if !internal {
            let licensed_snapshot = find(planner, edit_id).await?;
            let licensed_sessions = session_rows(edit_id).await?;
            let pending = build_change(Some(edit_id), &dated_pattern(71)?, &[0], &tz)?;
            for column in ["expires_at", "grace_until"] {
                db.sql(&format!(
                    "update private.installation_verified_licence\n           set {column} = now() - interval '1 second'\n           where installation_id = {}",
                    q(&installation),
                ))
                .await?;
                let err = revise(
                    planner,
                    edit_id,
                    licensed_snapshot["revision"].as_str().unwrap(),
                    vec![pending.clone()],
                    true,
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                assert_eq!(session_rows(edit_id).await?, licensed_sessions);
                if column == "expires_at" {
                    let grace_snapshot = find(planner, edit_id).await?;
                    assert!(
                        grace_snapshot["runs"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|r| r["editable"] == json!(false))
                    );
                    let grace_sessions: Vec<Value> = grace_snapshot["runs"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| r["sessions"].clone())
                        .collect();
                    let licensed_run_sessions: Vec<Value> = licensed_snapshot["runs"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| r["sessions"].clone())
                        .collect();
                    assert_eq!(grace_sessions, licensed_run_sessions);
                    assert_eq!(series_events(edit_id).await?.len(), 2);
                } else {
                    let err_find = find(planner, edit_id).await.expect_err("expected 42501");
                    assert!(err_find.matches("42501"), "expected 42501, got {err_find}");
                    let err_tl = timeline(&admin, edit_id).await.expect_err("expected 42501");
                    assert!(err_tl.matches("42501"), "expected 42501, got {err_tl}");
                }
            }
            db.sql(&format!(
                "update private.installation_verified_licence\n         set expires_at = {}, grace_until = {}\n         where installation_id = {}",
                q(&instant(4, 0)?),
                q(&instant(8, 0)?),
                q(&installation),
            ))
            .await?;
            assert_eq!(find(planner, edit_id).await?, licensed_snapshot);
            assert_eq!(session_rows(edit_id).await?, licensed_sessions);
        }

        println!("PASS {edition}: series creation, scoped pattern revision, stale snapshots, exact session retention and atomic conflict checks");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_series() {
    if !qa::require_portal_test_mode("db_course_series") {
        return;
    }

    let selected = std::env::var("PORTAL_COURSE_SERIES_EDITION")
        .ok()
        .filter(|s| !s.is_empty());
    let list: Vec<&str> = match selected.as_deref() {
        Some(ed) => {
            assert!(
                EDITIONS.contains(&ed),
                "unexpected PORTAL_COURSE_SERIES_EDITION: {ed}"
            );
            vec![ed]
        }
        None => EDITIONS.to_vec(),
    };

    for edition in list {
        run_course_series_edition(edition)
            .await
            .expect("db_course_series failed");
    }
}
