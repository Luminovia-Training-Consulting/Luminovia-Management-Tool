//! Ported from `scripts/company-lecturer-block-db-tests.mjs`.
//! Exact local migration replay, scoped roles, receipt races and new assignment guards.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::random_uuid;

const LIST: &str = "company_lecturer_blocks";
const WRITE: &str = "set_company_lecturer_block";
const DIRECTORY: &str = "academy_lecturer_block_organisations";

fn endpoint(name: &str) -> String {
    format!("/rest/v1/rpc/{name}")
}

fn gate(name: &str, method: &str) -> String {
    format!(
        "set local request.path={};\n  set local request.method={}; select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
    )
}

fn assert_schema(
    docs: &ContractValidator,
    name: &str,
    method: &str,
    data: &Value,
) -> Result<(), QaError> {
    docs.validate_path_response(&endpoint(name), method, 200, data)
}

#[tokio::test]
async fn db_company_lecturer_block() {
    if !qa::require_portal_test_mode("db_company_lecturer_block") {
        return;
    }

    for edition in ["internal", "customer-self-hosted", "customer-managed"] {
        run_company_lecturer_block_edition(edition)
            .await
            .unwrap_or_else(|err| panic!("db_company_lecturer_block ({edition}) failed: {err}"));
    }
}

async fn run_company_lecturer_block_edition(edition: &'static str) -> Result<(), QaError> {
    with_default_test_database("company_lecturer_block", |db| async move {
        let org = random_uuid();
        let other = random_uuid();
        let course = random_uuid();
        let outside_course = random_uuid();
        let next_course = random_uuid();
        let template = random_uuid();
        let teacher = random_uuid();
        let other_teacher = random_uuid();
        let staff = random_uuid();
        let contact = random_uuid();
        let foreign = random_uuid();
        let learner = random_uuid();
        let job = random_uuid();
        let outside_job = random_uuid();
        let next_job = random_uuid();
        let company_request = random_uuid();
        let request_job = random_uuid();
        let request_only_job = random_uuid();
        let unlinked_job = random_uuid();
        let chat_room = random_uuid();
        let course_chat_room = random_uuid();
        let lounge_room = random_uuid();
        let request_id = random_uuid();

        let academy = edition != "internal";
        let docs = if academy {
            ContractValidator::academy()
        } else {
            ContractValidator::portal()
        };

        let now = now_ms();
        let date = |after_days: f64| -> Result<String, QaError> {
            let offset = (after_days * 86_400_000.0).round() as i64;
            format_utc_millis(now + offset)
        };

        let claims = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "2a".repeat(20),
            issued_at: date(-2.0)?,
            starts_at: date(-1.0)?,
            expires_at: date(2.0)?,
            grace_until: date(5.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 12,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 100,
            },
        };

        if academy {
            let keys = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&claims, &keys.signing_key)?;
            let expected = AcademyExpected::from(&claims);
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: keys.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope,
                    public_key: keys.verifying_key,
                    expected,
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
        }

        let users = [
            (&teacher, "lecturer", "Instructor One"),
            (&other_teacher, "lecturer", "Instructor Two"),
            (&staff, "management", "Course Manager"),
            (&contact, "client", "Company Contact"),
            (&foreign, "client", "Other Contact"),
            (&learner, "participant", "Enrolled Learner"),
        ];

        let auth_values = users
            .iter()
            .map(|(id, _, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role, _)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let profile_updates = users
            .iter()
            .map(|(id, _, name)| {
                format!(
                    "update public.profiles set display_name={} where id={};",
                    q(name),
                    q(id)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let course_session_values = [&course, &next_course, &outside_course]
            .iter()
            .enumerate()
            .map(|(i, id)| {
                Ok(format!(
                    "({},{},{})",
                    q(id),
                    q(&date((i + 6) as f64)?),
                    q(&date(i as f64 + 6.1)?),
                ))
            })
            .collect::<Result<Vec<_>, QaError>>()?
            .join(",");

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values {auth_values};
      insert into public.user_roles(user_id,role) values {role_values};
      {profile_updates}
      insert into public.organisations(id,name) values ({org_q},'Fixture Company'),({other_q},'Separate Company');
      insert into public.client_organisation_memberships(user_id,organisation_id) values({contact_q},{org_q}),({foreign_q},{other_q});
      insert into public.course_templates(id,title) values({template_q},'Course template');
      insert into public.course_runs(id,template_id,organisation_id,published)
      values ({course_q},{template_q},{org_q},true),({next_course_q},{template_q},{org_q},true),({outside_course_q},{template_q},{other_q},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values {course_session_values};
    ",
            org_q = q(&org),
            other_q = q(&other),
            contact_q = q(&contact),
            foreign_q = q(&foreign),
            template_q = q(&template),
            course_q = q(&course),
            next_course_q = q(&next_course),
            outside_course_q = q(&outside_course),
        ))
        .await?;

        let arguments_for = |course_id: &str, key: &str| {
            [course_id, teacher.as_str(), key]
                .into_iter()
                .map(q)
                .collect::<Vec<_>>()
                .join(",")
        };
        let call = |who: &str, name: &str, args: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("{} select to_jsonb(public.{name}({args}));", gate(name, method));
            async move { db.actor_json(&who, &stmt).await }
        };
        let read_blocks = |who: &str, company: &str, search: &str| {
            let args = [company, search].into_iter().map(q).collect::<Vec<_>>().join(",");
            call(who, LIST, &args, "GET")
        };
        let set_block = |who: &str, wanted: bool, version: i64, company: &str, target: &str| {
            let args = format!("{},{},{wanted},{version}", q(company), q(target));
            call(who, WRITE, &args, "POST")
        };
        let discover_jobs = |filters: Value| {
            let mut merged = serde_json::Map::new();
            merged.insert("q".to_owned(), json!("Fixture offer"));
            merged.insert("currency".to_owned(), json!("EUR"));
            merged.insert("unit".to_owned(), json!("per_day"));
            merged.insert("include_history".to_owned(), json!(true));
            if let Some(obj) = filters.as_object() {
                for (k, v) in obj {
                    merged.insert(k.clone(), v.clone());
                }
            }
            let args = format!("p_filters => {}::jsonb", q(&Value::Object(merged).to_string()));
            call(&teacher, "job_discovery", &args, "POST")
        };

        let mut offer_materials: Vec<Value> = Vec::new();
        let material_visibility = |materials: &[Value], who: &str| {
            let ids = materials
                .iter()
                .map(|m| q(m["document_id"].as_str().expect("document_id")))
                .collect::<Vec<_>>()
                .join(",");
            let db = db.clone();
            let who = who.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "select jsonb_build_array(\n        (select count(*) from public.documents where id in ({ids})),\n        (select count(*) from public.document_versions where document_id in ({ids}))\n      );"
                    ),
                )
                .await
            }
        };

        let original_claim: String;
        if academy {
            let assignment = call(
                &staff,
                "academy_assign_course_instructor",
                &arguments_for(&course, &request_id),
                "POST",
            )
            .await?;
            assert_eq!(assignment["status"], "confirmed");
            original_claim = assignment["claim_id"]
                .as_str()
                .expect("claim_id string")
                .to_owned();
            let outside = call(
                &staff,
                "academy_assign_course_instructor",
                &arguments_for(&outside_course, &random_uuid()),
                "POST",
            )
            .await?;
            assert_eq!(outside["status"], "confirmed");

            let choices = db
                .actor_json(
                    &contact,
                    &format!(
                        "{} select coalesce(jsonb_agg(to_jsonb(item)),'[]'::jsonb) from public.{DIRECTORY}() item;",
                        gate(DIRECTORY, "GET")
                    ),
                )
                .await?;
            assert_schema(docs, DIRECTORY, "get", &choices)?;
            assert_eq!(choices, json!([{ "id": org, "name": "Fixture Company" }]));

            let err = db
                .actor(
                    &contact,
                    &format!(
                        "{} select * from public.{DIRECTORY}();",
                        gate(DIRECTORY, "POST")
                    ),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        } else {
            let make_job = |id: &str, run: Option<&str>| {
                let run_sql = run.map_or_else(|| "null".to_owned(), q);
                format!(
                    "({},{run_sql},'Fixture offer','Fixture Company','online','published',1,100,100,'EUR','per_day','Test terms')",
                    q(id)
                )
            };
            original_claim = random_uuid();
            let jobs_values = [
                make_job(&job, Some(&course)),
                make_job(&next_job, Some(&next_course)),
                make_job(&outside_job, Some(&outside_course)),
                make_job(&request_job, None),
                make_job(&request_only_job, None),
                make_job(&unlinked_job, None),
            ]
            .join(",");
            db.sql(&format!(
                "
        insert into private.company_premium_settings(organisation_id,enabled) values({org_q},true),({other_q},true);
        insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,capacity,amount,total_amount,currency,rate_unit,terms)
        values {jobs_values};
        insert into private.client_course_requests(id,organisation_id,requested_by,client_id,payload,creation_options,job_id)
          values({company_request_q},{org_q},{contact_q},{rand_client_q},'{{}}','{{}}',{request_only_job_q});
        insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_total_amount,
          lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version)
          values({request_job_q},{org_q},100,100,0,0,0,'EUR','role_split',50,50,1);
        insert into private.lecturer_compensation(user_id,mode,currency,version) values({teacher_q},'daily','AUD',2);
        insert into public.job_sessions(job_id,starts_at,ends_at)
        values ({next_job_q},{d7},{d71}),({outside_job_q},{d8},{d81});
        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values({claim_q},{job_q},{teacher_q},{rand_claim_q},100,100,'EUR','per_day','Test terms',1);
        insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
        values({claim_q},{teacher_q},{d6},{d61});
        insert into public.chat_rooms(id,job_id) values({chat_room_q},{job_q});
        insert into public.chat_rooms(id,kind,owner_id,course_run_id)
        values({course_chat_room_q},'participant_course',{staff_q},{course_q});
        insert into public.chat_members(room_id,user_id) values({course_chat_room_q},{teacher_q})
        on conflict do nothing;
        insert into public.chat_rooms(id,kind) values({lounge_room_q},'general')
        on conflict do nothing;
        insert into public.chat_members(room_id,user_id)
        select id,{teacher_q} from public.chat_rooms where kind='general'
        on conflict do nothing;
        update public.chat_members set removed_at=null where room_id={chat_room_q} and user_id={teacher_q};
        insert into public.chat_members(room_id,user_id) values({chat_room_q},{teacher_q}) on conflict do nothing;
      ",
                org_q = q(&org),
                other_q = q(&other),
                company_request_q = q(&company_request),
                contact_q = q(&contact),
                rand_client_q = q(&random_uuid()),
                request_only_job_q = q(&request_only_job),
                request_job_q = q(&request_job),
                teacher_q = q(&teacher),
                next_job_q = q(&next_job),
                d7 = q(&date(7.0)?),
                d71 = q(&date(7.1)?),
                outside_job_q = q(&outside_job),
                d8 = q(&date(8.0)?),
                d81 = q(&date(8.1)?),
                claim_q = q(&original_claim),
                job_q = q(&job),
                rand_claim_q = q(&random_uuid()),
                d6 = q(&date(6.0)?),
                d61 = q(&date(6.1)?),
                chat_room_q = q(&chat_room),
                course_chat_room_q = q(&course_chat_room),
                staff_q = q(&staff),
                course_q = q(&course),
                lounge_room_q = q(&lounge_room),
            ))
            .await?;

            for (offer, scope) in [
                (&next_job, "job_before"),
                (&job, "job_after"),
                (&outside_job, "job_before"),
            ] {
                let res = call(
                    &staff,
                    "reserve_document",
                    &format!(
                        "{},'text/plain',5,{},'material',null,{},{}",
                        q(&format!("{scope}.txt")),
                        q(scope),
                        q(offer),
                        q(&random_uuid()),
                    ),
                    "POST",
                )
                .await?;
                offer_materials.push(res);
            }

            assert_eq!(
                material_visibility(&offer_materials, &teacher).await?,
                json!([3, 3])
            );
            assert_eq!(
                material_visibility(&offer_materials, &other_teacher).await?,
                json!([2, 2])
            );
            assert_eq!(
                material_visibility(&offer_materials, &learner).await?,
                json!([0, 0])
            );

            let topic = "fbb0c720-bcdf-4c96-aac4-16931325ba01";
            db.sql(&format!(
                "insert into public.job_requirements(job_id,topic_id) values({},{});",
                q(&next_job),
                q(topic),
            ))
            .await?;
            // The advertised topic guides lecturers within the offer's existing audience.
            assert_eq!(
                material_visibility(&offer_materials, &teacher).await?,
                json!([3, 3])
            );
            db.sql(&format!(
                "delete from public.job_requirements where job_id={};",
                q(&next_job)
            ))
            .await?;

            assert_eq!(
                call(
                    &teacher,
                    "claim_job",
                    &format!("{},{},1", q(&request_job), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "quote_unavailable"
            );

            let sorted = discover_jobs(json!({ "sort": "rate_asc" })).await?;
            let known_unpriced_offer = sorted["items"]
                .as_array()
                .expect("items array")
                .iter()
                .find(|item| item["id"] == request_job.as_str())
                .expect("Price sorting retains an authorized offer with no quote");
            assert_eq!(known_unpriced_offer["amount"], Value::Null);
            assert_eq!(known_unpriced_offer["total_amount"], Value::Null);

            let price_bound = discover_jobs(json!({ "sort": "rate_asc", "min_rate": 0 })).await?;
            assert!(
                !price_bound["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .any(|item| item["id"] == request_job.as_str())
            );
        }

        let initial = read_blocks(&contact, &org, "").await?;
        assert_schema(docs, LIST, "get", &initial)?;
        let entry = |blocked: bool, version: i64| {
            json!({
                "lecturer_id": teacher,
                "display_name": "Instructor One",
                "blocked": blocked,
                "version": version,
            })
        };
        assert_eq!(
            initial,
            json!({
                "organisation_id": org,
                "can_write": true,
                "rows": [entry(false, 0)],
                "more": false,
            })
        );
        assert_eq!(
            read_blocks(&contact, &org, "no match").await?["rows"],
            json!([])
        );
        assert_eq!(
            read_blocks(&staff, &org, "").await?["rows"]
                .as_array()
                .expect("rows array")
                .len(),
            2
        );

        for denied in [
            read_blocks(&foreign, &org, "").await,
            read_blocks(&teacher, &org, "").await,
            read_blocks(&learner, &org, "").await,
            set_block(&contact, true, 0, &org, &other_teacher).await,
            set_block(&foreign, true, 0, &org, &teacher).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        let err = db
            .actor(&contact, "select * from private.company_lecturer_blocks")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            call(&teacher, "course_workspace", &q(&course), "POST").await?["access"]["teacher"],
            true
        );

        let group = if academy {
            call(&staff, "academy_ensure_course_chat", &q(&course), "POST")
                .await?
                .as_str()
                .expect("group uuid")
                .to_owned()
        } else {
            course_chat_room.clone()
        };
        let send_course_message = || {
            let args = [&group, "Fictional protected course message", &random_uuid()]
                .into_iter()
                .map(q)
                .collect::<Vec<_>>()
                .join(",");
            call(&teacher, "send_course_chat_message", &args, "POST")
        };
        let own_history = || call(&teacher, "course_chat_messages", &q(&group), "POST");

        let original_message = send_course_message().await?;
        assert!(
            own_history()
                .await?
                .as_array()
                .expect("history array")
                .iter()
                .any(|item| item["id"] == original_message)
        );
        let activity_count = || {
            let db = db.clone();
            let teacher = teacher.clone();
            let stmt = format!(
                "select count(*) from public.course_chat_activity where room_id={};",
                q(&group)
            );
            async move { db.actor(&teacher, &stmt).await }
        };
        assert_eq!(activity_count().await?, "1");

        let (r0, r1, r2, r3, r4) = tokio::join!(
            set_block(&contact, true, 0, &org, &teacher),
            set_block(&contact, true, 0, &org, &teacher),
            set_block(&contact, true, 0, &org, &teacher),
            set_block(&contact, true, 0, &org, &teacher),
            set_block(&contact, true, 0, &org, &teacher),
        );
        for res in [r0, r1, r2, r3, r4] {
            let value = res?;
            assert_schema(docs, WRITE, "post", &value)?;
            assert_eq!(value, entry(true, 1));
        }
        assert_eq!(read_blocks(&staff, &org, "").await?["rows"][0], entry(true, 1));
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='company.lecturer_blocked'")
                .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(&original_claim)
            ))
            .await?,
            "confirmed"
        );
        for denied_res in [
            call(&teacher, "course_workspace", &q(&course), "POST").await,
            own_history().await,
            send_course_message().await,
        ] {
            let err = denied_res.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        assert_eq!(activity_count().await?, "0");
        assert!(
            !call(&teacher, "my_course_workspaces", "", "POST")
                .await?
                .as_array()
                .expect("workspaces array")
                .iter()
                .any(|item| item["id"] == course.as_str())
        );
        assert_eq!(
            call(&staff, "course_workspace", &q(&course), "POST").await?["access"]["manager"],
            true
        );

        // Separate courses and independent company roles survive the restriction.
        let outside_view = call(&teacher, "my_course_workspaces", "", "POST").await?;
        assert_eq!(
            outside_view
                .as_array()
                .expect("workspaces array")
                .iter()
                .any(|item| item["id"] == outside_course.as_str()),
            academy
        );
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'client');\n      insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
            q(&teacher),
            q(&teacher),
            q(&org),
        ))
        .await?;
        let combined = call(&teacher, "course_workspace", &q(&course), "POST").await?;
        assert_eq!(combined["access"]["client"], true);
        assert_eq!(combined["access"]["teacher"], false);
        if !academy {
            assert!(
                own_history()
                    .await?
                    .as_array()
                    .expect("history array")
                    .iter()
                    .any(|item| item["id"] == original_message)
            );
            assert_eq!(activity_count().await?, "1");
            assert_eq!(
                db.actor(
                    &teacher,
                    "select count(*) from public.chat_rooms where kind='general';"
                )
                .await?,
                "1"
            );
        }
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=clock_timestamp()\n      where user_id={} and organisation_id={};",
            q(&teacher),
            q(&org),
        ))
        .await?;
        let err = call(&teacher, "course_workspace", &q(&course), "POST")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        if academy {
            assert_eq!(
                call(
                    &staff,
                    "academy_assign_course_instructor",
                    &arguments_for(&course, &request_id),
                    "POST",
                )
                .await?,
                json!({ "status": "confirmed", "claim_id": original_claim })
            );
            assert_eq!(
                call(
                    &staff,
                    "academy_assign_course_instructor",
                    &arguments_for(&next_course, &random_uuid()),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            let candidates = call(
                &staff,
                "academy_course_instructor_candidates",
                &format!("{},''", q(&next_course)),
                "POST",
            )
            .await?;
            assert!(
                !candidates
                    .as_array()
                    .expect("candidates array")
                    .iter()
                    .any(|candidate| candidate["id"] == teacher.as_str())
            );
        } else {
            assert_eq!(
                material_visibility(&offer_materials, &teacher).await?,
                json!([1, 1])
            );
            assert_eq!(
                material_visibility(&offer_materials, &staff).await?,
                json!([3, 3])
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.jobs where id in ({},{},{},{});",
                        q(&job),
                        q(&next_job),
                        q(&request_job),
                        q(&request_only_job),
                    ),
                )
                .await?,
                "0"
            );
            let expected_ids: BTreeSet<&str> = [outside_job.as_str(), unlinked_job.as_str()]
                .into_iter()
                .collect();
            for sort in ["newest", "rate_asc"] {
                let discovery = discover_jobs(json!({ "sort": sort })).await?;
                let actual_ids: BTreeSet<&str> = discovery["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .map(|item| item["id"].as_str().expect("item id"))
                    .collect();
                assert_eq!(actual_ids, expected_ids);
            }
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id={};", q(&outside_job)),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.course_runs where id={};",
                        q(&course)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.assignment_sessions where claim_id={};",
                        q(&original_claim)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                call(
                    &teacher,
                    "assignment_calendar_metadata",
                    &format!("array[{}::uuid]", q(&job)),
                    "POST",
                )
                .await?,
                json!([])
            );
            assert_eq!(
                call(&teacher, "assignment_confirmation", &q(&original_claim), "POST").await?
                    ["data"]["claim_id"],
                original_claim
            );
            let err = call(&teacher, "job_waitlist", &q(&next_job), "POST")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                call(
                    &teacher,
                    "claim_job",
                    &format!("{},{},1", q(&request_job), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select private.can_access_chat_room({});", q(&chat_room)),
                )
                .await?,
                "f"
            );
            assert_eq!(
                call(
                    &teacher,
                    "claim_job",
                    &format!("{},{},1", q(&next_job), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            assert_eq!(
                call(
                    &staff,
                    "manual_assign_job",
                    &format!("{},{},1,1,{}", q(&next_job), q(&teacher), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            let err = db
                .sql(&format!(
                    "insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n        values({},{},{},100,100,'EUR','per_day','Test terms',1);",
                    q(&next_job),
                    q(&teacher),
                    q(&random_uuid()),
                ))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let err = set_block(&staff, false, 0, &org, &teacher)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            set_block(&staff, false, 1, &org, &teacher).await?,
            entry(false, 2)
        );
        assert_eq!(
            set_block(&staff, false, 1, &org, &teacher).await?,
            entry(false, 2)
        );
        assert_eq!(
            call(&teacher, "course_workspace", &q(&course), "POST").await?["access"]["teacher"],
            true
        );
        assert!(
            own_history()
                .await?
                .as_array()
                .expect("history array")
                .iter()
                .any(|item| item["id"] == original_message)
        );
        assert_eq!(activity_count().await?, "1");
        let sent_after_unblock = send_course_message().await?;
        assert!(sent_after_unblock.as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='company.lecturer_unblocked'")
                .await?,
            "1"
        );

        if academy {
            let mut grace = claims.clone();
            grace.issued_at = date(-1.0)?;
            grace.starts_at = date(-0.9)?;
            grace.expires_at = date(-0.5)?;
            let grace_json = serde_json::to_string(&grace)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&grace_json)
            ))
            .await?;
            assert_eq!(read_blocks(&contact, &org, "").await?["can_write"], false);
            let err = set_block(&contact, true, 2, &org, &teacher)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        } else {
            assert_eq!(
                material_visibility(&offer_materials, &teacher).await?,
                json!([3, 3])
            );
            // Wait until the block transaction owns the same lecturer lock used by
            // claiming. The concurrent claim must observe the committed restriction.
            let db_blocking = db.clone();
            let contact_clone = contact.clone();
            let org_clone = org.clone();
            let teacher_clone = teacher.clone();
            let blocking = tokio::spawn(async move {
                db_blocking
                    .actor(
                        &contact_clone,
                        &format!(
                            "{}\n        select public.{WRITE}({},{},true,2);\n        select pg_sleep(1);",
                            gate(WRITE, "POST"),
                            q(&org_clone),
                            q(&teacher_clone),
                        ),
                    )
                    .await
            });
            let mut held = false;
            for _ in 0..20 {
                held = db
                    .sql(&format!(
                        "select not pg_try_advisory_xact_lock(hashtextextended({},0));",
                        q(&teacher),
                    ))
                    .await?
                    == "t";
                if held {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            assert!(held);
            let attempt = call(
                &teacher,
                "claim_job",
                &format!("{},{},1", q(&next_job), q(&random_uuid())),
                "POST",
            );
            let (blocking_res, attempt_res) = tokio::join!(blocking, attempt);
            blocking_res.map_err(|e| QaError::new(format!("blocking task panicked: {e}")))??;
            assert_eq!(attempt_res?["status"], "not_eligible");
            assert_eq!(
                set_block(&staff, false, 3, &org, &teacher).await?,
                entry(false, 4)
            );
        }

        let roster = |who: &str, company: &str| {
            call(who, "company_lecturer_roster", &q(company), "GET")
        };
        let link_lecturer = |who: &str, remove: bool, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "{} select public.set_company_lecturer({},{},{remove});",
                gate("set_company_lecturer", "POST"),
                q(&org),
                q(target),
            );
            async move { db.actor(&who, &stmt).await }
        };

        if academy {
            let err = roster(&contact, &org).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        } else {
            let admin = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values({},'roster-admin@example.invalid',now());\n        insert into public.user_roles(user_id,role) values({},'admin');",
                q(&admin),
                q(&admin),
            ))
            .await?;
            let version = db
                .sql("select coalesce((select version from private.compensation_policy),0)")
                .await?;
            call(
                &admin,
                "configure_compensation_policy",
                &format!("31,73,{version}"),
                "POST",
            )
            .await?;
            let roster_request_id = random_uuid();
            let audience_request = json!({
                "title": "Fictional private teaching offer",
                "description": "Teach a fictional introductory training session.",
                "delivery_type": "online",
                "time_zone": "Europe/Berlin",
                "own_lecturers_only": true,
                "sessions": [{"starts_at": date(18.0)?, "ends_at": date(18.1)?}],
            });
            let submit = |payload: Value| {
                let args = format!(
                    "{},{},{}",
                    q(&org),
                    q(&payload.to_string()),
                    q(&roster_request_id),
                );
                call(&contact, "create_client_request", &args, "POST")
            };
            assert_eq!(
                roster(&contact, &org).await?,
                json!({"members": [], "candidates": [], "can_add": false})
            );
            let err = roster(&foreign, &org).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = submit(audience_request.clone())
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            let err = link_lecturer(&contact, false, &other_teacher)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert!(
                roster(&staff, &org).await?["candidates"]
                    .as_array()
                    .expect("candidates array")
                    .iter()
                    .any(|item| item["id"] == other_teacher.as_str())
            );
            let err = link_lecturer(&staff, false, &learner)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            link_lecturer(&staff, false, &other_teacher).await?;
            assert_eq!(
                roster(&contact, &org).await?["members"]
                    .as_array()
                    .expect("members array")
                    .iter()
                    .map(|item| item["id"].clone())
                    .collect::<Vec<_>>(),
                vec![json!(other_teacher)]
            );
            assert_eq!(roster(&contact, &org).await?["candidates"], json!([]));

            let mut invalid_bool = audience_request.clone();
            invalid_bool["own_lecturers_only"] = json!("true");
            let err = submit(invalid_bool).await.expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let request_val = submit(audience_request.clone()).await?;
            let request = request_val
                .as_str()
                .expect("request uuid string")
                .to_owned();
            assert_eq!(submit(audience_request.clone()).await?, request_val);

            let exact_request = || {
                let db = db.clone();
                let contact = contact.clone();
                let stmt = format!(
                    "{} select jsonb_agg(row)\n         from public.client_requests({},{}) row;",
                    gate("client_requests", "GET"),
                    q(&org),
                    q(&request),
                );
                async move { db.actor_json(&contact, &stmt).await }
            };
            let awaiting_publication = exact_request().await?;
            let awaiting_arr = awaiting_publication
                .as_array()
                .expect("awaiting_publication array");
            assert_eq!(awaiting_arr.len(), 1);
            assert_eq!(awaiting_arr[0]["id"], request.as_str());
            assert_eq!(awaiting_arr[0]["gross_amount"], Value::Null);
            assert_eq!(awaiting_arr[0]["gross_total_amount"], Value::Null);

            let mut non_private = audience_request.clone();
            non_private["own_lecturers_only"] = json!(false);
            let err = submit(non_private).await.expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let restricted_job = call(
                &admin,
                "publish_client_request",
                &format!("{},null,'Reviewed terms',false,null", q(&request)),
                "POST",
            )
            .await?
            .as_str()
            .expect("restricted_job uuid")
            .to_owned();
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.jobs where id={}",
                        q(&restricted_job)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                call(&other_teacher, "job_detail", &q(&restricted_job), "POST").await?["id"],
                restricted_job.as_str()
            );
            let err = call(&teacher, "job_detail", &q(&restricted_job), "POST")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert!(
                !discover_jobs(json!({ "q": "Fictional private teaching offer" }))
                    .await?["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .any(|item| item["id"] == restricted_job.as_str())
            );
            assert_eq!(
                call(
                    &teacher,
                    "claim_job",
                    &format!("{},{},1", q(&restricted_job), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            let detail = call(&other_teacher, "job_detail", &q(&restricted_job), "POST").await?;
            assert_eq!(detail["company_internal"], true);
            assert_eq!(detail["amount"], Value::Null);
            assert_eq!(detail["total_amount"], Value::Null);
            assert_eq!(detail["requires_contract"], false);

            let request_view = db
                .actor_json(
                    &contact,
                    &format!(
                        "{} select jsonb_agg(row) from public.client_requests({}) row;",
                        gate("client_requests", "GET"),
                        q(&org),
                    ),
                )
                .await?;
            let request_row = request_view
                .as_array()
                .expect("request_view array")
                .iter()
                .find(|row| row["id"] == request.as_str())
                .expect("matching request row")
                .clone();
            assert_eq!(request_row["gross_amount"], Value::Null);
            assert_eq!(request_row["gross_total_amount"], Value::Null);
            assert_eq!(exact_request().await?, json!([request_row]));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_commission_offers where job_id={}",
                    q(&restricted_job)
                ))
                .await?,
                "0"
            );
            let price_filtered = call(
                &other_teacher,
                "job_discovery",
                "p_filters => '{\"currency\":\"EUR\",\"min_total\":1}'::jsonb",
                "POST",
            )
            .await?;
            assert!(
                !price_filtered["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .any(|item| item["id"] == restricted_job.as_str())
            );
            assert_eq!(
                call(
                    &admin,
                    "publish_client_request",
                    &format!("{},50,'Reviewed terms',true,null", q(&request)),
                    "POST",
                )
                .await?,
                restricted_job.as_str()
            );
            let err = call(
                &admin,
                "set_job_commission",
                &format!("{},100,100,50", q(&restricted_job)),
                "POST",
            )
            .await
            .expect_err("expected 22023|23514");
            assert!(err.matches("22023") || err.matches("23514"), "{err}");

            let err = link_lecturer(&foreign, true, &other_teacher)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            link_lecturer(&contact, true, &other_teacher).await?;
            assert_eq!(
                roster(&contact, &org).await?["members"]
                    .as_array()
                    .expect("members array")
                    .len(),
                0
            );
            let err = call(&other_teacher, "job_detail", &q(&restricted_job), "POST")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                call(
                    &other_teacher,
                    "claim_job",
                    &format!("{},{},1", q(&restricted_job), q(&random_uuid())),
                    "POST",
                )
                .await?["status"],
                "not_eligible"
            );
            link_lecturer(&staff, false, &other_teacher).await?;

            let terms_version = detail["terms_version"].as_i64().expect("terms_version");
            let claim_internal = |operation: &str| {
                call(
                    &other_teacher,
                    "claim_job",
                    &format!("{},{},{terms_version}", q(&restricted_job), q(operation)),
                    "POST",
                )
            };
            takeover_company_fixture(&db, &admin, &org).await?;
            assert_eq!(
                claim_internal(&random_uuid()).await?["status"],
                "prerequisite_missing"
            );
            takeover_lecturer_fixtures(&db, &[other_teacher.as_str()], true).await?;
            let operation = random_uuid();
            let internal_claim = claim_internal(&operation).await?;
            assert_eq!(internal_claim["status"], "confirmed");
            let internal_claim_id = internal_claim["claim_id"]
                .as_str()
                .expect("internal claim_id")
                .to_owned();
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.claim_revenue_ledger where claim_id={}",
                    q(&internal_claim_id)
                ))
                .await?,
                "0"
            );
            let earnings = db
                .actor_json(
                    &other_teacher,
                    &format!(
                        "{} select coalesce(jsonb_agg(row),'[]') from public.finance_earnings(false) row;",
                        gate("finance_earnings", "GET")
                    ),
                )
                .await?;
            assert!(
                !earnings
                    .as_array()
                    .expect("earnings array")
                    .iter()
                    .any(|row| row["claim_id"] == internal_claim_id.as_str())
            );
            let err = db
                .sql(&format!(
                    "insert into public.invoice_items(claim_id, invoice_id) values({}, {})",
                    q(&internal_claim_id),
                    q(&random_uuid()),
                ))
                .await
                .expect_err("expected billing error");
            assert!(
                err.matches("Internal company assignments are not billed"),
                "{err}"
            );
            let err = db
                .sql(&format!(
                    "insert into private.invoice_review_requests(claim_id, requested_by, request_id, reason) values({}, {}, {}, 'partial_delivery')",
                    q(&internal_claim_id),
                    q(&other_teacher),
                    q(&random_uuid()),
                ))
                .await
                .expect_err("expected billing error");
            assert!(
                err.matches("Internal company assignments are not billed"),
                "{err}"
            );
            println!("PASS internal company acceptance has neither payout, commission nor invoicing");

            link_lecturer(&contact, true, &other_teacher).await?;
            assert_eq!(
                call(&other_teacher, "job_detail", &q(&restricted_job), "POST").await?["id"],
                restricted_job.as_str()
            );
            assert_eq!(
                claim_internal(&operation).await?["claim_id"],
                internal_claim_id.as_str()
            );
            println!(
                "PASS company-only publication, marketplace isolation and live lecturer roster revocation"
            );
        }

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=clock_timestamp() where user_id={} and organisation_id={};",
            q(&contact),
            q(&org),
        ))
        .await?;
        let err = read_blocks(&contact, &org, "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS {edition}: scoped company and management restrictions, retry, mixed roles, assignment denials, retention and unblock."
        );
        Ok(())
    })
    .await
}
