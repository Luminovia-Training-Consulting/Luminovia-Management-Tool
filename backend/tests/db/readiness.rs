//! Ported from `scripts/readiness-db-tests.mjs`.
//! Actual PostgreSQL preparation projections and authorisation. Native Auth,
//! scanned binary delivery and browser acceptance are separate gates.

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::sync::Arc;

const ADMIN: &str = "e8000000-0000-4000-8000-000000000001";
const TEACHER: &str = "e8000000-0000-4000-8000-000000000002";
const PEER: &str = "e8000000-0000-4000-8000-000000000003";
const PARTICIPANT: &str = "e8000000-0000-4000-8000-000000000004";
const OTHER_CUSTOMER: &str = "e8000000-0000-4000-8000-000000000005";

#[derive(Clone)]
struct FileOpts {
    scope: &'static str,
    kind: &'static str,
    job: Option<String>,
    room: Option<String>,
    status: &'static str,
    name: &'static str,
}

impl Default for FileOpts {
    fn default() -> Self {
        Self {
            scope: "personal",
            kind: "contract",
            job: None,
            room: None,
            status: "clean",
            name: "Fictional preparation.pdf",
        }
    }
}

struct FileSeed {
    id: String,
    version: String,
}

struct CreateOpts {
    claimed: bool,
    prepared: bool,
    material: bool,
    teaching_outline: bool,
    contact: bool,
    configured: bool,
    requires_contract: bool,
    topics: bool,
    onsite: bool,
}

impl Default for CreateOpts {
    fn default() -> Self {
        Self {
            claimed: true,
            prepared: true,
            material: true,
            teaching_outline: true,
            contact: true,
            configured: true,
            requires_contract: true,
            topics: true,
            onsite: false,
        }
    }
}

struct CreatedCourse {
    job: String,
    run: String,
    organisation: String,
    claim: Option<String>,
    document: Option<FileSeed>,
}

fn default_settings() -> Value {
    json!({
        "materials_required": true,
        "customer_required": true,
        "contact_required": true,
        "agreement_required": true,
        "instructions_required": false,
        "instructions": "",
        "meeting_url": "https://meeting.example.invalid/fictional-room",
        "preparation_deadline": null,
    })
}

fn settings_with(overrides: Value) -> Value {
    let mut base = default_settings();
    if let (Some(base_obj), Some(over_obj)) = (base.as_object_mut(), overrides.as_object()) {
        for (k, v) in over_obj {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    base
}

fn test_check<'a>(state: &'a Value, code: &str) -> Option<&'a Value> {
    state["checks"]
        .as_array()?
        .iter()
        .find(|item| item["code"].as_str() == Some(code))
}

