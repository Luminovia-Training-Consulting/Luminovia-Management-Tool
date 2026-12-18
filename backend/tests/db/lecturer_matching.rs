//! Ported from `scripts/lecturer-matching-db-tests.mjs`.
//! Verifies advisory teaching preferences, discovery scope, and live allocation.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn format_sql_arg(arg: &Value) -> String {
    match arg {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        other => format!("{}::jsonb", q(&other.to_string())),
    }
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let args_sql = args
        .iter()
        .map(format_sql_arg)
        .collect::<Vec<_>>()
        .join(",");
    db.actor_json(who, &format!("select public.{name}({args_sql})"))
        .await
}

#[tokio::test]
async fn db_lecturer_matching() {
    if !qa::require_portal_test_mode("db_lecturer_matching") {
        return;
    }

    with_default_test_database("lecturer_matching", |db| async move {
        let admin = random_uuid();
        let expired = random_uuid();
        let suitable = random_uuid();
        let wrong_language = random_uuid();
        let unattested = random_uuid();
        let topic = random_uuid();
        let job = random_uuid();

        let users_values = [&admin, &expired, &suitable, &wrong_language, &unattested]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
      values {users_values};
    insert into public.user_roles(user_id,role)
      values ({},'admin'),({},'lecturer'),({},'lecturer'),({},'lecturer'),({},'lecturer');
    update public.profiles set time_zone = 'Australia/Brisbane',
      display_name = case id when {} then 'A Expiring lecturer'
        when {} then 'Z Suitable lecturer' else 'B Other lecturer' end
      where id in ({},{},{});
    insert into public.topics(id,label_de,label_en,kind)
      values ({},'Fiktive Pilotqualifikation','Fictional pilot qualification','topic');
    insert into public.lecturer_topics(user_id,topic_id,verified,valid_until)
      values ({},{},true,'2040-01-03 15:00Z'),
        ({},{},true,'2040-01-04 01:00Z'),
        ({},{},true,null),({},{},true,null);
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,capacity,capacity_basis)
      values ({},'Fictional training block','Fictional College','online','draft',100,100,'EUR','fixed_total','Fictional allocation terms',1,'per_position');
    insert into public.job_sessions(job_id,starts_at,ends_at) values
      ({},'2040-01-02 23:00Z','2040-01-03 01:00Z'),({},'2040-01-03 23:00Z','2040-01-04 01:00Z');
    insert into public.job_requirements(job_id,topic_id) values ({},{});
  ",
            q(&admin),
            q(&expired),
            q(&suitable),
            q(&wrong_language),
            q(&unattested),
            q(&expired),
            q(&suitable),
            q(&expired),
            q(&suitable),
            q(&wrong_language),
            q(&topic),
            q(&expired),
            q(&topic),
            q(&suitable),
            q(&topic),
            q(&wrong_language),
            q(&topic),
            q(&unattested),
            q(&topic),
            q(&job),
            q(&job),
            q(&job),
            q(&job),
            q(&topic),
        ))
        .await?;

        takeover_lecturer_fixtures(
            &db,
            &[&suitable, &expired, &wrong_language, &unattested],
            true,
        )
        .await?;

        let prefs = json!({
            "delivery_formats": ["online"],
            "teaching_languages": ["de", "en"],
            "teaching_days": [2, 3],
            "teaching_start": "09:00",
            "teaching_end": "12:00",
            "urgent_cover": true,
        });

        assert_eq!(
            rpc(&db, &suitable, "own_lecturer_matching_preferences", &[]).await?["version"],
            0
        );
        assert_eq!(
            rpc(
                &db,
                &suitable,
                "save_lecturer_matching_preferences",
                &[json!(0), prefs.clone()],
            )
            .await?["version"],
            1
        );
        assert_eq!(
            rpc(
                &db,
                &expired,
                "save_lecturer_matching_preferences",
                &[json!(0), prefs.clone()],
            )
            .await?["version"],
            1
        );

        let err = rpc(&db, &admin, "own_lecturer_matching_preferences", &[])
            .await
            .expect_err("expected 42501 for admin own_lecturer_matching_preferences");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = rpc(
            &db,
            &suitable,
            "save_lecturer_matching_preferences",
            &[json!(0), prefs.clone()],
        )
        .await
        .expect_err("expected 40001 for stale version");
        assert!(err.matches("40001"), "expected 40001, got {err}");

        assert_eq!(
            rpc(&db, &wrong_language, "own_lecturer_matching_preferences", &[]).await?
                ["teaching_languages"],
            json!([])
        );

        let err = db
            .actor(
                &expired,
                "select * from private.lecturer_matching_preferences",
            )
            .await
            .expect_err("expected 42501 reading private.lecturer_matching_preferences");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        // The course language informs matching. The company audience still controls access.
        let template = random_uuid();
        let language_job = random_uuid();
        let company = random_uuid();
        db.sql(&format!(
            "insert into public.course_templates(id,title)
    values ({},'Fictional English course');
    insert into public.organisations(id,name) values ({},'Fictional language company')",
            q(&template),
            q(&company),
        ))
        .await?;

        let course_payload = json!({
            "template_id": template,
            "organisation_id": company,
            "teaching_language": "en",
            "sessions": [
                { "starts_at": "2040-01-02T23:00:00Z", "ends_at": "2040-01-03T01:00:00Z" },
                { "starts_at": "2040-01-03T23:00:00Z", "ends_at": "2040-01-04T01:00:00Z" },
            ],
        });
        let course = db
            .actor(
                &admin,
                &format!(
                    "select public.save_course_run(null, {}::jsonb)",
                    q(&course_payload.to_string())
                ),
            )
            .await?;
        assert_eq!(
            db.sql(&format!(
                "select teaching_language from public.course_runs where id={}",
                q(&course)
            ))
            .await?,
            "en"
        );
        db.sql(&format!(
            "
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
    values ({},{},'Fictional English offer','Fictional customer','online','published',100,100,'EUR','fixed_total','Fictional terms');
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select {},id,starts_at,ends_at from public.course_sessions where course_run_id={};
    insert into public.job_requirements(job_id,topic_id) values ({},{});
  ",
            q(&language_job),
            q(&course),
            q(&language_job),
            q(&course),
            q(&language_job),
            q(&topic),
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select private.job_required_profile_matches({}, {})",
                q(&language_job),
                q(&suitable),
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.job_required_profile_matches({}, {})",
                q(&language_job),
                q(&wrong_language),
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.actor(
                &suitable,
                &format!("select count(*) from public.jobs where id={}", q(&language_job)),
            )
            .await?,
            "0"
        );

        let discover_english_offer = |who: String| {
            let db = db.clone();
            async move {
                rpc(
                    &db,
                    &who,
                    "job_discovery",
                    &[json!({ "q": "Fictional English offer" }), Value::Null, json!(5)],
                )
                .await
            }
        };

        let discovered = discover_english_offer(wrong_language.clone()).await?;
        let discovered_ids: Vec<&str> = discovered["items"]
            .as_array()
            .expect("items array")
            .iter()
            .map(|item| item["id"].as_str().expect("item id"))
            .collect();
        assert_eq!(discovered_ids, vec![language_job.as_str()]);
        assert_eq!(
            rpc(&db, &wrong_language, "job_detail", &[json!(language_job)]).await?["id"],
            language_job
        );

        db.sql(&format!(
            "update public.course_runs set own_lecturers_only=true where id={}",
            q(&course)
        ))
        .await?;
        assert_eq!(
            discover_english_offer(wrong_language.clone()).await?["items"],
            json!([])
        );
        let err = rpc(&db, &wrong_language, "job_detail", &[json!(language_job)])
            .await
            .expect_err("expected 42501 when own_lecturers_only=true");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        db.sql(&format!(
            "update public.course_runs set own_lecturers_only=false where id={}",
            q(&course)
        ))
        .await?;

        rpc(
            &db,
            &unattested,
            "save_lecturer_matching_preferences",
            &[json!(0), prefs],
        )
        .await?;

        for (user, expiry) in [
            (&expired, Some("2040-01-03T15:00:00Z")),
            (&suitable, Some("2040-01-04T01:00:00Z")),
            (&wrong_language, None),
            (&unattested, None),
        ] {
            let document = random_uuid();
            let version = random_uuid();
            db.sql(&format!(
                "
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ({},{},{},'personal','certificate','Qualification.txt','text/plain',3,'clean',{});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values ({},{},{},{},1,{},'Qualification.txt','text/plain',3,'clean',repeat('a',64));
    ",
                q(&document),
                q(user),
                q(user),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(user),
                q(&random_uuid()),
                q(&format!("fixture/{version}")),
            ))
            .await?;

            let bound = rpc(
                &db,
                user,
                "save_qualification_evidence",
                &[json!(topic), json!(version), json!(0), json!(random_uuid())],
            )
            .await?;
            if user != &unattested {
                let expiry_val = match expiry {
                    Some(ts) => json!(ts),
                    None => Value::Null,
                };
                rpc(
                    &db,
                    &admin,
                    "attest_qualification",
                    &[
                        json!(user),
                        json!(topic),
                        json!(true),
                        expiry_val,
                        bound["evidence"]["id"].clone(),
                        json!(1),
                        json!(random_uuid()),
                    ],
                )
                .await?;
            }
        }

        let requirement = json!({
            "qualification_topics": [topic],
            "teaching_languages": ["en"],
            "document_evidence_required": true,
        });
        let before = rpc(&db, &admin, "job_matching_requirements", &[json!(job)]).await?;
        let before_version = before["version"].as_i64().expect("before version");

        let err = rpc(
            &db,
            &expired,
            "save_job_matching_requirements",
            &[json!(job), json!(before_version), requirement.clone()],
        )
        .await
        .expect_err("expected 42501 for non-admin save_job_matching_requirements");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let saved = rpc(
            &db,
            &admin,
            "save_job_matching_requirements",
            &[json!(job), json!(before_version), requirement.clone()],
        )
        .await?;
        assert_eq!(saved["version"], before_version + 1);
        assert_eq!(saved["qualification_topics"], json!([topic]));

        let err = rpc(
            &db,
            &admin,
            "save_job_matching_requirements",
            &[json!(job), json!(before_version), requirement.clone()],
        )
        .await
        .expect_err("expected 40001 for stale job_matching_requirements version");
        assert!(err.matches("40001"), "expected 40001, got {err}");

        db.sql(&format!(
            "update public.jobs set status = 'published', urgent_reopened_at = now() where id = {}",
            q(&job)
        ))
        .await?;
        let version = rpc(&db, &admin, "job_lifecycle", &[json!(job)]).await?["version"].clone();
        let err = rpc(
            &db,
            &admin,
            "save_job_matching_requirements",
            &[json!(job), version, requirement],
        )
        .await
        .expect_err("expected 42501 on published job");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let rows = rpc(&db, &admin, "manual_assignment_candidates", &[json!(job)]).await?;
        let rows_arr = rows.as_array().expect("candidates array");
        assert_eq!(
            rows_arr[0]["id"], suitable,
            "configured guidance ranks a better fit ahead of alphabetically earlier profiles"
        );
        assert_eq!(
            rows_arr[0]["match_reasons"],
            json!(["subject", "format", "weekdays", "hours", "urgent"])
        );

        for lecturer in [&expired, &wrong_language, &unattested] {
            let row = rows_arr
                .iter()
                .find(|r| r["id"].as_str() == Some(lecturer.as_str()))
                .expect("lecturer row present");
            assert_eq!(row["eligibility"], "eligible");
            assert_eq!(
                db.sql(&format!(
                    "select private.job_required_profile_matches({},{})",
                    q(&job),
                    q(lecturer),
                ))
                .await?,
                "f"
            );
        }

        let expired_row = rows_arr
            .iter()
            .find(|r| r["id"].as_str() == Some(expired.as_str()))
            .expect("expired row present");
        assert_eq!(expired_row["match_reasons"], rows_arr[0]["match_reasons"]);

        let err = rpc(&db, &suitable, "manual_assignment_candidates", &[json!(job)])
            .await
            .expect_err("expected 42501 for lecturer calling manual_assignment_candidates");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            rpc(
                &db,
                &expired,
                "claim_job",
                &[json!(job), json!(random_uuid()), json!(1)],
            )
            .await?["status"],
            "confirmed",
            "an expired qualification does not prevent an otherwise eligible urgent claim"
        );

        let manual_version =
            rpc(&db, &admin, "job_lifecycle", &[json!(language_job)]).await?["version"].clone();
        let request = random_uuid();
        let accepted = rpc(
            &db,
            &admin,
            "manual_assign_job",
            &[
                json!(language_job),
                json!(wrong_language),
                json!(1),
                manual_version.clone(),
                json!(request),
            ],
        )
        .await?;
        assert_eq!(accepted["status"], "confirmed");
        let claim_id = accepted["claim_id"].as_str().expect("claim_id string");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id = {}",
                q(claim_id)
            ))
            .await?,
            "2"
        );

        // Later qualification expiry never rewrites or removes the committed claim.
        db.sql(&format!(
            "update public.lecturer_topics set verified = false where user_id = {} and topic_id = {}",
            q(&wrong_language),
            q(&topic),
        ))
        .await?;
        assert_eq!(
            rpc(
                &db,
                &admin,
                "manual_assign_job",
                &[
                    json!(language_job),
                    json!(wrong_language),
                    json!(1),
                    manual_version,
                    json!(request),
                ],
            )
            .await?["claim_id"],
            claim_id
        );
        println!("Lecturer matching SQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_lecturer_matching failed");
}
