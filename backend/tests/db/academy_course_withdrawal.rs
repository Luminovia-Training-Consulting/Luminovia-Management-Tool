//! Ported from `scripts/academy-course-withdrawal-db-tests.mjs`.
//! Verify the real dedicated deadline, retained roster and immediate access revocation.

use std::time::Duration;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::assert_zod_schema;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn to_iso_millis(raw: &str) -> Result<String, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("invalid RFC3339 timestamp '{raw}': {e}")))?;
    let ms = (dt.unix_timestamp_nanos() / 1_000_000) as i64;
    format_utc_millis(ms)
}

async fn rpc_call(
    db: &TestDatabase,
    who: &str,
    endpoint: &str,
    args: &str,
    method: &str,
) -> Result<String, QaError> {
    let stmt = format!(
        "set local request.path={}; set local request.method={};
       select public.require_portal_access(); select public.{endpoint}({args});",
        q(&format!("/rpc/{endpoint}")),
        q(method),
    );
    db.actor(who, &stmt).await
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_withdrawal", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let other = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let retained = random_uuid();
        let late = random_uuid();
        let unscheduled = random_uuid();
        let completed = random_uuid();
        let grace_course = random_uuid();
        let schedule_race = random_uuid();
        let document = random_uuid();
        let version = random_uuid();
        let share = random_uuid();

        let now = now_ms();
        let date = |days: f64| -> Result<String, QaError> {
            let offset_ms = (days * 86_400_000.0).round() as i64;
            format_utc_millis(now + offset_ms)
        };
        let key = AcademyKeyPair::generate()?;
        let licence = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date(-9.0)?,
            starts_at: date(-5.0)?,
            expires_at: date(5.0)?,
            grace_until: date(6.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };
        let envelope = sign_academy_licence(&licence, &key.signing_key)?;
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope,
                public_key: key.verifying_key,
                expected: AcademyExpected::from(&licence),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        let configure = |enabled: bool| {
            let db = db.clone();
            let installation = installation.clone();
            let release_commit = licence.release_commit.clone();
            async move {
                db.sql(&format!(
                    "select private.configure_academy_course_access({},{},{enabled})",
                    q(&installation),
                    q(&release_commit),
                ))
                .await
            }
        };
        let renew = |issued_at: String, expires_at: String, grace_until: Option<String>| {
            let db = db.clone();
            let mut updated = licence.clone();
            updated.issued_at = issued_at;
            updated.expires_at = expires_at;
            if let Some(g) = grace_until {
                updated.grace_until = g;
            }
            async move {
                let json_str = serde_json::to_string(&updated)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&json_str)
                ))
                .await
            }
        };
        let rpc = |who: &str, endpoint: &str, args: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let endpoint = endpoint.to_owned();
            let args = args.to_owned();
            let method = method.to_owned();
            async move { rpc_call(&db, &who, &endpoint, &args, &method).await }
        };

        let accounts = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&learner, "participant"),
            (&other, "participant"),
        ];
        let auth_sql = accounts
            .iter()
            .map(|(id, _)| {
                format!(
                    "({},{},now())",
                    q(id),
                    q(&format!("{id}@example.invalid"))
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let role_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let runs_sql = [&retained, &late, &unscheduled, &completed, &grace_course, &schedule_race]
            .iter()
            .map(|id| format!("({},{},{})", q(id), q(&org), q(&template)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {auth_sql};
      insert into public.user_roles(user_id,role) values
      {role_sql};
      insert into public.organisations(id,name) values ({org},'Fictional withdrawal academy');
      insert into public.course_templates(id,title) values ({tmpl},'Fictional course');
      insert into public.course_runs(id,organisation_id,template_id) values
        {runs_sql};
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        ({retained},{d9},{d10}),
        ({late},{d6},{d7}),
        ({late},{d10},{d11}),
        ({completed},{dm12},{dm11}),
        ({grace},{d10},{d11}),
        ({race},{d8},{d9});",
            org = q(&org),
            tmpl = q(&template),
            retained = q(&retained),
            late = q(&late),
            completed = q(&completed),
            grace = q(&grace_course),
            race = q(&schedule_race),
            d9 = q(&date(9.0)?),
            d10 = q(&date(10.0)?),
            d6 = q(&date(6.0)?),
            d7 = q(&date(7.0)?),
            d11 = q(&date(11.0)?),
            dm12 = q(&date(-12.0)?),
            dm11 = q(&date(-11.0)?),
            d8 = q(&date(8.0)?),
        ))
        .await?;

        for member in [&learner, &other] {
            let link = random_uuid();
            db.sql(&format!(
                "insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {link},{org},{mgr},{req},luminovia_user_id,id,'accepted',now()+interval '2 days'
        from public.profiles where id={mem};
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
          values({org},{mem},'active',{link},{mgr},now());",
                link = q(&link),
                org = q(&org),
                mgr = q(&manager),
                req = q(&random_uuid()),
                mem = q(member),
            ))
            .await?;
        }
        configure(true).await?;

        let window = |who: &str, course: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            let method = method.to_owned();
            async move {
                let raw = rpc_call(&db, &who, "course_withdrawal_window", &q(&course), &method).await?;
                let value: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("courseWithdrawalWindowSchema", &value)?;
                Ok::<Value, QaError>(value)
            }
        };
        let withdraw = |who: &str, course: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            let method = method.to_owned();
            async move { rpc_call(&db, &who, "cancel_own_course_enrolment", &q(&course), &method).await }
        };
        let enrol = |course: &str, who: &str, status: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let args = format!("{},{},{}", q(course), q(who), q(status));
            async move { rpc_call(&db, &manager, "manage_course_enrolment", &args, "POST").await }
        };
        let course_workspace = |who: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let raw = rpc_call(&db, &who, "course_workspace", &q(&course), "POST").await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let roster_status = |course: &str, who: &str| {
            let db = db.clone();
            let course = course.to_owned();
            let who = who.to_owned();
            async move {
                db.sql(&format!(
                    "select status from public.course_enrolments where course_run_id={} and user_id={}",
                    q(&course),
                    q(&who)
                ))
                .await
            }
        };
        let create_room = |course: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let course = course.to_owned();
            async move { rpc_call(&db, &manager, "academy_ensure_course_chat", &q(&course), "POST").await }
        };
        let history = |who: &str, room: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let room = room.to_owned();
            async move {
                let raw = rpc_call(&db, &who, "course_chat_messages", &q(&room), "POST").await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let send = |who: &str, room: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let args = format!("{},'Fictional retained message',{}", q(room), q(&random_uuid()));
            async move { rpc_call(&db, &who, "send_course_chat_message", &args, "POST").await }
        };
        let documents = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let share = share.clone();
            async move {
                let raw = rpc_call(
                    &db,
                    &who,
                    "course_document_access",
                    &format!("'resource',{}", q(&share)),
                    "POST",
                )
                .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        for id in [&retained, &late, &unscheduled, &grace_course, &schedule_race] {
            enrol(id, &learner, "enrolled").await?;
        }
        enrol(&completed, &learner, "completed").await?;

        let payload = json!({
            "time_zone": "Australia/Brisbane",
            "delivery_type": "online",
            "venue": "",
            "sessions": [
                { "starts_at": date(8.0)?, "ends_at": date(8.1)? },
                { "starts_at": date(9.0)?, "ends_at": date(9.1)? },
            ],
        });
        let payload_str = serde_json::to_string(&payload)?;
        let draft_raw = rpc(
            &manager,
            "academy_create_course_draft",
            &format!(
                "{},{},{},null,{}",
                q(&random_uuid()),
                q(&org),
                q(&template),
                q(&payload_str)
            ),
            "POST",
        )
        .await?;
        let draft_val: Value = serde_json::from_str(&draft_raw)?;
        let course = draft_val["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("academy_create_course_draft missing course_run_id"))?
            .to_owned();

        rpc(
            &manager,
            "academy_assign_course_instructor",
            &format!("{},{},{}", q(&course), q(&teacher), q(&random_uuid())),
            "POST",
        )
        .await?;
        rpc(
            &manager,
            "academy_publish_course",
            &format!("{},1", q(&course)),
            "POST",
        )
        .await?;
        enrol(&course, &learner, "enrolled").await?;
        assert_rejects_with(enrol(&course, &other, "enrolled").await, "PT409");

        let room = create_room(&course).await?;
        let legacy_room = create_room(&retained).await?;
        let retained_message = send(&learner, &room).await?;
        send(&learner, &legacy_room).await?;

        db.sql(&format!(
            "update private.participant_chat_origins set assignment=false,unknown=true
      where room_id={leg} and user_id={lrn};
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values({doc},{mgr},{mgr},'personal','material','fictional handbook.pdf','application/pdf',25,'clean',{cid1});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
        values({ver},{doc},{mgr},{cid2},1,'fictional/handbook.pdf','fictional handbook.pdf','application/pdf',25,'clean',{sha},'Luminovia file format validation v1');
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
        values({shr},{crs},{ver},'participants','material',{mgr});",
            leg = q(&legacy_room),
            lrn = q(&learner),
            doc = q(&document),
            mgr = q(&manager),
            cid1 = q(&random_uuid()),
            ver = q(&version),
            cid2 = q(&random_uuid()),
            sha = q(&"a".repeat(64)),
            shr = q(&share),
            crs = q(&course),
        ))
        .await?;

        let scope = window(&learner, &course, "GET").await?;
        assert_eq!(scope["can_withdraw"], true);
        assert_eq!(
            to_iso_millis(scope["deadline_at"].as_str().expect("deadline_at"))?,
            date(1.0)?
        );
        assert_eq!(history(&learner, &room).await?[0]["id"], retained_message);
        assert_eq!(documents(&learner).await?["id"], version);

        assert_rejects_with(window(&other, &course, "POST").await, "42501");
        assert_rejects_with(withdraw(&other, &course, "POST").await, "42501");
        assert_rejects_with(withdraw(&manager, &course, "POST").await, "42501");
        assert_rejects_with(withdraw(&learner, &course, "GET").await, "42501");

        for unavailable in [&late, &unscheduled, &completed] {
            assert_eq!(
                window(&learner, unavailable, "POST").await?["can_withdraw"],
                false
            );
            let expected_code = if unavailable == &completed {
                "42501"
            } else {
                "22023"
            };
            assert_rejects_with(
                withdraw(&learner, unavailable, "POST").await,
                expected_code,
            );
        }

        // Re-evaluate the first date after the shared course lock, never from a
        // previously loaded withdrawal window.
        assert_eq!(
            window(&learner, &schedule_race, "POST").await?["can_withdraw"],
            true
        );
        let db_resched = db.clone();
        let resched_sql = format!(
            "begin;
      select 1 from public.course_runs where id={race} for update;
      update public.course_sessions set starts_at={d6},ends_at={d7}
      where course_run_id={race};
      select pg_sleep(0.6); commit;",
            race = q(&schedule_race),
            d6 = q(&date(6.0)?),
            d7 = q(&date(7.0)?),
        );
        let reschedule_handle = tokio::spawn(async move { db_resched.sql(&resched_sql).await });
        let mut holds_course = false;
        for _ in 0..25 {
            holds_course = db
                .sql(
                    "select exists(select 1 from pg_stat_activity where datname=current_database()
        and pid<>pg_backend_pid() and wait_event='PgSleep')",
                )
                .await?
                == "t";
            if holds_course {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(holds_course);
        let (resched_res, withdraw_race_res) = tokio::join!(
            reschedule_handle,
            withdraw(&learner, &schedule_race, "POST")
        );
        resched_res.map_err(|e| QaError::new(format!("reschedule task panicked: {e}")))??;
        assert_rejects_with(withdraw_race_res, "22023");
        assert_eq!(roster_status(&schedule_race, &learner).await?, "enrolled");

        // A concurrent confirmation can succeed only once. The removed roster
        // row remains and the published course has one place again.
        let (attempt_a, attempt_b) = tokio::join!(
            withdraw(&learner, &course, "POST"),
            withdraw(&learner, &course, "POST"),
        );
        let mut ok_count = 0_usize;
        let mut err_list = Vec::new();
        for res in [attempt_a, attempt_b] {
            match res {
                Ok(_) => ok_count += 1,
                Err(e) => err_list.push(e),
            }
        }
        assert_eq!(ok_count, 1);
        assert_eq!(err_list.len(), 1);
        assert!(err_list[0].matches("42501"), "{}", err_list[0]);

        assert_eq!(roster_status(&course, &learner).await?, "removed");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where actor_id={}
      and resource_id={} and action='course.enrolment.changed' and details->>'self_cancelled'='true'",
                q(&learner),
                q(&course)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where course_run_id={}",
                q(&course)
            ))
            .await?,
            "2"
        );
        assert_rejects_with(
            rpc(
                &manager,
                "academy_save_draft_schedule",
                &format!("{},1,{}", q(&course), q(&payload_str)),
                "POST",
            )
            .await,
            "PT409",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={} and removed_at is not null",
                q(&room),
                q(&learner)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.messages where id={} and deleted_at is null",
                q(&retained_message)
            ))
            .await?,
            "1"
        );

        assert_rejects_with(course_workspace(&learner, &course).await, "42501");
        assert_rejects_with(history(&learner, &room).await, "42501");
        assert_rejects_with(send(&learner, &room).await, "42501");
        assert_rejects_with(documents(&learner).await, "42501");
        assert_eq!(course_workspace(&learner, &retained).await?["id"], retained);
        assert_eq!(
            history(&manager, &room).await?[0]["id"],
            retained_message
        );
        enrol(&course, &other, "enrolled").await?;
        assert_eq!(roster_status(&course, &other).await?, "enrolled");

        withdraw(&learner, &retained, "POST").await?;
        assert_eq!(roster_status(&retained, &learner).await?, "removed");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={} and removed_at is null",
                q(&legacy_room),
                q(&learner)
            ))
            .await?,
            "1"
        );
        assert_rejects_with(history(&learner, &legacy_room).await, "42501");
        assert_eq!(roster_status(&late, &learner).await?, "enrolled");

        configure(false).await?;
        assert_rejects_with(window(&learner, &grace_course, "POST").await, "42501");
        assert_rejects_with(
            db.actor(
                &learner,
                &format!(
                    "select public.cancel_own_course_enrolment({})",
                    q(&grace_course)
                ),
            )
            .await,
            "42501",
        );

        configure(true).await?;
        renew(date(-8.0)?, date(-1.0)?, None).await?;
        let grace_window = window(&learner, &grace_course, "POST").await?;
        assert_eq!(grace_window["can_withdraw"], false);
        assert_eq!(
            to_iso_millis(
                grace_window["deadline_at"]
                    .as_str()
                    .expect("grace deadline_at")
            )?,
            date(3.0)?
        );
        assert_rejects_with(
            withdraw(&learner, &grace_course, "POST").await,
            "42501",
        );
        assert_rejects_with(
            db.actor(
                &learner,
                &format!(
                    "select public.cancel_own_course_enrolment({})",
                    q(&grace_course)
                ),
            )
            .await,
            "42501",
        );
        assert_eq!(roster_status(&grace_course, &learner).await?, "enrolled");

        renew(date(-7.0)?, date(-2.0)?, Some(date(-1.0)?)).await?;
        assert_rejects_with(window(&learner, &grace_course, "POST").await, "42501");

        println!(
            "PASS {edition} whole-course withdrawal: current deadline, single audit, freed capacity, immediate protected course/chat/material revocation, retained messages and independent origins, grace"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_withdrawal() {
    if !qa::require_portal_test_mode("db_academy_course_withdrawal") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .unwrap_or_else(|e| panic!("db_academy_course_withdrawal ({edition}) failed: {e}"));
    }
}