fn ids_of(list: &Value) -> Result<Vec<String>, QaError> {
    let arr = list
        .as_array()
        .ok_or_else(|| QaError::new("expected array for readiness list"))?;
    arr.iter()
        .map(|item| {
            item["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("missing id field"))
        })
        .collect()
}

fn utc_2039_jan_hour_iso(day_offset_1based: i64, hour: i64) -> Result<String, QaError> {
    let base: Timestamp = "2039-01-01T00:00:00Z"
        .parse()
        .map_err(|e: jiff::Error| QaError::new(e.to_string()))?;
    let ms = base.as_millisecond() + (day_offset_1based - 1) * 86_400_000 + hour * 3_600_000;
    qa::academy::format_utc_millis(ms)
}

fn is_lower_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(idx, b)| match idx {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

async fn read_readiness(
    db: &TestDatabase,
    who: &str,
    run: Option<&str>,
    aal: &str,
) -> Result<Value, QaError> {
    let arg = run.map(q).unwrap_or_default();
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.course_readiness({arg})"))
        .await?;
    let result: Value = serde_json::from_str(&raw)?;
    assert_lms_response("course_readiness", &result)?;
    Ok(result)
}

async fn snap(db: &TestDatabase, run: &str, who: &str, aal: &str) -> Result<Value, QaError> {
    let list = read_readiness(db, who, Some(run), aal).await?;
    list.as_array()
        .and_then(|arr| arr.first())
        .cloned()
        .ok_or_else(|| QaError::new(format!("expected readiness entry for run {run}")))
}

async fn receipt(name: &str, raw: Result<String, QaError>) -> Result<String, QaError> {
    let result = raw?;
    assert_lms_response(name, &Value::String(result.clone()))?;
    Ok(result)
}

async fn save_settings(
    db: &TestDatabase,
    run: &str,
    values: Value,
    version: Option<i64>,
    key: Option<String>,
    who: &str,
    aal: &str,
) -> Result<String, QaError> {
    let ver = match version {
        Some(v) => v,
        None => snap(db, run, ADMIN, "aal1").await?["settings"]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing settings.version"))?,
    };
    let req_key = key.unwrap_or_else(random_uuid);
    let values_json = serde_json::to_string(&values)?;
    receipt(
        "save_readiness_settings",
        db.actor_with_aal(
            who,
            aal,
            &format!(
                "select public.save_readiness_settings('{run}',{}::jsonb,{ver},'{req_key}')",
                q(&values_json)
            ),
        )
        .await,
    )
    .await
}

async fn confirm_sessions(
    db: &TestDatabase,
    run: &str,
    version: Option<i64>,
    key: Option<String>,
) -> Result<String, QaError> {
    let ver = match version {
        Some(v) => v,
        None => snap(db, run, ADMIN, "aal1").await?["settings"]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing settings.version"))?,
    };
    let req_key = key.unwrap_or_else(random_uuid);
    receipt(
        "confirm_course_sessions",
        db.actor_with_aal(
            ADMIN,
            "aal1",
            &format!("select public.confirm_course_sessions('{run}',{ver},'{req_key}')"),
        )
        .await,
    )
    .await
}

async fn seed_file(db: &TestDatabase, owner: &str, opts: FileOpts) -> Result<FileSeed, QaError> {
    let id = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let job_sql = opts
        .job
        .as_deref()
        .map(q)
        .unwrap_or_else(|| "null".to_owned());
    let room_sql = opts
        .room
        .as_deref()
        .map(q)
        .unwrap_or_else(|| "null".to_owned());
    db.sql(&format!(
        "insert into public.documents(id, owner_id, uploaded_by, scope, kind, job_id, room_id, original_name, mime_type, size_bytes, status, client_id)
             values ('{id}', '{owner}', '{owner}', {scope}, {kind}, {job_sql}, {room_sql}, {name}, 'application/pdf', 100, {status}, '{key}');
            insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
            values ('{version}', '{id}', '{owner}', '{key}', 1, 'readiness/{version}', {name}, 'application/pdf', 100, {status}, repeat('a', 64));
            update public.documents
            set current_version_id='{version}'
            where id = '{id}'",
        scope = q(opts.scope),
        kind = q(opts.kind),
        name = q(opts.name),
        status = q(opts.status),
    ))
    .await?;
    Ok(FileSeed { id, version })
}

struct ReadinessFixture {
    db: Arc<TestDatabase>,
    topic: String,
    day: i64,
}

impl ReadinessFixture {
    async fn create(&mut self, opts: CreateOpts) -> Result<CreatedCourse, QaError> {
        let mut sessions = Vec::with_capacity(2);
        for n in [1_i64, 2_i64] {
            sessions.push(json!({
                "starts_at": utc_2039_jan_hour_iso(self.day + n, 8)?,
                "ends_at": utc_2039_jan_hour_iso(self.day + n, 9)?,
            }));
        }
        let payload = json!({
            "title": "Fictional preparation course",
            "customer_name": "Fictional readiness organisation",
            "delivery_type": if opts.onsite { "onsite" } else { "online" },
            "location": if opts.onsite { "Fictional teaching room" } else { "" },
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 101.01,
            "total_amount": 202.02,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional accepted immutable compensation",
            "requires_contract": opts.requires_contract,
            "topic_ids": if opts.topics { vec![self.topic.clone()] } else { vec![] },
            "sessions": sessions,
        });
        self.day += 3;
        let payload_str = serde_json::to_string(&payload)?;
        let job = self
            .db
            .actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.create_job({}::jsonb)", q(&payload_str)),
            )
            .await?;
        let run = self
            .db
            .sql(&format!(
                "select course_run_id
             from public.jobs
             where id = '{job}'"
            ))
            .await?;
        self.db
            .sql(&format!(
                "update public.course_runs
                   set published= true
                   where id = '{run}'"
            ))
            .await?;
        assert_eq!(
            self.db
                .sql(&format!(
                    "select delivery_type
                 from public.course_runs
                 where id = '{run}'"
                ))
                .await?,
            if opts.onsite { "onsite" } else { "online" }
        );
        assert_eq!(
            self.db
                .sql(&format!(
                    "select venue
                       from public.course_runs
                       where id = '{run}'"
                ))
                .await?,
            if opts.onsite {
                "Fictional teaching room"
            } else {
                ""
            }
        );
        let organisation = self
            .db
            .sql(&format!(
                "select organisation_id
             from public.course_runs
             where id = '{run}'"
            ))
            .await?;
        if opts.contact {
            self.db
                .sql(&format!(
                    "insert into public.organisation_contacts(organisation_id, name, email, notes)
                 values ('{organisation}', 'Fictional private contact', 'private-contact@example.invalid', 'Fictional restricted contact note')"
                ))
                .await?;
        }
        let mut claim_id: Option<String> = None;
        if opts.claimed {
            let has_offers = self
                .db
                .sql("select to_regprocedure('public.job_offers()') is not null")
                .await?
                == "t";
            let offered_query = if has_offers {
                format!(
                    "select item ->>'terms_version'
                       from jsonb_array_elements(public.job_offers()) item
                       where item->>'id'='{job}'"
                )
            } else {
                format!(
                    "select terms_version
                       from public.jobs
                       where id = '{job}'"
                )
            };
            let offered_version = self.db.actor(TEACHER, &offered_query).await?;
            let claim_raw = self
                .db
                .actor(
                    TEACHER,
                    &format!(
                        "select public.claim_job('{job}','{}',{offered_version})",
                        random_uuid()
                    ),
                )
                .await?;
            let claim: Value = serde_json::from_str(&claim_raw)?;
            assert_eq!(claim["status"], "confirmed");
            claim_id = claim["claim_id"].as_str().map(str::to_owned);
            if opts.teaching_outline {
                let outline = seed_file(
                    &self.db,
                    TEACHER,
                    FileOpts {
                        kind: "material",
                        name: "Fictional ready fixture outline.pdf",
                        ..Default::default()
                    },
                )
                .await?;
                self.db
                    .actor(
                        TEACHER,
                        &format!(
                            "select public.save_course_teaching_outline('{run}','{}',0)",
                            outline.version
                        ),
                    )
                    .await?;
            }
            if opts.prepared {
                self.db
                    .actor(
                        TEACHER,
                        &format!("select public.confirm_course_without_exam('{run}',0)"),
                    )
                    .await?;
                let teacher_snap = snap(&self.db, &run, TEACHER, "aal1").await?;
                let prepared_days = teacher_snap["prepared_days"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected prepared_days array"))?;
                for item in prepared_days {
                    let day_val = item["day"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing prepared_days.day"))?;
                    let schedule_key = item["schedule_key"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing prepared_days.schedule_key"))?;
                    self.db
                        .actor(
                            TEACHER,
                            &format!(
                                "select public.mark_course_day_prepared('{run}','{day_val}','{schedule_key}')"
                            ),
                        )
                        .await?;
                }
            }
        }
        let document = if opts.material {
            Some(
                seed_file(
                    &self.db,
                    ADMIN,
                    FileOpts {
                        scope: "job_after",
                        kind: "material",
                        job: Some(job.clone()),
                        ..Default::default()
                    },
                )
                .await?,
            )
        } else {
            None
        };
        if opts.configured {
            save_settings(
                &self.db,
                &run,
                default_settings(),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            confirm_sessions(&self.db, &run, None, None).await?;
            if opts.claimed && opts.prepared {
                let teacher_snap = snap(&self.db, &run, TEACHER, "aal1").await?;
                let access_key = teacher_snap["access_checks"][0]["access_key"]
                    .as_str()
                    .ok_or_else(|| QaError::new("missing access_checks[0].access_key"))?;
                self.db
                    .actor(
                        TEACHER,
                        &format!(
                            "select public.set_course_access_prepared('{run}','{access_key}',true)"
                        ),
                    )
                    .await?;
            }
        }
        Ok(CreatedCourse {
            job,
            run,
            organisation,
            claim: claim_id,
            document,
        })
    }
}

#[tokio::test]
async fn db_course_readiness() {
    if !qa::require_portal_test_mode("db_course_readiness") {
        return;
    }

    with_default_test_database("course_readiness", |db| async move {
        let mut checks: usize = 0;

        db.sql(&format!(
            "insert into auth.users(id, email)
         values ('{ADMIN}', 'readiness-admin@example.invalid'),
                ('{TEACHER}', 'readiness-teacher@example.invalid'),
                ('{PEER}', 'readiness-peer@example.invalid'),
                ('{PARTICIPANT}', 'readiness-participant@example.invalid'),
                ('{OTHER_CUSTOMER}', 'readiness-client@example.invalid');
        insert into public.user_roles(user_id, role)
        values ('{ADMIN}', 'admin'),
               ('{TEACHER}', 'lecturer'),
               ('{PEER}', 'lecturer'),
               ('{PARTICIPANT}', 'participant'),
               ('{OTHER_CUSTOMER}', 'client');"
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[TEACHER, PEER], true).await?;
        let topic = random_uuid();
        db.sql(&format!(
            "insert into public.topics(id, label_de, label_en, kind)
         values ('{topic}', 'Fiktive Bereitschaft', 'Fictional readiness', 'topic');
        insert into public.lecturer_topics(user_id, topic_id, verified)
        values ('{TEACHER}', '{topic}', true),
               ('{PEER}', '{topic}', true)"
        ))
        .await?;

        // Check 1: Readiness list keeps unscheduled, overlapping and exact-cutoff courses in schedule order
        {
            let organisation = random_uuid();
            let template = random_uuid();
            let empty = random_uuid();
            let historic = random_uuid();
            let boundary = random_uuid();
            let overlap = random_uuid();
            let upcoming = random_uuid();
            let archived = random_uuid();
            let claims_json = json!({
                "sub": ADMIN,
                "aal": "aal1",
                "role": "authenticated",
            })
            .to_string();
            let lists = db
                .sql_json(&format!(
                    "begin;
            insert into public.organisations(id,name) values ('{organisation}','Fictional readiness dates');
            insert into public.course_templates(id,title,syllabus) values ('{template}','Readiness dates','Date boundaries');
            insert into public.course_runs(id,template_id,organisation_id)
              select id,'{template}','{organisation}' from unnest(array[
                '{empty}','{historic}','{boundary}','{overlap}','{upcoming}','{archived}']::uuid[]) id;
            update public.course_runs set archived_at=now() where id='{archived}';
            insert into public.course_sessions(course_run_id,starts_at,ends_at) values
              ('{historic}',now()-interval '31 days',now()-interval '30 days 1 second'),
              ('{boundary}',now()-interval '31 days',now()-interval '30 days'),
              ('{overlap}',now()-interval '40 days',now()-interval '29 days'),
              ('{overlap}',now()-interval '32 days',now()-interval '31 days'),
              ('{upcoming}',now()+interval '1 day',now()+interval '2 days');
            insert into private.course_readiness_settings(course_run_id,instructions)
              values ('{upcoming}',repeat('Fictional details. ',500));
            set local role authenticated;
            set local request.jwt.claims={};
            select jsonb_build_object('full', public.course_readiness(),
              'compact', public.course_readiness_overview(false), 'past', public.course_readiness_overview(true));
            rollback;",
                    q(&claims_json)
                ))
                .await?;
            assert_eq!(
                ids_of(&lists["full"])?,
                vec![empty.clone(), overlap.clone(), boundary.clone(), upcoming.clone()]
            );
            assert_eq!(ids_of(&lists["past"])?, ids_of(&lists["full"])?);
            assert_eq!(ids_of(&lists["compact"])?, vec![empty, upcoming]);
            assert_lms_response("course_readiness_overview", &lists["compact"])?;
            let past_cards = lists["past"]
                .as_array()
                .ok_or_else(|| QaError::new("expected lists.past array"))?;
            let full_cards = lists["full"]
                .as_array()
                .ok_or_else(|| QaError::new("expected lists.full array"))?;
            for card in past_cards {
                let detail = full_cards
                    .iter()
                    .find(|d| d["id"] == card["id"])
                    .ok_or_else(|| QaError::new("missing matching detail card"))?;
                assert_eq!(card["status"], detail["status"]);
                assert_eq!(card["percentage"], detail["percentage"]);
                assert_eq!(card["applicable_count"], detail["applicable_count"]);
                assert_eq!(card["completed_count"], detail["completed_count"]);
                assert_eq!(card["is_mine"], json!(false));
                let card_checks = card["checks"].clone();
                let detail_checks: Vec<Value> = detail["checks"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected detail.checks array"))?
                    .iter()
                    .map(|c| {
                        json!({
                            "code": c["code"],
                            "applicable": c["applicable"],
                            "complete": c["complete"],
                            "responsible": c["responsible"],
                        })
                    })
                    .collect();
                assert_eq!(card_checks, Value::Array(detail_checks));
                for field in [
                    "settings",
                    "meeting_url",
                    "tasks",
                    "documents",
                    "jobs",
                    "lecturers",
                    "prepared_days",
                ] {
                    assert!(card.get(field).is_none(), "expected {field} absent");
                }
            }
            assert!(
                serde_json::to_string(&lists["past"])?.len()
                    < serde_json::to_string(&lists["full"])?.len() / 3
            );
            checks += 1;
            println!("PASS Readiness list keeps unscheduled, overlapping and exact-cutoff courses in schedule order");
        }

        for who in [TEACHER, PEER] {
            let contract_file = seed_file(&db, who, FileOpts::default()).await?;
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!(
                    "select public.register_executed_contract('{who}','Fictional executed agreement','{}','2020-01-01',null,'master',null,'{}')",
                    contract_file.version,
                    random_uuid()
                ),
            )
            .await?;
        }

        let mut fx = ReadinessFixture {
            db: db.clone(),
            topic: topic.clone(),
            day: 1,
        };

        // Check 2: Dashboard reads the exact current assignment's first outstanding readiness check
        {
            let created = fx
                .create(CreateOpts {
                    prepared: false,
                    configured: false,
                    ..Default::default()
                })
                .await?;
            let job = created.job;
            let run = created.run;
            let claim = created
                .claim
                .ok_or_else(|| QaError::new("expected claim id"))?;
            let next = |who: &str, selected: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let selected = selected.to_owned();
                async move {
                    db.actor_json(
                        &who,
                        &format!(
                            "select coalesce(public.dashboard_next_course_preparation({}),'null'::jsonb)",
                            q(&selected)
                        ),
                    )
                    .await
                }
            };
            let teacher_snap = snap(&db, &run, TEACHER, "aal1").await?;
            let incomplete: Vec<&Value> = teacher_snap["checks"]
                .as_array()
                .ok_or_else(|| QaError::new("expected checks array"))?
                .iter()
                .filter(|c| c["applicable"] == json!(true) && c["complete"] == json!(false))
                .collect();
            let first = incomplete
                .iter()
                .copied()
                .find(|c| c["blocking"] == json!(true))
                .or_else(|| incomplete.first().copied())
                .ok_or_else(|| QaError::new("expected an incomplete check"))?;
            assert_eq!(
                next(TEACHER, &job).await?,
                json!({
                    "id": run,
                    "step": {
                        "code": first["code"],
                        "responsible": first["responsible"],
                    }
                })
            );
            assert_eq!(next(PEER, &job).await?, Value::Null);
            assert_eq!(next(ADMIN, &job).await?, Value::Null);
            assert_eq!(next(TEACHER, &random_uuid()).await?, Value::Null);
            let ready = fx.create(CreateOpts::default()).await?;
            assert_eq!(
                next(TEACHER, &ready.job).await?,
                json!({ "id": ready.run, "step": null })
            );
            db.sql(&format!(
                "update public.assignment_sessions set released_at=now() where claim_id={}",
                q(&claim)
            ))
            .await?;
            assert_eq!(next(TEACHER, &job).await?, Value::Null);
            checks += 1;
            println!("PASS Dashboard reads the exact current assignment's first outstanding readiness check");
        }

        // Check 3: Mandatory defaults never mark an unassigned or unconfirmed course ready
        {
            let created = fx
                .create(CreateOpts {
                    claimed: false,
                    configured: false,
                    material: false,
                    contact: false,
                    ..Default::default()
                })
                .await?;
            let run = created.run;
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(state["status"], "blocked");
            assert!(
                state["percentage"]
                    .as_f64()
                    .ok_or_else(|| QaError::new("expected percentage"))?
                    < 100.0
            );
            let applicable_codes: Vec<&str> = state["checks"]
                .as_array()
                .ok_or_else(|| QaError::new("expected checks array"))?
                .iter()
                .filter(|item| item["applicable"] == json!(true))
                .filter_map(|item| item["code"].as_str())
                .collect();
            assert_eq!(
                applicable_codes,
                vec!["exam", "delivery", "sessions", "contact"]
            );
            assert_eq!(
                test_check(&state, "delivery").ok_or_else(|| QaError::new("missing delivery"))?
                    ["complete"],
                json!(false)
            );
            assert_eq!(state["settings"]["version"], 0);
            let err = snap(&db, &run, PEER, "aal1")
                .await
                .expect_err("expected 42501 for peer");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(read_readiness(&db, PEER, None, "aal1").await?, json!([]));
            let err = read_readiness(&db, PARTICIPANT, Some(&run), "aal1")
                .await
                .expect_err("expected 42501 for participant");
            assert!(err.matches("42501"), "{err}");
            checks += 1;
            println!("PASS Mandatory defaults never mark an unassigned or unconfirmed course ready");
        }

        // Check 4: Confirmed complete course reaches derived 100% with immutable accepted compensation
        {
            let created = fx
                .create(CreateOpts {
                    teaching_outline: false,
                    ..Default::default()
                })
                .await?;
            let run = created.run;
            let claim = created
                .claim
                .ok_or_else(|| QaError::new("expected claim id"))?;
            let before = db
                .sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id='{claim}'"
                ))
                .await?;
            let missing_outline = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(
                test_check(&missing_outline, "teaching_outline")
                    .ok_or_else(|| QaError::new("missing teaching_outline"))?["complete"],
                json!(false)
            );
            assert!(
                missing_outline["percentage"]
                    .as_f64()
                    .ok_or_else(|| QaError::new("expected percentage"))?
                    < 100.0
            );
            assert_eq!(missing_outline["teaching_outlines"][0]["document"], Value::Null);
            let outline = seed_file(
                &db,
                TEACHER,
                FileOpts {
                    kind: "material",
                    name: "Fictional teaching outline.pdf",
                    ..Default::default()
                },
            )
            .await?;
            let replacement = seed_file(
                &db,
                TEACHER,
                FileOpts {
                    kind: "material",
                    name: "Updated fictional outline.pdf",
                    ..Default::default()
                },
            )
            .await?;
            let foreign = seed_file(
                &db,
                PEER,
                FileOpts {
                    kind: "material",
                    ..Default::default()
                },
            )
            .await?;
            let rejected = seed_file(
                &db,
                TEACHER,
                FileOpts {
                    kind: "material",
                    status: "rejected",
                    ..Default::default()
                },
            )
            .await?;
            let save_outline = |who: &str, version: &str, revision: i64| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                let version = version.to_owned();
                async move {
                    db.actor(
                        &who,
                        &format!(
                            "select public.save_course_teaching_outline('{run}','{version}',{revision})"
                        ),
                    )
                    .await
                }
            };
            let read_outline = |who: &str, version: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                let version = version.to_owned();
                async move {
                    db.actor(
                        &who,
                        &format!("select public.course_teaching_outline_access('{run}','{version}')"),
                    )
                    .await
                }
            };
            for denied in [
                save_outline(PEER, &foreign.version, 0).await,
                save_outline(TEACHER, &foreign.version, 0).await,
                save_outline(TEACHER, &rejected.version, 0).await,
                save_outline(ADMIN, &outline.version, 0).await,
            ] {
                let err = denied.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(save_outline(TEACHER, &outline.version, 0).await?, "1");
            assert_eq!(save_outline(TEACHER, &outline.version, 0).await?, "1");
            let err = save_outline(TEACHER, &replacement.version, 0)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            let metadata: Value =
                serde_json::from_str(&read_outline(ADMIN, &outline.version).await?)?;
            assert_eq!(metadata["version_id"], outline.version);
            assert_eq!(metadata["name"], "Fictional teaching outline.pdf");
            assert!(metadata.get("object_path").is_none());
            for denied in [
                read_outline(PEER, &outline.version).await,
                read_outline(PARTICIPANT, &outline.version).await,
            ] {
                let err = denied.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(save_outline(TEACHER, &replacement.version, 1).await?, "2");
            let err = read_outline(ADMIN, &outline.version)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let updated_meta: Value =
                serde_json::from_str(&read_outline(TEACHER, &replacement.version).await?)?;
            assert_eq!(updated_meta["name"], "Updated fictional outline.pdf");
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(
                test_check(&state, "teaching_outline")
                    .ok_or_else(|| QaError::new("missing teaching_outline"))?["complete"],
                json!(true)
            );
            assert_eq!(state["status"], "ready");
            assert_eq!(state["percentage"].as_f64(), Some(100.0));
            let applicable_len = state["checks"]
                .as_array()
                .ok_or_else(|| QaError::new("expected checks array"))?
                .iter()
                .filter(|c| c["applicable"] == json!(true))
                .count();
            assert_eq!(
                Some(applicable_len as i64),
                state["applicable_count"].as_i64()
            );
            let taught = snap(&db, &run, TEACHER, "aal1").await?;
            assert_eq!(taught["can_manage"], json!(false));
            assert_eq!(taught["can_acknowledge"], json!(true));
            assert_eq!(taught["responsible_people"], json!([]));
            assert!(test_check(&taught, "agreement").is_none());
            assert!(test_check(&state, "agreement").is_none());
            let people: Vec<(&str, Option<Value>)> = state["responsible_people"]
                .as_array()
                .ok_or_else(|| QaError::new("expected responsible_people array"))?
                .iter()
                .map(|p| {
                    (
                        p["id"].as_str().unwrap_or(""),
                        p.get("acknowledged").cloned(),
                    )
                })
                .collect();
            assert_eq!(
                people,
                vec![(TEACHER, Some(json!(false))), (ADMIN, None)]
            );
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(c) from public.job_claims c where id='{claim}'"
                ))
                .await?,
                before
            );
            checks += 1;
            println!("PASS Confirmed complete course reaches derived 100% with immutable accepted compensation");
        }

        // Check 5: Online meeting and physical venue apply according to actual delivery mode
        {
            let online = fx.create(CreateOpts::default()).await?;
            save_settings(
                &db,
                &online.run,
                settings_with(json!({ "meeting_url": "" })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            assert_eq!(
                test_check(&snap(&db, &online.run, ADMIN, "aal1").await?, "delivery")
                    .ok_or_else(|| QaError::new("missing delivery"))?["complete"],
                json!(false)
            );
            let onsite = fx
                .create(CreateOpts {
                    onsite: true,
                    ..Default::default()
                })
                .await?;
            save_settings(
                &db,
                &onsite.run,
                settings_with(json!({ "meeting_url": "" })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            assert_eq!(
                test_check(&snap(&db, &onsite.run, ADMIN, "aal1").await?, "delivery")
                    .ok_or_else(|| QaError::new("missing delivery"))?["complete"],
                json!(true)
            );
            db.sql(&format!(
                "update public.course_runs set venue='' where id='{}'",
                onsite.run
            ))
            .await?;
            assert_eq!(
                test_check(&snap(&db, &onsite.run, ADMIN, "aal1").await?, "delivery")
                    .ok_or_else(|| QaError::new("missing delivery"))?["complete"],
                json!(false)
            );
            for bad_url in [
                "javascript:alert(1)",
                "https://user:password@example.invalid/",
                "https://?missing-host",
                "https://meeting.example.invalid:99999/",
            ] {
                let err = save_settings(
                    &db,
                    &online.run,
                    settings_with(json!({ "meeting_url": bad_url })),
                    None,
                    None,
                    ADMIN,
                    "aal1",
                )
                .await
                .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
            }
            db.sql(&format!(
                "update public.course_runs set venue='https://?missing-host' where id='{}'",
                online.run
            ))
            .await?;
            assert_eq!(
                test_check(&snap(&db, &online.run, ADMIN, "aal1").await?, "delivery")
                    .ok_or_else(|| QaError::new("missing delivery"))?["complete"],
                json!(false)
            );
            checks += 1;
            println!("PASS Online meeting and physical venue apply according to actual delivery mode");
        }

        // Check 6: Qualification changes do not add a course-start step to an accepted assignment
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.verify_lecturer_topic('{TEACHER}','{topic}',false,null)"),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!(
                    "select public.verify_lecturer_topic('{TEACHER}','{topic}',true,'2038-01-01')"
                ),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.verify_lecturer_topic('{TEACHER}','{topic}',true,null)"),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            db.actor(
                TEACHER,
                &format!(
                    "delete from public.lecturer_topics where user_id='{TEACHER}' and topic_id='{topic}'"
                ),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            db.actor(
                TEACHER,
                &format!(
                    "insert into public.lecturer_topics(user_id,topic_id) values('{TEACHER}','{topic}')"
                ),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            checks += 1;
            println!("PASS Qualification changes do not add a course-start step to an accepted assignment");
        }

        // Check 7: Accepted course readiness excludes agreement validity and private contracts
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let contract = db
                .sql(&format!(
                    "select id from public.contracts where user_id='{TEACHER}' order by version desc limit 1"
                ))
                .await?;
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.set_contract_status('{contract}','expired')"),
            )
            .await?;
            let state = snap(&db, &run, TEACHER, "aal1").await?;
            assert!(test_check(&state, "agreement").is_none());
            let serialized = serde_json::to_string(&state)?;
            assert!(!serialized.contains(&contract));
            assert!(!serialized.contains("document_sha256"));
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.set_contract_status('{contract}','active')"),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["status"], "ready");
            checks += 1;
            println!("PASS Accepted course readiness excludes agreement validity and private contracts");
        }

        // Check 8: The document list requires a clean current file accessible to the assigned lecturer
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let job = created.job;
            let document = created
                .document
                .ok_or_else(|| QaError::new("expected material document"))?;
            db.sql(&format!(
                "update public.documents set status='quarantined' where id='{}'",
                document.id
            ))
            .await?;
            assert!(
                snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            let unrelated = seed_file(
                &db,
                ADMIN,
                FileOpts {
                    kind: "cv",
                    name: "Fictional confidential CV.pdf",
                    ..Default::default()
                },
            )
            .await?;
            assert!(
                snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            db.sql(&format!(
                "update public.documents set status='clean' where id='{}';update public.document_versions set status='scan_error' where id='{}'",
                document.id, document.version
            ))
            .await?;
            assert!(
                snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            db.sql(&format!(
                "update public.document_versions set status='clean' where id='{}'",
                document.version
            ))
            .await?;
            assert!(
                !snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            let state = snap(&db, &run, TEACHER, "aal1").await?;
            assert!(!serde_json::to_string(&state)?.contains("confidential CV"));
            assert!(
                state["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .iter()
                    .any(|d| d["id"] == document.id)
            );
            let room = db
                .sql(&format!(
                    "select id from public.chat_rooms where job_id='{job}'"
                ))
                .await?;
            let room_document = seed_file(
                &db,
                TEACHER,
                FileOpts {
                    scope: "room",
                    kind: "chat",
                    room: Some(room.clone()),
                    ..Default::default()
                },
            )
            .await?;
            // Guard the list's actual ACL entry point against unrelated records.
            // This detects the former broad scan without a machine-dependent timing test.
            let claims_json = json!({
                "sub": TEACHER,
                "aal": "aal1",
                "role": "authenticated",
            })
            .to_string();
            let documents = db
                .sql_json(&format!(
                    "begin;
                 alter function private.can_access_document(uuid) rename to readiness_test_document_acl;
                 create function private.can_access_document(p_id uuid) returns boolean
                 language plpgsql stable security definer set search_path='' as $$
                 begin
                   if p_id = '{}' then
                     raise exception 'Readiness evaluated an unrelated private document';
                   end if;
                   return private.readiness_test_document_acl(p_id);
                 end;$$;
                 set local role authenticated;
                 set local request.jwt.claims={};
                 select course->'documents' from jsonb_array_elements(public.course_readiness()) course where course->>'id'='{run}';
                 rollback;",
                    unrelated.id,
                    q(&claims_json)
                ))
                .await?;
            assert_eq!(ids_of(&documents)?, vec![room_document.id, document.id.clone()]);
            db.sql(&format!(
                "update public.documents set deleted_at=now() where id='{}'",
                document.id
            ))
            .await?;
            assert!(
                !snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id='{room}' and user_id='{TEACHER}'"
            ))
            .await?;
            assert!(
                snap(&db, &run, TEACHER, "aal1").await?["documents"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected documents array"))?
                    .is_empty()
            );
            checks += 1;
            println!("PASS The document list requires a clean current file accessible to the assigned lecturer");
        }

        // Check 9: Preparation follows only still-allocated current intervals
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let claim = created
                .claim
                .ok_or_else(|| QaError::new("expected claim id"))?;
            let original_len = snap(&db, &run, ADMIN, "aal1").await?["prepared_days"]
                .as_array()
                .ok_or_else(|| QaError::new("expected prepared_days array"))?
                .len();
            let interval = db
                .sql(&format!(
                    "select id from public.assignment_sessions where claim_id='{claim}' order by starts_at limit 1"
                ))
                .await?;
            db.sql(&format!(
                "update public.assignment_sessions set released_at=now() where id='{interval}'"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["prepared_days"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected prepared_days array"))?
                    .len(),
                original_len - 1
            );
            db.sql(&format!(
                "update public.assignment_sessions set released_at=null,ends_at=ends_at+interval '1 minute' where id='{interval}'"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["prepared_days"][0]["prepared"],
                json!(false)
            );
            checks += 1;
            println!("PASS Preparation follows only still-allocated current intervals");
        }

        // Check 10: Schedule confirmation is versioned and automatically invalidated by changed source intervals
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let before = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(before["settings"]["sessions_confirmed"], json!(true));
            db.sql(&format!(
                "update public.course_sessions set ends_at=ends_at+interval '1 minute' where course_run_id='{run}'"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["settings"]["sessions_confirmed"],
                json!(false)
            );
            let before_ver = before["settings"]["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected settings.version"))?;
            let err = confirm_sessions(&db, &run, Some(before_ver - 1), None)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            confirm_sessions(&db, &run, None, None).await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["settings"]["sessions_confirmed"],
                json!(false),
                "A schedule cannot pass the check while the teaching allocation has different times"
            );
            db.sql(&format!(
                "
              update public.job_sessions slot set ends_at = session.ends_at
                from public.course_sessions session where slot.course_session_id = session.id and session.course_run_id = '{run}';
              update public.assignment_sessions slot set ends_at = session.ends_at
                from public.course_sessions session where session.course_run_id = '{run}'
                and slot.starts_at = session.starts_at;
            "
            ))
            .await?;
            confirm_sessions(&db, &run, None, None).await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["settings"]["sessions_confirmed"],
                json!(true)
            );
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "access")
                    .ok_or_else(|| QaError::new("missing access check"))?["complete"],
                json!(false),
                "A changed schedule needs a current access confirmation"
            );
            checks += 1;
            println!("PASS Schedule confirmation is versioned and automatically invalidated by changed source intervals");
        }

        // Check 11: Settings retries are idempotent while stale/concurrent decisions fail closed
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let current = snap(&db, &run, ADMIN, "aal1").await?;
            let version = current["settings"]["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected settings.version"))?;
            let key = random_uuid();
            let count: i64 = db
                .sql(&format!(
                    "select count(*) from private.course_readiness_events where course_run_id='{run}'"
                ))
                .await?
                .parse()
                .map_err(|e: std::num::ParseIntError| QaError::new(e.to_string()))?;
            let (r1, r2, r3, r4) = tokio::join!(
                save_settings(&db, &run, default_settings(), Some(version), Some(key.clone()), ADMIN, "aal1"),
                save_settings(&db, &run, default_settings(), Some(version), Some(key.clone()), ADMIN, "aal1"),
                save_settings(&db, &run, default_settings(), Some(version), Some(key.clone()), ADMIN, "aal1"),
                save_settings(&db, &run, default_settings(), Some(version), Some(key.clone()), ADMIN, "aal1"),
            );
            r1?;
            r2?;
            r3?;
            r4?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["settings"]["version"],
                json!(version + 1)
            );
            let after_count: i64 = db
                .sql(&format!(
                    "select count(*) from private.course_readiness_events where course_run_id='{run}'"
                ))
                .await?
                .parse()
                .map_err(|e: std::num::ParseIntError| QaError::new(e.to_string()))?;
            assert_eq!(after_count, count + 1);
            let err = save_settings(
                &db,
                &run,
                settings_with(json!({ "instructions": "different" })),
                Some(version),
                Some(key),
                ADMIN,
                "aal1",
            )
            .await
            .expect_err("expected retry conflict");
            assert!(err.matches("retry conflict"), "{err}");
            let next = snap(&db, &run, ADMIN, "aal1").await?["settings"]["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected settings.version"))?;
            let (a1, a2) = tokio::join!(
                save_settings(
                    &db,
                    &run,
                    settings_with(json!({ "instructions": "Choice one" })),
                    Some(next),
                    None,
                    ADMIN,
                    "aal1"
                ),
                save_settings(
                    &db,
                    &run,
                    settings_with(json!({ "instructions": "Choice two" })),
                    Some(next),
                    None,
                    ADMIN,
                    "aal1"
                ),
            );
            let attempts = [a1, a2];
            assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
            let conflicts: Vec<&QaError> =
                attempts.iter().filter_map(|r| r.as_ref().err()).collect();
            assert_eq!(conflicts.len(), 1);
            assert!(conflicts[0].matches("PT409"), "{}", conflicts[0]);
            checks += 1;
            println!("PASS Settings retries are idempotent while stale/concurrent decisions fail closed");
        }

        // Check 12: Legacy acknowledgements remain versioned but cannot confirm today's preparation
        {
            let created = fx
                .create(CreateOpts {
                    prepared: false,
                    ..Default::default()
                })
                .await?;
            let run = created.run;
            save_settings(
                &db,
                &run,
                settings_with(json!({
                    "instructions_required": true,
                    "instructions": "Fictional required safety instructions",
                })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(
                test_check(&state, "instructions")
                    .ok_or_else(|| QaError::new("missing instructions"))?["complete"],
                json!(false)
            );
            let version = state["settings"]["instruction_version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected instruction_version"))?;
            let key = random_uuid();
            let ack = |who: &str, v: i64, k: String| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                async move {
                    receipt(
                        "acknowledge_course_instructions",
                        db.actor(
                            &who,
                            &format!("select public.acknowledge_course_instructions('{run}',{v},'{k}')"),
                        )
                        .await,
                    )
                    .await
                }
            };
            for denied in [
                ack(PEER, version, key.clone()).await,
                ack(ADMIN, version, key.clone()).await,
            ] {
                let err = denied.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let first = ack(TEACHER, version, key.clone()).await?;
            assert_eq!(ack(TEACHER, version, key.clone()).await?, first);
            assert_eq!(ack(TEACHER, version, random_uuid()).await?, first);
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "instructions")
                    .ok_or_else(|| QaError::new("missing instructions"))?["complete"],
                json!(false)
            );
            save_settings(
                &db,
                &run,
                settings_with(json!({
                    "instructions_required": true,
                    "instructions": "Fictional changed instructions",
                })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            let err = ack(TEACHER, version, random_uuid())
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "instructions")
                    .ok_or_else(|| QaError::new("missing instructions"))?["complete"],
                json!(false)
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_instruction_receipts where course_run_id='{run}'"
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Legacy acknowledgements remain versioned but cannot confirm today's preparation");
        }

        // Check 13: Tasks enforce assignee/management permission and retain correction history
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let values = json!({
                "title": "Fictional prepare material",
                "responsible_user_id": TEACHER,
                "required": true,
                "due_at": null,
                "archived": false,
            });
            let values_str = serde_json::to_string(&values)?;
            let create_task = |who: &str, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let aal = aal.to_owned();
                let run = run.clone();
                let values_str = values_str.clone();
                async move {
                    receipt(
                        "save_readiness_task",
                        db.actor_with_aal(
                            &who,
                            &aal,
                            &format!(
                                "select public.save_readiness_task('{run}',null,{},0,'{}')",
                                q(&values_str),
                                random_uuid()
                            ),
                        )
                        .await,
                    )
                    .await
                }
            };
            let err = create_task(TEACHER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let task = create_task(ADMIN, "aal1").await?;
            for task_id in ["null".to_owned(), q(&task)] {
                let err = db
                    .actor(
                        ADMIN,
                        &format!(
                            "select public.save_readiness_task('{run}',{task_id},{},4,'{}')",
                            q(&values_str),
                            random_uuid()
                        ),
                    )
                    .await
                    .expect_err("expected PT409");
                assert!(err.matches("PT409"), "{err}");
            }
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(state["tasks"][0]["completed_at"], Value::Null);
            let complete = |who: &str, version: i64, decision: bool| {
                let db = db.clone();
                let who = who.to_owned();
                let task = task.clone();
                async move {
                    receipt(
                        "complete_readiness_task",
                        db.actor(
                            &who,
                            &format!(
                                "select public.complete_readiness_task('{task}',{decision},{version},'{}')",
                                random_uuid()
                            ),
                        )
                        .await,
                    )
                    .await
                }
            };
            let err = complete(PEER, 1, true).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            complete(TEACHER, 1, true).await?;
            assert!(
                snap(&db, &run, ADMIN, "aal1").await?["tasks"][0]["completed_at"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            let err = complete(TEACHER, 1, true).await.expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            complete(TEACHER, 2, false).await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["tasks"][0]["completed_at"],
                Value::Null
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_readiness_events where course_run_id='{run}' and action='task_completed'"
                ))
                .await?,
                "2"
            );
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            let row_version = state["tasks"][0]["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("expected tasks[0].version"))?;
            let mut archived_values = values.clone();
            archived_values["archived"] = json!(true);
            let archived_str = serde_json::to_string(&archived_values)?;
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!(
                    "select public.save_readiness_task('{run}','{task}',{},{row_version},'{}')",
                    q(&archived_str),
                    random_uuid()
                ),
            )
            .await?;
            assert_eq!(snap(&db, &run, ADMIN, "aal1").await?["tasks"], json!([]));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_readiness_tasks where id='{task}'"
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Tasks enforce assignee/management permission and retain correction history");
        }

        // Check 14: Exact company sees only its operations and private contacts never leak
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let organisation = created.organisation;
            let state = snap(&db, &run, TEACHER, "aal1").await?;
            assert_eq!(
                test_check(&state, "contact")
                    .ok_or_else(|| QaError::new("missing contact"))?["complete"],
                json!(true)
            );
            let state_str = serde_json::to_string(&state)?;
            assert!(!state_str.contains("private-contact@example.invalid"));
            assert!(!state_str.contains("restricted contact note"));
            let err = snap(&db, &run, OTHER_CUSTOMER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let change_membership = |id: &str, remove: bool| {
                let db = db.clone();
                let id = id.to_owned();
                async move {
                    db.actor_with_aal(
                        ADMIN,
                        "aal1",
                        &format!(
                            "select public.manage_client_organisation('{OTHER_CUSTOMER}','{id}',{remove})"
                        ),
                    )
                    .await
                }
            };
            change_membership(&organisation, false).await?;
            let company = snap(&db, &run, OTHER_CUSTOMER, "aal1").await?;
            assert_eq!(company["company_preparation"], json!(true));
            let company_codes: Vec<&str> = company["checks"]
                .as_array()
                .ok_or_else(|| QaError::new("expected checks array"))?
                .iter()
                .filter_map(|item| item["code"].as_str())
                .collect();
            assert_eq!(company_codes, vec!["delivery", "contact"]);
            let contact_href = |id: &str| format!("/client?company={id}#company-dispatch");
            assert_eq!(
                test_check(&company, "contact")
                    .ok_or_else(|| QaError::new("missing contact"))?["href"],
                json!(contact_href(&organisation))
            );
            let other_organisation = random_uuid();
            let other_run = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values
                ('{other_organisation}','Fictional second readiness company');
                insert into public.course_runs(id,template_id,organisation_id,published)
                  select '{other_run}',template_id,'{other_organisation}',true
                  from public.course_runs where id='{run}';"
            ))
            .await?;
            let err = snap(&db, &other_run, OTHER_CUSTOMER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            change_membership(&other_organisation, false).await?;
            // Business memberships can coexist. Internal LMS access requires one active company.
            for denied in [
                snap(&db, &run, OTHER_CUSTOMER, "aal1").await,
                snap(&db, &other_run, OTHER_CUSTOMER, "aal1").await,
            ] {
                let err = denied.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            change_membership(&organisation, true).await?;
            let other_snap = snap(&db, &other_run, OTHER_CUSTOMER, "aal1").await?;
            let other_contact = test_check(&other_snap, "contact")
                .ok_or_else(|| QaError::new("missing other contact"))?;
            assert_eq!(other_contact["complete"], json!(false));
            assert_eq!(other_contact["href"], json!(contact_href(&other_organisation)));
            let err = snap(&db, &run, OTHER_CUSTOMER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            change_membership(&other_organisation, true).await?;
            change_membership(&organisation, false).await?;
            let restored_snap = snap(&db, &run, OTHER_CUSTOMER, "aal1").await?;
            assert_eq!(
                test_check(&restored_snap, "contact")
                    .ok_or_else(|| QaError::new("missing contact"))?["href"],
                json!(contact_href(&organisation))
            );
            assert!(company.get("teaching_outlines").is_none());
            for field in ["lecturers", "tasks", "jobs", "documents"] {
                assert_eq!(company[field], json!([]));
            }
            assert_eq!(company["settings"]["instructions"], "");
            assert_eq!(company["meeting_url"], "");
            assert!(
                !serde_json::to_string(&company)?.contains("private-contact@example.invalid")
            );
            db.sql(&format!(
                "update public.organisation_contacts set archived_at=now() where organisation_id='{organisation}'"
            ))
            .await?;
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "contact")
                    .ok_or_else(|| QaError::new("missing contact"))?["complete"],
                json!(false)
            );
            db.sql(&format!(
                "update public.organisations set archived_at=now() where id='{organisation}'"
            ))
            .await?;
            let err = snap(&db, &run, OTHER_CUSTOMER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            checks += 1;
            println!("PASS Exact company sees only its operations and private contacts never leak");
        }

        // Check 15: The current student paper or authored written exam completes the exam decision
        {
            let created = fx
                .create(CreateOpts {
                    prepared: false,
                    ..Default::default()
                })
                .await?;
            let run = created.run;
            let confirm_no_exam = |v: i64| {
                let db = db.clone();
                let run = run.clone();
                async move {
                    db.actor(
                        TEACHER,
                        &format!("select public.confirm_course_without_exam('{run}',{v})"),
                    )
                    .await
                }
            };
            let paper = seed_file(
                &db,
                TEACHER,
                FileOpts {
                    kind: "material",
                    ..Default::default()
                },
            )
            .await?;
            let link = random_uuid();
            db.sql(&format!(
                "insert into private.course_exam_settings(run_id,required,version) values ('{run}',true,1);
                insert into private.course_exam_documents(id,run_id,version_id,audience,created_by)
                values ('{link}','{run}','{}','exam_staff','{TEACHER}')",
                paper.version
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["exam_decision"]["state"],
                "required"
            );
            db.sql(&format!(
                "update private.course_exam_documents set audience='students' where id='{link}'"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["exam_decision"]["state"],
                "prepared"
            );
            db.sql(&format!(
                "update private.course_exam_documents set removed_at=now() where id='{link}'"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["exam_decision"]["state"],
                "required"
            );
            db.sql(&format!(
                "update private.course_exam_settings set required=false,version=2 where run_id='{run}'"
            ))
            .await?;
            assert_eq!(confirm_no_exam(2).await?, "3");
            db.sql(&format!(
                "insert into private.course_text_exam_versions(run_id,revision,title,opens_at,closes_at,pass_percent,questions)
                values('{run}',1,'Fictional written exam',now()+interval '1 day',now()+interval '2 days',50,
                '[{{\"prompt\":\"Fictional question\",\"max_points\":10}}]')"
            ))
            .await?;
            assert_eq!(
                snap(&db, &run, ADMIN, "aal1").await?["exam_decision"]["state"],
                "prepared"
            );
            let err = confirm_no_exam(3).await.expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            checks += 1;
            println!("PASS The current student paper or authored written exam completes the exam decision");
        }

        // Check 16: A missing company contact is visible independently of legacy finance or exam requirements
        {
            let created = fx
                .create(CreateOpts {
                    requires_contract: false,
                    topics: false,
                    material: false,
                    contact: false,
                    ..Default::default()
                })
                .await?;
            let run = created.run;
            save_settings(
                &db,
                &run,
                settings_with(json!({
                    "materials_required": true,
                    "agreement_required": true,
                })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await?;
            let state = snap(&db, &run, ADMIN, "aal1").await?;
            assert_eq!(
                test_check(&state, "contact")
                    .ok_or_else(|| QaError::new("missing contact"))?["complete"],
                json!(false)
            );
            let codes: Vec<&str> = state["checks"]
                .as_array()
                .ok_or_else(|| QaError::new("expected checks array"))?
                .iter()
                .filter(|c| c["applicable"] == json!(true))
                .filter_map(|c| c["code"].as_str())
                .collect();
            assert_eq!(
                codes,
                vec![
                    "exam",
                    "teaching_outline",
                    "delivery",
                    "instructions",
                    "sessions",
                    "contact",
                    "access"
                ]
            );
            assert_eq!(
                test_check(&state, "exam")
                    .ok_or_else(|| QaError::new("missing exam"))?["complete"],
                json!(true)
            );
            checks += 1;
            println!("PASS A missing company contact is visible independently of legacy finance or exam requirements");
        }

        // Check 17: Suspension immediately revokes preparation access and removes the inactive lecturer’s days
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.set_user_active('{TEACHER}',false)"),
            )
            .await?;
            let err = snap(&db, &run, TEACHER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "instructions")
                    .ok_or_else(|| QaError::new("missing instructions"))?["applicable"],
                json!(false)
            );
            db.actor_with_aal(
                ADMIN,
                "aal1",
                &format!("select public.set_user_active('{TEACHER}',true)"),
            )
            .await?;
            checks += 1;
            println!("PASS Suspension immediately revokes preparation access and removes the inactive lecturer’s days");
        }

        // Check 18: Cancellation removes preparation access and internal discovery remains offer-based
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let claim = created
                .claim
                .ok_or_else(|| QaError::new("expected claim id"))?;
            db.actor(
                TEACHER,
                &format!(
                    "select public.cancel_job_assignment('{claim}','Fictional cancellation for replacement','{}')",
                    random_uuid()
                ),
            )
            .await?;
            let err = snap(&db, &run, TEACHER, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                test_check(&snap(&db, &run, ADMIN, "aal1").await?, "instructions")
                    .ok_or_else(|| QaError::new("missing instructions"))?["applicable"],
                json!(false)
            );
            assert_eq!(
                db.actor(
                    TEACHER,
                    &format!("select count(*) from public.course_runs where id='{run}'")
                )
                .await?,
                "0",
                "An internal course run is private after its assignment ends"
            );
            assert_eq!(
                db.actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!("select count(*) from public.course_runs where id='{run}'")
                )
                .await?,
                "1",
                "Management retains access to the course run"
            );
            checks += 1;
            println!("PASS Cancellation removes preparation access and internal discovery remains offer-based");
        }

        // Check 19: No direct private ledger, anonymous function or percentage mutation bypass exists
        {
            let created = fx.create(CreateOpts::default()).await?;
            let run = created.run;
            let err = save_settings(
                &db,
                &run,
                settings_with(json!({ "percentage": 100 })),
                None,
                None,
                ADMIN,
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            for table in [
                "course_readiness_settings",
                "course_access_preparation",
                "course_teaching_outlines",
                "course_readiness_tasks",
                "course_instruction_receipts",
                "course_readiness_requests",
                "course_readiness_events",
                "course_exam_preparation",
            ] {
                let err = db
                    .actor(TEACHER, &format!("select * from private.{table}"))
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                assert_eq!(
                    db.sql(&format!(
                        "select relrowsecurity from pg_class where oid='private.{table}'::regclass"
                    ))
                    .await?,
                    "t"
                );
            }
            let err = db
                .sql("begin;set local role anon;select public.course_readiness();commit;")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let saved = save_settings(
                &db,
                &run,
                default_settings(),
                None,
                Some(random_uuid()),
                ADMIN,
                "aal1",
            )
            .await?;
            assert!(is_lower_uuid(&saved), "expected UUID receipt, got {saved}");
            let err = save_settings(
                &db,
                &run,
                default_settings(),
                None,
                Some(random_uuid()),
                PEER,
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            checks += 1;
            println!("PASS No direct private ledger, anonymous function or percentage mutation bypass exists");
        }

        println!("\n{checks} course readiness PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_course_readiness failed");
}
