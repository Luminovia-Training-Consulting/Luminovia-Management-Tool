//! Ported from `scripts/session-attendance-db-tests.mjs`.
//! Current course roles, versioned register and exact checked PDF evidence.

use std::time::Duration;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select to_jsonb(public.{name}({}))", args.join(",")),
    )
    .await
}

#[derive(Default)]
struct SaveOpts<'a> {
    session: Option<&'a str>,
    user: Option<&'a str>,
    arrival: Option<&'a str>,
    departure: Option<&'a str>,
    note: &'a str,
    reason: &'a str,
}

#[tokio::test]
async fn db_session_attendance() {
    if !crate::qa::require_portal_test_mode("db_session_attendance") {
        return;
    }

    with_default_test_database("session_attendance", |db| async move {
        let admin = random_uuid();
        let teacher = random_uuid();
        let company = random_uuid();
        let participant = random_uuid();
        let outsider = random_uuid();

        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let session = random_uuid();
        let future = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let historic_session = random_uuid();
        let association = random_uuid();

        let users_sql = [&admin, &teacher, &company, &participant, &outsider]
            .into_iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {users_sql};
      insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'lecturer'),({},'client'),
      ({},'participant'),({},'lecturer');
      update public.profiles set display_name='Fictional Learner' where id={};
      insert into public.organisations(id,name) values({},'Fictional course company');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values({},{});
      insert into public.course_templates(id,title,syllabus)
        values({},'Fictional attendance class','Safe lab');
      insert into public.course_runs(id,template_id,organisation_id,time_zone)
        values({},{},{},'Europe/Berlin');
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        ({},{},now()-interval '2 hours',now()-interval '1 hour'),
        ({},{},now()-interval '4 hours',now()-interval '3 hours'),
        ({},{},now()+interval '1 day',now()+interval '1 day 1 hour');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
        values({},{},'Fictional job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
        values({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values({},{},'enrolled',{});
      insert into private.company_participant_link_requests(
        id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        values({},{},{},{},
          (select luminovia_user_id from public.profiles where id={}),
          {},'accepted',now()+interval '14 days');
      insert into private.company_participant_memberships(
        organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
        values({},{},'active',{},{},now(),1);
      -- A retained pre-register correction predates register status, times and notes.
      insert into private.course_attendance_audit(session_id,user_id,actor_id,old_state,new_state,reason)
        values({},{},{},
          jsonb_build_object('session_id',{},'user_id',{},
            'state','reported','minutes',0,'version',1,'updated_at',now()-interval '4 hours'),
          jsonb_build_object('state','attended','minutes',60),'Fictional retained verification');",
            q(&admin),
            q(&teacher),
            q(&company),
            q(&participant),
            q(&outsider),
            q(&participant),
            q(&org),
            q(&company),
            q(&org),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&session),
            q(&run),
            q(&historic_session),
            q(&run),
            q(&future),
            q(&run),
            q(&job),
            q(&run),
            q(&claim),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
            q(&run),
            q(&participant),
            q(&admin),
            q(&association),
            q(&org),
            q(&admin),
            q(&random_uuid()),
            q(&participant),
            q(&participant),
            q(&org),
            q(&participant),
            q(&association),
            q(&admin),
            q(&historic_session),
            q(&participant),
            q(&teacher),
            q(&historic_session),
            q(&participant),
        ))
        .await?;

        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[q(&org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
        )
        .await?;

        let register = |who: &str, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let target = target.to_owned();
            async move {
                let result =
                    rpc(&db, &who, "course_session_register", &[q(&run), q(&target)]).await?;
                assert_lms_response("course_session_register", &result)?;
                Ok::<Value, QaError>(result)
            }
        };

        let save = |who: &str, status: &str, version: i64, extra: SaveOpts<'_>| {
            let db = db.clone();
            let who = who.to_owned();
            let args = vec![
                q(&run),
                q(extra.session.unwrap_or(&session)),
                q(extra.user.unwrap_or(&participant)),
                q(status),
                extra.arrival.unwrap_or("null").to_owned(),
                extra.departure.unwrap_or("null").to_owned(),
                q(extra.note),
                q(extra.reason),
                version.to_string(),
            ];
            async move { rpc(&db, &who, "save_course_session_attendance", &args).await }
        };

        assert_eq!(
            register(&admin, &session).await?["rows"]
                .as_array()
                .expect("rows")
                .len(),
            1
        );
        assert!(
            !register(&company, &session).await?["rows"][0]["name"]
                .as_str()
                .expect("name")
                .is_empty()
        );
        assert_eq!(
            register(&teacher, &session).await?["time_zone"],
            "Europe/Berlin"
        );

        for denied in [
            register(&participant, &session).await,
            register(&outsider, &session).await,
            register(&admin, &random_uuid()).await,
            save(&participant, "present", 0, SaveOpts::default()).await,
            save(&outsider, "present", 0, SaveOpts::default()).await,
            save(
                &admin,
                "present",
                0,
                SaveOpts {
                    user: Some(&outsider),
                    ..Default::default()
                },
            )
            .await,
            save(
                &admin,
                "present",
                0,
                SaveOpts {
                    session: Some(&future),
                    ..Default::default()
                },
            )
            .await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let first = save(
            &teacher,
            "present",
            0,
            SaveOpts {
                note: "Arrived on time",
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(first["version"], 1);
        assert_eq!(first["minutes"], 60);
        let first_history = register(&teacher, &session).await?["history"][0].clone();
        assert_eq!(
            first_history["old_state"],
            json!({
                "session_id": null,
                "user_id": null,
                "state": null,
                "minutes": null,
                "version": null,
                "updated_at": null,
                "register_status": null,
                "arrival_at": null,
                "departure_at": null,
                "staff_note": null,
            })
        );
        assert_eq!(first_history["new_state"]["staff_note"], "Arrived on time");
        assert_eq!(first_history["actor_id"], teacher);

        let err = save(
            &company,
            "absent",
            0,
            SaveOpts {
                reason: "Corrected",
                ..Default::default()
            },
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = save(
            &company,
            "excused",
            1,
            SaveOpts {
                reason: "",
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let corrected = save(
            &company,
            "excused",
            1,
            SaveOpts {
                reason: "Medical excuse",
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(corrected["version"], 2);
        assert_eq!(corrected["minutes"], 0);

        let personal = |viewer: &str| {
            let db = db.clone();
            let viewer = viewer.to_owned();
            let run = run.clone();
            let session = session.clone();
            async move {
                let workspace = rpc(&db, &viewer, "course_workspace", &[q(&run)]).await?;
                assert_lms_response("course_workspace", &workspace)?;
                assert_eq!(workspace["roster"], json!([]));
                assert_eq!(workspace["attendance_history"], json!([]));
                let row = workspace["sessions"]
                    .as_array()
                    .expect("sessions")
                    .iter()
                    .find(|item| item["id"] == session)
                    .cloned()
                    .expect("session row");
                assert!(row.get("staff_note").is_none() && row.get("reason").is_none());
                Ok::<Value, QaError>(row)
            }
        };

        assert_eq!(
            personal(&participant).await?["personal_register_status"],
            "excused"
        );
        assert_eq!(
            register(&admin, &session).await?["rows"][0]["status"],
            "excused"
        );
        assert_eq!(
            db.sql(&format!(
                "select state from private.course_attendance
                 where session_id={} and user_id={}",
                q(&session),
                q(&participant)
            ))
            .await?,
            "absent"
        );

        let company_register = register(&company, &session).await?;
        assert_eq!(company_register["history"], json!([]));
        assert_eq!(company_register["rows"][0]["status"], "excused");
        assert_eq!(company_register["rows"][0]["version"], 2);

        for staff in [&teacher, &admin] {
            let reg = register(staff, &session).await?;
            let history = reg["history"].as_array().expect("history");
            assert_eq!(history.len(), 2);
            assert_eq!(history[0]["actor_id"], company);
            assert_eq!(history[0]["reason"], "Medical excuse");
            assert_eq!(history[0]["old_state"]["staff_note"], "Arrived on time");
        }

        let verify_payload = json!({
            "session_id": session,
            "user_id": participant,
            "state": "attended",
            "minutes": 60,
            "reason": "Legacy correction",
        })
        .to_string();
        rpc(
            &db,
            &teacher,
            "course_workspace_action",
            &[
                q(&run),
                q("attendance_verify"),
                q(&verify_payload),
                "2".to_owned(),
            ],
        )
        .await?;
        assert_eq!(
            register(&company, &session).await?["rows"][0]["status"],
            "present"
        );

        let late = save(
            &admin,
            "present",
            3,
            SaveOpts {
                arrival: Some("now()-interval '1 hour 30 minutes'"),
                reason: "Late arrival",
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(late["minutes"], 30);
        assert_eq!(register(&company, &session).await?["rows"][0]["version"], 4);

        let historic = register(&teacher, &historic_session).await?["history"][0].clone();
        assert_eq!(historic["old_state"]["state"], "reported");
        assert!(historic["old_state"].get("staff_note").is_none());
        assert_eq!(
            historic["new_state"],
            json!({ "state": "attended", "minutes": 60 })
        );

        let staff_workspace = rpc(&db, &teacher, "course_workspace", &[q(&run)]).await?;
        assert_lms_response("course_workspace", &staff_workspace)?;
        let staff_history = staff_workspace["attendance_history"]
            .as_array()
            .expect("attendance_history");
        assert_eq!(staff_history.len(), 5);
        assert!(
            staff_history
                .iter()
                .all(|entry| entry.get("actor_id").is_none())
        );

        for viewer in [&participant, &company] {
            let workspace = rpc(&db, viewer, "course_workspace", &[q(&run)]).await?;
            assert_lms_response("course_workspace", &workspace)?;
            assert_eq!(workspace["attendance_history"], json!([]));
            if viewer == &participant {
                assert_eq!(workspace["roster"], json!([]));
            }
        }

        let err = register(&participant, &historic_session)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .actor(
                &participant,
                "set local request.path='/rpc/course_session_register'; select public.require_portal_access()",
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let peer = random_uuid();
        let peer_session = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values ({},{},now()-interval '6 hours',now()-interval '5 hours');
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values({},{},'enrolled',{});",
            q(&peer),
            q(&template),
            q(&org),
            q(&peer_session),
            q(&peer),
            q(&peer),
            q(&participant),
            q(&admin),
        ))
        .await?;

        let classify = rpc(
            &db,
            &company,
            "set_course_class",
            &[
                q(&run),
                "null".to_owned(),
                q("Fictional shared class"),
                "0".to_owned(),
            ],
        )
        .await?;
        let class_id = classify["current"]["id"].as_str().expect("class id");
        rpc(
            &db,
            &company,
            "set_course_class",
            &[q(&peer), q(class_id), "null".to_owned(), "0".to_owned()],
        )
        .await?;
        rpc(
            &db,
            &company,
            "save_course_session_attendance",
            &[
                q(&peer),
                q(&peer_session),
                q(&participant),
                q("absent"),
                "null".to_owned(),
                "null".to_owned(),
                q("private note"),
                q(""),
                "0".to_owned(),
            ],
        )
        .await?;

        let summary = |who: &str, target: &str, after: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.to_owned();
            let after_sql = after.map_or_else(|| "null".to_owned(), q);
            async move {
                let output = rpc(
                    &db,
                    &who,
                    "course_attendance_summary",
                    &[q(&target), after_sql],
                )
                .await?;
                assert_lms_response("course_attendance_summary", &output)?;
                Ok::<Value, QaError>(output)
            }
        };

        let class_totals = summary(&company, &run, None).await?;
        assert_eq!(
            class_totals,
            json!({
                "class_name": "Fictional shared class",
                "course_count": 2,
                "next_after": null,
                "rows": [{
                    "user_id": participant,
                    "name": "Fictional Learner",
                    "present": 1,
                    "absent": 1,
                    "excused": 0,
                    "minutes": 30,
                }],
            })
        );
        assert_eq!(summary(&admin, &run, None).await?, class_totals);

        let teacher_totals = summary(&teacher, &run, None).await?;
        assert_eq!(teacher_totals["class_name"], Value::Null);
        let mut expected_teacher_row = class_totals["rows"][0].clone();
        expected_teacher_row["absent"] = json!(0);
        assert_eq!(teacher_totals["rows"], json!([expected_teacher_row]));
        assert_eq!(
            summary(&company, &run, Some(&participant)).await?["rows"],
            json!([])
        );

        for denied in [
            summary(&participant, &run, None).await,
            summary(&outsider, &run, None).await,
            summary(&teacher, &peer, None).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let live = random_uuid();
        db.sql(&format!(
            "insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values({},{},now()-interval '10 minutes',now()+interval '50 minutes');",
            q(&live),
            q(&peer),
        ))
        .await?;
        let projected = rpc(
            &db,
            &company,
            "save_course_session_attendance",
            &[
                q(&peer),
                q(&live),
                q(&participant),
                q("present"),
                "now()-interval '5 minutes'".to_owned(),
                "null".to_owned(),
                q(""),
                q(""),
                "0".to_owned(),
            ],
        )
        .await?;
        assert!(projected["minutes"].as_f64().expect("minutes") > 50.0);
        let current = summary(&company, &run, None).await?["rows"][0].clone();
        let current_mins = current["minutes"].as_f64().expect("minutes");
        assert!(
            (35.0..=37.0).contains(&current_mins),
            "The ongoing session only adds elapsed minutes"
        );

        println!(
            "PASS linked class totals exclude unassigned courses for instructors, exclude private notes and agree with OpenAPI"
        );
        println!(
            "PASS Published OpenAPI accepts current and retained attendance receipts; learner responses disclose no correction history"
        );

        let document = random_uuid();
        let version = random_uuid();
        let foreign_document = random_uuid();
        let foreign_version = random_uuid();
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values({},{},{},'personal','material','Roster.pdf','application/pdf',10,'clean',{}),
      ({},{},{},'personal','material','Foreign.pdf','application/pdf',10,'clean',{});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values({},{},{},{},1,'attendance/fictional.pdf','Roster.pdf','application/pdf',10,repeat('a',64),'clean'),
      ({},{},{},{},1,'attendance/foreign.pdf','Foreign.pdf','application/pdf',10,repeat('b',64),'clean');
      update public.documents set current_version_id=case id
        when {}::uuid then {}::uuid else {}::uuid end
        where id in ({},{});",
            q(&document),
            q(&teacher),
            q(&teacher),
            q(&random_uuid()),
            q(&foreign_document),
            q(&outsider),
            q(&outsider),
            q(&random_uuid()),
            q(&version),
            q(&document),
            q(&teacher),
            q(&random_uuid()),
            q(&foreign_version),
            q(&foreign_document),
            q(&outsider),
            q(&random_uuid()),
            q(&document),
            q(&version),
            q(&foreign_version),
            q(&document),
            q(&foreign_document),
        ))
        .await?;

        db.sql(&format!(
            "update public.document_versions set mime_type='text/plain' where id={}",
            q(&version)
        ))
        .await?;
        let err = rpc(
            &db,
            &teacher,
            "attach_course_session_evidence",
            &[q(&run), q(&session), q(&version)],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update public.document_versions set mime_type='application/pdf' where id={}",
            q(&version)
        ))
        .await?;
        let err = rpc(
            &db,
            &teacher,
            "attach_course_session_evidence",
            &[q(&run), q(&session), q(&foreign_version)],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = rpc(
            &db,
            &participant,
            "attach_course_session_evidence",
            &[q(&run), q(&session), q(&version)],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let attached = rpc(
            &db,
            &teacher,
            "attach_course_session_evidence",
            &[q(&run), q(&session), q(&version)],
        )
        .await?;
        assert_eq!(attached["version_id"], version);
        assert_eq!(
            rpc(
                &db,
                &teacher,
                "attach_course_session_evidence",
                &[q(&run), q(&session), q(&version)],
            )
            .await?["id"],
            attached["id"]
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events
      where action='course.attendance_evidence_attached' and resource_id={}",
                q(&session)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            register(&company, &session).await?["evidence"][0]["resource_id"],
            attached["resource_id"]
        );

        let err = db
            .sql(&format!(
                "update public.documents set deleted_at=now()
      where id={}",
                q(&document)
            ))
            .await
            .expect_err("expected retained evidence delete error");
        assert!(
            err.matches("Retained attendance evidence cannot be deleted"),
            "{err}"
        );

        let attached_resource_id = attached["resource_id"]
            .as_str()
            .expect("resource_id")
            .to_owned();
        let err = db
            .sql(&format!(
                "update private.course_resources set removed_at=now()
      where id={}",
                q(&attached_resource_id)
            ))
            .await
            .expect_err("expected retained evidence unshare error");
        assert!(
            err.matches("Retained attendance evidence cannot be unshared"),
            "{err}"
        );

        let err = rpc(
            &db,
            &participant,
            "course_document_access",
            &[q("resource"), q(&attached_resource_id)],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            rpc(
                &db,
                &company,
                "course_document_access",
                &[q("resource"), q(&attached_resource_id)],
            )
            .await?["sha256"],
            "a".repeat(64)
        );

        let before_import = register(&company, &session).await?["rows"][0].clone();
        let import_row = json!({
            "user_id": participant,
            "status": "present",
            "arrival_at": null,
            "departure_at": null,
            "note": "Fictional CSV correction",
            "reason": "Paper register confirmed",
            "expected_version": before_import["version"],
        });
        let import_rows = |who: &str, rows: Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let session = session.clone();
            async move {
                rpc(
                    &db,
                    &who,
                    "import_course_session_attendance",
                    &[q(&run), q(&session), q(&rows.to_string())],
                )
                .await
            }
        };

        let err = import_rows(&participant, json!([import_row.clone()]))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = import_rows(&company, json!([import_row.clone(), import_row.clone()]))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let mut bad_arrival = import_row.clone();
        bad_arrival["arrival_at"] = json!("2026-11-20T02:30");
        let err = import_rows(&company, json!([bad_arrival]))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let mut outsider_row = import_row.clone();
        outsider_row["user_id"] = json!(outsider);
        outsider_row["expected_version"] = json!(0);
        let err = import_rows(&company, json!([import_row.clone(), outsider_row]))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(register(&company, &session).await?["rows"][0], before_import);
        assert_eq!(
            import_rows(&company, json!([import_row.clone()])).await?,
            json!({ "saved": 1 })
        );
        assert_eq!(
            register(&company, &session).await?["rows"][0]["note"],
            "Fictional CSV correction"
        );
        let err = import_rows(&company, json!([import_row]))
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let export_session = |who: &str, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "course_document_access",
                    &[q("attendance_session"), q(&target)],
                )
                .await
            }
        };

        let report = export_session(&company, &session).await?;
        assert_eq!(report["report_scope"], "session");
        assert_eq!(report["id"], run);
        for who in [&teacher, &admin] {
            assert_eq!(export_session(who, &session).await?, report);
        }
        let report_session_ids: Vec<&str> = report["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .map(|r| r["id"].as_str().expect("id"))
            .collect();
        assert_eq!(report_session_ids, vec![session.as_str()]);
        assert_eq!(report["roster"][0]["sessions"][0]["status"], "present");
        assert_eq!(report["roster"][0]["sessions"][0]["minutes"], 60);
        let report_str = report.to_string();
        assert!(
            !report_str.contains("Fictional CSV correction")
                && !report_str.contains("Roster.pdf")
                && !report_str.contains("Paper register confirmed")
        );
        assert_eq!(
            export_session(&company, &historic_session).await?["roster"][0]["sessions"][0]
                ["status"],
            Value::Null
        );
        for who in [&participant, &outsider] {
            let err = export_session(who, &session)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        let err = export_session(&company, &run)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let legacy = rpc(
            &db,
            &admin,
            "course_document_access",
            &[q("attendance"), q(&run)],
        )
        .await?;
        assert_eq!(legacy["sessions"].as_array().expect("sessions").len(), 3);
        println!(
            "PASS internal exact-session export preserves the existing course report and denies non-staff access"
        );

        let expected_standard_version = register(&company, &session).await?["rows"][0]["version"]
            .as_i64()
            .expect("version");

        let toggle = {
            let db = db.clone();
            let admin = admin.clone();
            let org = org.clone();
            tokio::spawn(async move {
                db.actor(
                    &admin,
                    &format!(
                        "select public.set_company_premium({},false,1,{});select pg_sleep(0.7)",
                        q(&org),
                        q(&random_uuid())
                    ),
                )
                .await
            })
        };

        let mut holds_premium_lock = false;
        for _ in 0..30 {
            holds_premium_lock = db
                .sql(
                    "select exists(select 1 from pg_stat_activity
          where datname=current_database() and pid<>pg_backend_pid() and wait_event='PgSleep')",
                )
                .await?
                == "t";
            if holds_premium_lock {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(holds_premium_lock);

        let late_save = save(
            &teacher,
            "present",
            expected_standard_version,
            SaveOpts {
                reason: "Concurrent edit",
                ..Default::default()
            },
        );
        let (toggle_res, late_save_res) = tokio::join!(toggle, late_save);
        toggle_res.map_err(|e| QaError::new(format!("toggle task panicked: {e}")))??;
        late_save_res?;

        let standard_register = register(&company, &session).await?;
        let standard_own = personal(&participant).await?;
        assert_eq!(standard_own["attendance"], "attended");
        assert_eq!(standard_own["personal_register_status"], "present");
        assert!(standard_own["minutes"].as_f64().expect("minutes") > 0.0);

        let second_learner = random_uuid();
        let second_association = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)
       values ({},{},now());
       insert into public.user_roles(user_id,role) values ({},'participant');
       insert into private.company_participant_link_requests(
         id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
       values ({},{},{},{},
         (select luminovia_user_id from public.profiles where id={}),
         {},'accepted',now()+interval '14 days');
       insert into private.company_participant_memberships(
         organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
       values({},{},'active',{},{},now(),1);
       insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
       values ({},{},'enrolled',{})",
            q(&second_learner),
            q(&format!("{second_learner}@example.invalid")),
            q(&second_learner),
            q(&second_association),
            q(&org),
            q(&admin),
            q(&random_uuid()),
            q(&second_learner),
            q(&second_learner),
            q(&org),
            q(&second_learner),
            q(&second_association),
            q(&admin),
            q(&run),
            q(&second_learner),
            q(&admin),
        ))
        .await?;

        let untouched = personal(&second_learner).await?;
        assert_eq!(untouched["attendance"], Value::Null);
        assert_eq!(untouched["personal_register_status"], Value::Null);
        assert_eq!(untouched["minutes"], Value::Null);
        let err = register(&second_learner, &session)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "delete from public.course_enrolments where course_run_id={} and user_id={}",
            q(&run),
            q(&second_learner)
        ))
        .await?;
        let err = personal(&second_learner).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS Standard and Premium personal attendance disclose only the current learner’s marks and no staff notes"
        );

        assert_eq!(standard_register["evidence"], json!([]));
        let standard_report = export_session(&company, &session).await?;
        let standard_session_ids: Vec<&str> = standard_report["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .map(|r| r["id"].as_str().expect("id"))
            .collect();
        assert_eq!(standard_session_ids, vec![session.as_str()]);
        assert_eq!(
            standard_report["roster"][0]["sessions"][0]["status"],
            "present"
        );
        let standard_report_str = standard_report.to_string();
        assert!(
            !standard_report_str.contains("Concurrent edit")
                && !standard_report_str.contains("Roster.pdf")
                && !standard_report_str.contains("Paper register confirmed")
        );
        for who in [&participant, &outsider] {
            let err = export_session(who, &session)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        let err = save(
            &teacher,
            "present",
            expected_standard_version,
            SaveOpts {
                reason: "Retest",
                ..Default::default()
            },
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = rpc(
            &db,
            &company,
            "course_document_access",
            &[q("resource"), q(&attached_resource_id)],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        Ok(())
    })
    .await
    .expect("db_session_attendance failed");
}
