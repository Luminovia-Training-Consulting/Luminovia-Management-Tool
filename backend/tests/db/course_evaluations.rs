//! Ported from `scripts/course-evaluations-db-tests.mjs`.
//! Replays actual migrations and proves role-separated completed-course evaluations.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn gate(name: &str, method: &str, profile: &str) -> String {
    let headers = json!({ "accept-profile": profile }).to_string();
    format!(
        "set local request.path={}; set local request.method={};\n     set local request.headers={};select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
        q(&headers),
    )
}

fn sql_value(entry: &Value) -> String {
    match entry {
        Value::Null => "null".to_owned(),
        Value::String(s) => q(s),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => q(&other.to_string()),
    }
}

fn command(name: &str, args: &[Value]) -> String {
    let joined = args.iter().map(sql_value).collect::<Vec<_>>().join(",");
    format!("select to_jsonb(public.{name}({joined}))")
}

fn assert_denied<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501 denial");
    assert!(err.matches("42501"), "expected 42501, got {err}");
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq(actual, expected),
        "JSON mismatch:\n  actual: {actual}\nexpected: {expected}"
    );
}

async fn run_course_evaluations_edition(edition: &str) -> Result<(), QaError> {
    let edition = edition.to_owned();
    with_default_test_database("course_evaluations", move |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let colleague = random_uuid();
        let foreign_teacher = random_uuid();
        let learner = random_uuid();
        let peer_learner = random_uuid();
        let withdrawn = random_uuid();
        let company = random_uuid();
        let foreign_company = random_uuid();
        let legacy_learner = random_uuid();

        let organisation = random_uuid();
        let foreign_organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let future_run = random_uuid();
        let foreign_run = random_uuid();
        let class_id = random_uuid();
        let foreign_class = random_uuid();
        let late_session = random_uuid();
        let second_run = random_uuid();

        let identities = [
            (&admin, "admin", "Fictional admin"),
            (&manager, "management", "Fictional manager"),
            (&teacher, "lecturer", "Fictional instructor A"),
            (&colleague, "lecturer", "Fictional instructor B"),
            (&foreign_teacher, "lecturer", "Fictional outsider"),
            (&learner, "participant", "Fictional learner A"),
            (&peer_learner, "participant", "Fictional learner B"),
            (&withdrawn, "participant", "Fictional withdrawn learner"),
            (&legacy_learner, "participant", "Fictional legacy learner"),
            (&company, "client", "Fictional contact"),
            (&foreign_company, "client", "Fictional foreign contact"),
        ];

        let now = now_ms();
        let date = |n: i64| format_utc_millis(now + n * 86_400_000);
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.clone(),
            release_commit: "56".repeat(20),
            issued_at: date(-5)?,
            starts_at: date(-4)?,
            expires_at: date(4)?,
            grace_until: date(5)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 40,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 50,
            },
        };
        if edition != "internal" {
            let vendor = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &vendor.signing_key)?;
            let expected = AcademyExpected::from(&terms);
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: vendor.verifying_key,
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
                    public_key: vendor.verifying_key,
                    expected,
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
        }

        let user_rows = identities
            .iter()
            .map(|(id, _, _)| format!("({}, {},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_rows = identities
            .iter()
            .map(|(id, role, _)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let name_rows = identities
            .iter()
            .map(|(id, _, label)| format!("({}::uuid,{})", q(id), q(label)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
          insert into auth.users(id,email,email_confirmed_at) values
            {user_rows};
          insert into public.user_roles(user_id,role) values
            {role_rows};
          update public.profiles profile set display_name = names.label
          from (values {name_rows}) names(id,label)
          where profile.id = names.id;
          insert into public.organisations(id,name) values
            ({organisation},'Fictional course company'),({foreign_organisation},'Fictional other company');
          insert into public.client_organisation_memberships(user_id,organisation_id) values
            ({company},{organisation}),({foreign_company},{foreign_organisation});
          insert into public.course_templates(id,title) values ({template},'Fictional training');
          insert into public.course_runs(id,template_id,organisation_id) values
            ({run},{template},{organisation}),({future_run},{template},{organisation}),
            ({foreign_run},{template},{foreign_organisation}),
            ({second_run},{template},{organisation});
          insert into public.course_sessions(course_run_id,starts_at,ends_at) values
            ({run},now()-interval '2 days',now()-interval '47 hours'),
            ({foreign_run},now()-interval '4 days',now()-interval '95 hours'),
            ({second_run},now()-interval '3 days',now()-interval '71 hours');
          insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
            ({late_session},{future_run},now()+interval '2 days',now()+interval '49 hours');
          insert into private.course_classes(id,organisation_id,name) values
            ({class_id},{organisation},'Fictional class'),({foreign_class},{foreign_organisation},'Foreign class');
          insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
            values ({run},{organisation},{class_id},1);
        ",
            organisation = q(&organisation),
            foreign_organisation = q(&foreign_organisation),
            company = q(&company),
            foreign_company = q(&foreign_company),
            template = q(&template),
            run = q(&run),
            future_run = q(&future_run),
            foreign_run = q(&foreign_run),
            second_run = q(&second_run),
            late_session = q(&late_session),
            class_id = q(&class_id),
            foreign_class = q(&foreign_class),
        ))
        .await?;

        let allocations = [
            (&teacher, &run),
            (&colleague, &run),
            (&teacher, &future_run),
            (&foreign_teacher, &foreign_run),
            (&teacher, &second_run),
            (&teacher, &foreign_run),
        ];
        for (instructor, course) in allocations {
            let job = random_uuid();
            let claim = random_uuid();
            let academy_insert = if edition == "internal" {
                String::new()
            } else {
                format!(
                    "insert into private.academy_course_instructors(course_id,instructor_id,claim_id,assigned_by,request_id)
                  values ({},{},{},{},{});",
                    q(course),
                    q(instructor),
                    q(&claim),
                    q(&admin),
                    q(&random_uuid()),
                )
            };
            db.sql(&format!(
                "
              insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
                values({job},{course},'Fictional teaching','Fictional training','online','filled',100,'EUR','fixed_total',100,'Fictional course');
              insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
                values({claim},{job},{instructor},{idem},100,'EUR','fixed_total',100,'Fictional course',1);
              insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
                select {claim},{instructor},starts_at,ends_at from public.course_sessions where course_run_id={course};
              {academy_insert}
            ",
                job = q(&job),
                course = q(course),
                claim = q(&claim),
                instructor = q(instructor),
                idem = q(&random_uuid()),
            ))
            .await?;
        }

        for (person, status) in [
            (&learner, "enrolled"),
            (&peer_learner, "completed"),
            (&withdrawn, "removed"),
        ] {
            let link = random_uuid();
            db.sql(&format!(
                "
              insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
                select {link},{org},{admin},{req_id},luminovia_user_id,id,'accepted',now()+interval '1 day'
                from public.profiles where id={person};
              insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
                values({org},{person},'active',{link},{admin},now());
              insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
                values({run},{person},{status},{admin});
            ",
                link = q(&link),
                org = q(&organisation),
                admin = q(&admin),
                req_id = q(&random_uuid()),
                person = q(person),
                run = q(&run),
                status = q(status),
            ))
            .await?;
        }

        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
          values({},{},'completed',{})",
            q(&run),
            q(&legacy_learner),
            q(&admin),
        ))
        .await?;

        let rpc = |who: &str, name: &str, args: Vec<Value>| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("{}{}", gate(name, "POST", "public"), command(name, &args));
            async move { db.actor_json(&who, &stmt).await }
        };
        let list = |who: &str, course: &str| rpc(who, "course_evaluations", vec![json!(course)]);
        let save = |who: &str,
                    role: &str,
                    kind: &str,
                    id: &str,
                    score: i64,
                    revision: i64,
                    comment: &str,
                    course: &str| {
            rpc(
                who,
                "save_course_evaluation",
                vec![
                    json!(course),
                    json!(role),
                    json!(kind),
                    json!(id),
                    json!(score),
                    json!(revision),
                    json!(comment),
                ],
            )
        };
        let comments = |who: &str,
                        role: &str,
                        kind: &str,
                        subject: &str,
                        cursor: Value,
                        course: &str| {
            rpc(
                who,
                "course_evaluation_comments",
                vec![
                    json!(course),
                    json!(role),
                    json!(kind),
                    json!(subject),
                    cursor,
                ],
            )
        };
        let rollup = |who: &str, company_id: Option<&str>| {
            rpc(
                who,
                "course_instructor_rating_overview",
                vec![company_id.map(|s| json!(s)).unwrap_or(Value::Null)],
            )
        };

        if edition == "internal" {
            assert_denied(list(&admin, &run).await);
            assert_denied(rollup(&company, Some(&organisation)).await);
            rpc(
                &admin,
                "set_company_premium",
                vec![json!(organisation), json!(true), json!(0), json!(random_uuid())],
            )
            .await?;
            rpc(
                &admin,
                "set_company_premium",
                vec![
                    json!(foreign_organisation),
                    json!(true),
                    json!(0),
                    json!(random_uuid()),
                ],
            )
            .await?;
        }

        assert_eq!(
            list(&company, &future_run).await?,
            json!({
                "completed": false,
                "writable": false,
                "targets": [],
                "mine": [],
                "summaries": [],
            })
        );
        assert_denied(
            save(&teacher, "lecturer", "course", &future_run, 3, 0, "", &future_run).await,
        );
        assert_denied(list(&withdrawn, &run).await);
        assert_denied(list(&foreign_company, &run).await);
        assert_denied(list(&foreign_teacher, &run).await);
        assert_denied(list(&learner, &foreign_run).await);
        assert_eq!(
            list(&learner, &run).await?["targets"]
                .as_array()
                .expect("targets")
                .len(),
            3,
            "A currently enrolled learner can review after the last session"
        );
        assert_eq!(
            list(&company, &run).await?["targets"]
                .as_array()
                .expect("targets")
                .len(),
            2
        );

        if edition == "internal" {
            let classes = |who: &str| rpc(who, "course_class_options", vec![json!(run)]);
            let restricted = rpc(
                &admin,
                "save_assignment_customer_settings",
                vec![json!("management_only"), json!(168), json!(0)],
            )
            .await?;
            assert_eq!(classes(&teacher).await?["current"], Value::Null);
            let list_teacher = list(&teacher, &run).await?;
            let targets = list_teacher["targets"].as_array().expect("targets");
            let class_target = targets
                .iter()
                .find(|t| t["subject_id"] == class_id)
                .expect("class target");
            assert_eq!(class_target["label"], "");
            assert!(!targets.iter().any(|t| t["subject_id"] == organisation));
            for who in [&admin, &company, &learner] {
                assert_eq!(classes(who).await?["current"]["name"], "Fictional class");
            }
            rpc(
                &admin,
                "save_assignment_customer_settings",
                vec![json!("scheduled"), json!(168), restricted["revision"].clone()],
            )
            .await?;
            assert_eq!(
                classes(&teacher).await?["current"]["name"],
                "Fictional class"
            );
            let list_teacher_after = list(&teacher, &run).await?;
            let class_target_after = list_teacher_after["targets"]
                .as_array()
                .expect("targets")
                .iter()
                .find(|t| t["subject_id"] == class_id)
                .expect("class target");
            assert_eq!(class_target_after["label"], "Fictional class");
        }

        let teacher_target_ids: BTreeSet<String> = list(&teacher, &run).await?["targets"]
            .as_array()
            .expect("targets")
            .iter()
            .map(|t| t["subject_id"].as_str().expect("subject_id").to_owned())
            .collect();
        let expected_target_ids: BTreeSet<String> = [
            run.clone(),
            organisation.clone(),
            class_id.clone(),
            learner.clone(),
            peer_learner.clone(),
            legacy_learner.clone(),
        ]
        .into_iter()
        .collect();
        assert_eq!(teacher_target_ids, expected_target_ids);

        assert_denied(save(&learner, "company", "lecturer", &teacher, 5, 0, "", &run).await);
        assert_denied(
            save(
                &learner,
                "learner",
                "lecturer",
                &foreign_teacher,
                5,
                0,
                "",
                &run,
            )
            .await,
        );
        assert_denied(
            save(&company, "company", "company", &organisation, 5, 0, "", &run).await,
        );
        assert_denied(
            save(&teacher, "lecturer", "class", &foreign_class, 5, 0, "", &run).await,
        );
        assert_denied(
            save(&teacher, "lecturer", "lecturer", &colleague, 5, 0, "", &run).await,
        );
        assert_rejects(
            save(&admin, "admin", "company", &organisation, 5, 0, "", &run).await,
            "22023",
        );
        assert_rejects(
            save(&learner, "learner", "lecturer", &teacher, 6, 0, "", &run).await,
            "22023",
        );
        assert_rejects(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                0,
                &"a".repeat(2001),
                &run,
            )
            .await,
            "22023",
        );

        let first_receipt = json!({
            "rater_role": "learner",
            "subject_kind": "lecturer",
            "subject_id": teacher,
            "label": "Fictional instructor A",
            "score": 5,
            "comment": "Strong teaching",
            "version": 1,
        });
        assert_eq!(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                0,
                " Strong teaching ",
                &run
            )
            .await?,
            first_receipt
        );
        assert_eq!(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                0,
                "Strong teaching",
                &run
            )
            .await?,
            first_receipt
        );
        save(
            &learner,
            "learner",
            "company",
            &organisation,
            4,
            0,
            "Helpful coordination",
            &run,
        )
        .await?;
        save(
            &peer_learner,
            "learner",
            "lecturer",
            &teacher,
            3,
            0,
            "Clear slides",
            &run,
        )
        .await?;
        save(
            &company,
            "company",
            "lecturer",
            &teacher,
            4,
            0,
            "Good delivery",
            &run,
        )
        .await?;
        save(
            &teacher,
            "lecturer",
            "course",
            &run,
            4,
            0,
            "Advanced, at a good pace",
            &run,
        )
        .await?;
        save(
            &teacher,
            "lecturer",
            "company",
            &organisation,
            5,
            0,
            "Prepared course environment",
            &run,
        )
        .await?;
        save(
            &teacher,
            "lecturer",
            "class",
            &class_id,
            4,
            0,
            "Ready for the next lab",
            &run,
        )
        .await?;
        assert_eq!(
            rpc(
                &colleague,
                "save_course_evaluation",
                vec![
                    json!(run),
                    json!("lecturer"),
                    json!("class"),
                    json!(class_id),
                    json!(5),
                    json!(0),
                ],
            )
            .await?["comment"],
            ""
        );
        assert_rejects(
            save(&learner, "learner", "lecturer", &teacher, 5, 0, "", &run).await,
            "PT409",
        );

        let (race_a, race_b) = tokio::join!(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                1,
                "Strong teaching",
                &run
            ),
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                1,
                "Strong teaching",
                &run
            ),
        );
        let mut expected_v2 = first_receipt.clone();
        expected_v2["version"] = json!(2);
        assert_eq!(vec![race_a?, race_b?], vec![expected_v2.clone(), expected_v2]);

        assert_rejects(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                1,
                "Different comment",
                &run,
            )
            .await,
            "PT409",
        );
        assert_rejects(
            save(
                &learner,
                "learner",
                "lecturer",
                &teacher,
                5,
                0,
                "Strong teaching",
                &run,
            )
            .await,
            "PT409",
        );
        let learner_after = list(&learner, &run).await?;
        let learner_teacher_mine = learner_after["mine"]
            .as_array()
            .expect("mine")
            .iter()
            .find(|m| m["subject_id"] == teacher)
            .expect("mine teacher");
        assert_eq!(learner_teacher_mine["version"], 2);

        save(
            &teacher,
            "lecturer",
            "participant",
            &learner,
            4,
            0,
            "Private individual feedback",
            &run,
        )
        .await?;
        save(
            &teacher,
            "lecturer",
            "participant",
            &legacy_learner,
            5,
            0,
            "",
            &run,
        )
        .await?;
        assert_denied(
            save(&teacher, "lecturer", "participant", &withdrawn, 5, 0, "", &run).await,
        );
        assert_denied(
            save(
                &learner,
                "learner",
                "participant",
                &peer_learner,
                5,
                0,
                "",
                &run,
            )
            .await,
        );
        assert_denied(
            comments(&peer_learner, "lecturer", "participant", &learner, Value::Null, &run).await,
        );
        assert_denied(
            comments(&colleague, "lecturer", "participant", &learner, Value::Null, &run).await,
        );
        assert_denied(
            comments(
                &foreign_company,
                "lecturer",
                "participant",
                &learner,
                Value::Null,
                &run,
            )
            .await,
        );
        let recipient = comments(&learner, "lecturer", "participant", &learner, Value::Null, &run).await?;
        let recipient_pairs: Vec<(i64, &str)> = recipient["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| {
                (
                    item["score"].as_i64().expect("score"),
                    item["comment"].as_str().expect("comment"),
                )
            })
            .collect();
        assert_eq!(recipient_pairs, vec![(4, "Private individual feedback")]);
        assert_eq!(
            list(&learner, &run).await?["summaries"]
                .as_array()
                .expect("summaries")
                .iter()
                .filter(|s| s["subject_kind"] == "participant")
                .count(),
            1
        );

        let learner_view = list(&peer_learner, &run).await?;
        let learner_summary = learner_view["summaries"]
            .as_array()
            .expect("summaries")
            .iter()
            .find(|s| s["rater_role"] == "learner")
            .expect("learner summary");
        assert_json_eq(
            learner_summary,
            &json!({
                "rater_role": "learner",
                "subject_kind": "lecturer",
                "subject_id": teacher,
                "label": "Fictional instructor A",
                "count": 2,
                "average": 4,
                "can_read_comments": false,
            }),
        );
        assert!(
            learner_view["summaries"]
                .as_array()
                .expect("summaries")
                .iter()
                .all(|s| s["subject_kind"] == "lecturer" && s["can_read_comments"] == false)
        );
        assert_eq!(learner_view["mine"][0]["comment"], "Clear slides");
        let learner_view_json = learner_view.to_string();
        assert!(!learner_view_json.contains("Strong teaching"));
        assert!(!learner_view_json.contains(&learner));
        assert_denied(
            comments(&peer_learner, "learner", "lecturer", &teacher, Value::Null, &run).await,
        );
        assert_denied(
            comments(&withdrawn, "learner", "lecturer", &teacher, Value::Null, &run).await,
        );
        assert_denied(
            comments(&admin, "lecturer", "class", &foreign_class, Value::Null, &run).await,
        );

        let teacher_prose = comments(&teacher, "learner", "lecturer", &teacher, Value::Null, &run).await?;
        let teacher_prose_comments: BTreeSet<&str> = teacher_prose["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|i| i["comment"].as_str().expect("comment"))
            .collect();
        let expected_prose_comments: BTreeSet<&str> =
            ["Strong teaching", "Clear slides"].into_iter().collect();
        assert_eq!(teacher_prose_comments, expected_prose_comments);
        let mut first_item_keys: Vec<String> = teacher_prose["items"][0]
            .as_object()
            .expect("item object")
            .keys()
            .cloned()
            .collect();
        first_item_keys.sort();
        assert_eq!(first_item_keys, vec!["comment", "id", "score"]);

        let company_on_teacher = comments(&teacher, "company", "lecturer", &teacher, Value::Null, &run)
            .await?["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|i| i["comment"].as_str().expect("comment").to_owned())
            .collect::<Vec<_>>();
        assert_eq!(company_on_teacher, vec!["Good delivery"]);

        let mut colleague_class_comments: Vec<String> =
            comments(&colleague, "lecturer", "class", &class_id, Value::Null, &run)
                .await?["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|i| i["comment"].as_str().expect("comment").to_owned())
                .collect();
        colleague_class_comments.sort();
        assert_eq!(
            colleague_class_comments,
            vec!["", "Ready for the next lab"]
        );

        assert_denied(
            comments(&colleague, "learner", "lecturer", &teacher, Value::Null, &run).await,
        );
        assert_denied(
            comments(&teacher, "learner", "company", &organisation, Value::Null, &run).await,
        );

        let company_view = list(&company, &run).await?;
        let company_summary_tuples: Vec<(&str, &str, bool)> = company_view["summaries"]
            .as_array()
            .expect("summaries")
            .iter()
            .map(|s| {
                (
                    s["rater_role"].as_str().expect("rater_role"),
                    s["subject_kind"].as_str().expect("subject_kind"),
                    s["can_read_comments"].as_bool().expect("can_read_comments"),
                )
            })
            .collect();
        assert_eq!(
            company_summary_tuples,
            vec![
                ("company", "lecturer", true),
                ("learner", "company", true),
                ("learner", "lecturer", true),
                ("lecturer", "class", true),
                ("lecturer", "company", true),
                ("lecturer", "course", true),
                ("lecturer", "participant", true),
                ("lecturer", "participant", true),
            ]
        );
        let mut company_class_comments: Vec<String> =
            comments(&company, "lecturer", "class", &class_id, Value::Null, &run)
                .await?["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|i| i["comment"].as_str().expect("comment").to_owned())
                .collect();
        company_class_comments.sort();
        assert_eq!(
            company_class_comments,
            vec!["", "Ready for the next lab"]
        );
        assert_eq!(
            comments(&company, "learner", "company", &organisation, Value::Null, &run).await?["items"][0]
                ["comment"],
            "Helpful coordination"
        );
        assert_eq!(
            comments(&company, "lecturer", "company", &organisation, Value::Null, &run).await?["items"][0]
                ["comment"],
            "Prepared course environment"
        );
        assert_eq!(
            comments(&company, "lecturer", "participant", &learner, Value::Null, &run).await?["items"][0]
                ["comment"],
            "Private individual feedback"
        );
        let legacy_comments = comments(
            &company,
            "lecturer",
            "participant",
            &legacy_learner,
            Value::Null,
            &run,
        )
        .await?;
        let legacy_items: Vec<(i64, &str)> = legacy_comments["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|i| {
                (
                    i["score"].as_i64().expect("score"),
                    i["comment"].as_str().expect("comment"),
                )
            })
            .collect();
        assert_eq!(legacy_items, vec![(5, "")]);
        assert_eq!(
            list(&manager, &run).await?["summaries"]
                .as_array()
                .expect("summaries")
                .len(),
            8
        );
        assert_eq!(
            comments(&admin, "learner", "company", &organisation, Value::Null, &run).await?["items"][0]
                ["comment"],
            "Helpful coordination"
        );
        assert_eq!(
            db.sql("select count(*) from private.course_evaluation_revisions")
                .await?,
            "11"
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='course.evaluation_saved'")
                .await?,
            "0"
        );
        assert_denied(
            db.actor(&admin, "select * from private.course_evaluation_revisions")
                .await,
        );
        println!(
            "PASS {edition} completed-run evaluation roles, version conflicts, author privacy and recipient-directed feedback"
        );

        db.sql(&format!(
            "insert into private.course_feedback(run_id,user_id,kind,rating,comment)
          values({},{},'participant',5,'legacy private fixture prose')",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert!(
            !list(&admin, &run)
                .await?
                .to_string()
                .contains("legacy private fixture prose")
        );
        assert!(
            !comments(&teacher, "learner", "lecturer", &teacher, Value::Null, &run)
                .await?
                .to_string()
                .contains("legacy private fixture prose")
        );
        assert_denied(
            db.actor(&admin, "select * from private.course_evaluations")
                .await,
        );
        assert_denied(
            db.actor(
                &peer_learner,
                &format!(
                    "{}{}",
                    gate("course_evaluations", "GET", "public"),
                    command("course_evaluations", &[json!(run)])
                ),
            )
            .await,
        );
        assert_denied(
            db.actor(
                &peer_learner,
                &format!(
                    "{}{}",
                    gate("course_evaluations", "POST", "private"),
                    command("course_evaluations", &[json!(run)])
                ),
            )
            .await,
        );
        assert_denied(
            db.sql("begin;set local role anon;select public.course_evaluations(null);commit;")
                .await,
        );
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'lecturer')",
            q(&peer_learner)
        ))
        .await?;
        assert!(
            !list(&peer_learner, &run).await?["targets"]
                .as_array()
                .expect("targets")
                .iter()
                .any(|t| t["rater_role"] == "lecturer")
        );
        assert_eq!(
            save(
                &peer_learner,
                "learner",
                "company",
                &organisation,
                4,
                0,
                "",
                &run
            )
            .await?["score"],
            4,
            "An additional teaching role preserves the verified learner relationship"
        );
        assert_denied(
            save(&peer_learner, "lecturer", "course", &run, 5, 0, "", &run).await,
        );

        if edition == "internal" {
            db.sql(&format!(
                "
              create temp table many_evaluators as select gen_random_uuid() as user_id from generate_series(1, 25);
              insert into auth.users(id,email) select user_id,user_id::text || '@example.invalid' from many_evaluators;
              insert into private.course_evaluations(run_id,user_id,rater_role,subject_kind,subject_id,score,comment)
                select {},user_id,'learner','lecturer',{},4,'Fictional paged remark' from many_evaluators;
            ",
                q(&run),
                q(&teacher),
            ))
            .await?;
            let topic = random_uuid();
            let expired = random_uuid();
            let declared = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values
                ({topic},'Aktuell','Current','topic'),({expired},'Abgelaufen','Expired','topic'),
                ({declared},'Selbst','Declared','topic');
              insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) values
                ({teacher},{topic},true,null),({teacher},{expired},true,now()-interval '1 day'),
                ({teacher},{declared},false,null);",
                topic = q(&topic),
                expired = q(&expired),
                declared = q(&declared),
                teacher = q(&teacher),
            ))
            .await?;

            // Legacy course reviews follow the same current company boundary as
            // newer evaluations. Preserve both sources for authorised callers.
            let legacy_review = random_uuid();
            db.sql(&format!(
                "insert into public.course_reviews(id,course_run_id,lecturer_id,reviewer_id,rating,comment)
              values({},{},{},{},2,'Fictional legacy review')",
                q(&legacy_review),
                q(&run),
                q(&teacher),
                q(&legacy_learner),
            ))
            .await?;
            let discover = rpc(
                &foreign_company,
                "company_lecturer_feedback",
                vec![Value::Null, json!("Fictional instructor A"), Value::Null],
            )
            .await?;
            assert_eq!(
                discover,
                json!({
                    "lecturers": [{ "id": teacher, "display_name": "Fictional instructor A" }],
                    "next": null,
                })
            );
            let first_company_page = rpc(
                &company,
                "company_lecturer_feedback",
                vec![json!(teacher), json!(""), Value::Null],
            )
            .await?;
            assert_eq!(
                first_company_page["qualifications"],
                json!([{ "id": topic, "label_de": "Aktuell", "label_en": "Current" }])
            );
            assert_eq!(first_company_page["lecturer"]["teaching_minutes"], 0);
            rpc(
                &teacher,
                "save_profile_topic_preferences",
                vec![json!(false), json!(0)],
            )
            .await?;
            assert_eq!(
                rpc(
                    &foreign_company,
                    "company_lecturer_feedback",
                    vec![json!(teacher)],
                )
                .await?["qualifications"],
                json!([])
            );
            rpc(
                &teacher,
                "save_profile_topic_preferences",
                vec![json!(true), json!(1)],
            )
            .await?;
            let first_reviews = first_company_page["reviews"].as_array().expect("reviews");
            assert_eq!(first_reviews.len(), 25);
            let mut review_keys: Vec<String> = first_reviews[0]
                .as_object()
                .expect("review object")
                .keys()
                .cloned()
                .collect();
            review_keys.sort();
            assert_eq!(review_keys, vec!["id", "rater_role", "score"]);

            let next_company_page = rpc(
                &company,
                "company_lecturer_feedback",
                vec![json!(teacher), json!(""), first_company_page["next"].clone()],
            )
            .await?;
            let next_reviews = next_company_page["reviews"].as_array().expect("reviews");
            assert_eq!(next_reviews.len(), 4);
            assert_eq!(next_company_page["next"], Value::Null);
            let mut own_reviews = first_reviews.clone();
            own_reviews.extend(next_reviews.iter().cloned());
            let own_ids: BTreeSet<&str> = own_reviews
                .iter()
                .map(|r| r["id"].as_str().expect("id"))
                .collect();
            assert_eq!(own_ids.len(), 29);
            let found_legacy = own_reviews
                .iter()
                .find(|r| r["id"] == legacy_review)
                .expect("legacyReview");
            assert_eq!(
                found_legacy,
                &json!({ "id": legacy_review, "rater_role": "learner", "score": 2 })
            );

            for cursor in [Value::Null, first_company_page["next"].clone()] {
                let foreign_profile = rpc(
                    &foreign_company,
                    "company_lecturer_feedback",
                    vec![json!(teacher), json!(""), cursor],
                )
                .await?;
                assert_eq!(foreign_profile["lecturer"]["id"], teacher);
                assert_eq!(foreign_profile["reviews"], json!([]));
                assert_eq!(foreign_profile["next"], Value::Null);
            }
            let first_company_page_json = first_company_page.to_string();
            assert!(!first_company_page_json.contains("Private individual feedback"));
            assert!(!first_company_page_json.contains(&learner));
            assert_denied(
                rpc(
                    &teacher,
                    "company_lecturer_feedback",
                    vec![json!(teacher)],
                )
                .await,
            );
            assert_denied(
                rpc(
                    &learner,
                    "company_lecturer_feedback",
                    vec![json!(teacher)],
                )
                .await,
            );
            assert_denied(
                rpc(
                    &foreign_company,
                    "company_lecturer_feedback",
                    vec![json!(learner)],
                )
                .await,
            );

            let first = comments(&teacher, "learner", "lecturer", &teacher, Value::Null, &run).await?;
            let second = comments(
                &teacher,
                "learner",
                "lecturer",
                &teacher,
                first["next"].clone(),
                &run,
            )
            .await?;
            let first_items = first["items"].as_array().expect("first items");
            let second_items = second["items"].as_array().expect("second items");
            assert_eq!(first_items.len(), 25);
            assert_eq!(second_items.len(), 2);
            let combined_ids: BTreeSet<&str> = first_items
                .iter()
                .chain(second_items.iter())
                .map(|i| i["id"].as_str().expect("id"))
                .collect();
            assert_eq!(combined_ids.len(), 27);
            assert_eq!(second["next"], Value::Null);

            rpc(
                &admin,
                "set_company_premium",
                vec![
                    json!(organisation),
                    json!(false),
                    json!(1),
                    json!(random_uuid()),
                ],
            )
            .await?;
            assert_denied(list(&admin, &run).await);
            assert_denied(save(&teacher, "lecturer", "course", &run, 5, 1, "", &run).await);
            rpc(
                &admin,
                "set_company_premium",
                vec![
                    json!(organisation),
                    json!(true),
                    json!(2),
                    json!(random_uuid()),
                ],
            )
            .await?;

            // A second company membership must not preserve the former tenant's rows.
            db.sql(&format!(
                "insert into public.client_organisation_memberships(user_id,organisation_id)
              values({company},{foreign_org});
              update public.client_organisation_memberships set removed_at=now()
                where user_id={company} and organisation_id={org}",
                company = q(&company),
                foreign_org = q(&foreign_organisation),
                org = q(&organisation),
            ))
            .await?;
            let former_res = async {
                let former_profile = rpc(
                    &company,
                    "company_lecturer_feedback",
                    vec![json!(teacher), json!(""), first_company_page["next"].clone()],
                )
                .await?;
                assert_eq!(former_profile["reviews"], json!([]));
                assert_eq!(former_profile["next"], Value::Null);
                Ok::<(), QaError>(())
            }
            .await;
            let restore_res = db
                .sql(&format!(
                    "update public.client_organisation_memberships set removed_at=null
                  where user_id={company} and organisation_id={org};
                  delete from public.client_organisation_memberships
                  where user_id={company} and organisation_id={foreign_org}",
                    company = q(&company),
                    org = q(&organisation),
                    foreign_org = q(&foreign_organisation),
                ))
                .await;
            former_res?;
            restore_res?;
        } else {
            assert_denied(
                rpc(
                    &foreign_company,
                    "company_lecturer_feedback",
                    vec![json!(teacher)],
                )
                .await,
            );
            let mut grace = terms.clone();
            grace.issued_at = date(-3)?;
            grace.starts_at = date(-2)?;
            grace.expires_at = date(-1)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&serde_json::to_string(&grace)?)
            ))
            .await?;
            assert_eq!(list(&learner, &run).await?["writable"], false);
            assert!(
                comments(&company, "learner", "company", &organisation, Value::Null, &run)
                    .await?["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|i| i["comment"] == "Helpful coordination")
            );
            assert_denied(save(&teacher, "lecturer", "course", &run, 5, 1, "", &run).await);
            let mut renewed = terms.clone();
            renewed.issued_at = date(-2)?;
            renewed.starts_at = date(-1)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&serde_json::to_string(&renewed)?)
            ))
            .await?;
        }

        save(
            &company,
            "company",
            "lecturer",
            &teacher,
            5,
            0,
            "Fictional second course feedback",
            &second_run,
        )
        .await?;
        save(
            &foreign_company,
            "company",
            "lecturer",
            &teacher,
            1,
            0,
            "Fictional foreign course feedback",
            &foreign_run,
        )
        .await?;
        db.sql(&format!(
            "insert into private.course_evaluations(run_id,user_id,rater_role,subject_kind,subject_id,score)
          values ({},{},'company','lecturer',{},1)",
            q(&future_run),
            q(&company),
            q(&teacher),
        ))
        .await?;

        let overview = rollup(&company, Some(&organisation)).await?;
        let scores: i64 = if edition == "internal" { 29 } else { 4 };
        let scored_teacher = overview
            .as_array()
            .expect("overview array")
            .iter()
            .find(|r| r["lecturer_id"] == teacher)
            .expect("scoredTeacher")
            .clone();
        let expected_avg = (4.0 * ((scores - 1) as f64) + 5.0) / (scores as f64);
        assert_json_eq(
            &scored_teacher,
            &json!({
                "lecturer_id": teacher,
                "lecturer_name": "Fictional instructor A",
                "average_score": expected_avg,
                "rating_count": scores,
            }),
        );
        let unrated_colleague = json!({
            "lecturer_id": colleague,
            "lecturer_name": "Fictional instructor B",
            "average_score": null,
            "rating_count": 0,
        });
        assert_json_eq(
            &overview,
            &Value::Array(vec![scored_teacher.clone(), unrated_colleague.clone()]),
        );
        assert_json_eq(&rollup(&manager, Some(&organisation)).await?, &overview);

        let foreign_overview = rollup(&foreign_company, Some(&foreign_organisation)).await?;
        let mut expected_foreign_teacher = scored_teacher.clone();
        expected_foreign_teacher["average_score"] = json!(1);
        expected_foreign_teacher["rating_count"] = json!(1);
        assert_json_eq(
            &foreign_overview,
            &json!([
                expected_foreign_teacher,
                {
                    "lecturer_id": foreign_teacher,
                    "lecturer_name": "Fictional outsider",
                    "average_score": null,
                    "rating_count": 0,
                }
            ]),
        );
        assert_json_eq(
            &rollup(&manager, Some(&foreign_organisation)).await?,
            &foreign_overview,
        );

        assert_denied(rollup(&company, Some(&foreign_organisation)).await);
        assert_denied(rollup(&foreign_company, Some(&organisation)).await);
        assert_denied(rollup(&manager, None).await);
        assert_denied(rollup(&teacher, Some(&organisation)).await);
        assert_denied(rollup(&learner, Some(&organisation)).await);
        assert_denied(
            db.sql("begin;set local role anon;select public.course_instructor_rating_overview(null);commit;")
                .await,
        );
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()
          where user_id={} and organisation_id={}",
            q(&company),
            q(&organisation),
        ))
        .await?;
        assert_denied(rollup(&company, Some(&organisation)).await);
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=null
          where user_id={} and organisation_id={}",
            q(&company),
            q(&organisation),
        ))
        .await?;

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where user_id={} and course_run_id={};
          update public.job_claims set status='cancelled' where lecturer_id={}
            and job_id in (select id from public.jobs where course_run_id={});",
            q(&learner),
            q(&run),
            q(&teacher),
            q(&run),
        ))
        .await?;
        assert_denied(list(&learner, &run).await);
        assert_denied(
            save(
                &learner,
                "learner",
                "company",
                &organisation,
                4,
                0,
                "Helpful coordination",
                &run,
            )
            .await,
        );
        assert_denied(list(&teacher, &run).await);
        assert_denied(
            save(&peer_learner, "learner", "lecturer", &teacher, 4, 1, "", &run).await,
        );
        assert!(
            list(&peer_learner, &run).await?["summaries"]
                .as_array()
                .expect("summaries")
                .iter()
                .all(|s| s["subject_id"] != teacher)
        );
        assert!(
            list(&manager, &run).await?["summaries"]
                .as_array()
                .expect("summaries")
                .iter()
                .any(|s| s["subject_id"] == teacher)
        );
        assert!(
            !comments(&admin, "learner", "lecturer", &teacher, Value::Null, &run)
                .await?["items"]
                .as_array()
                .expect("items")
                .is_empty()
        );
        let mut expected_final_teacher = scored_teacher;
        expected_final_teacher["average_score"] = json!(5);
        expected_final_teacher["rating_count"] = json!(1);
        assert_json_eq(
            &rollup(&company, Some(&organisation)).await?,
            &Value::Array(vec![expected_final_teacher, unrated_colleague]),
        );

        println!(
            "PASS {edition} retained legacy privacy, exact POST gating, entitlement and revoked enrolment/assignment"
        );
        println!(
            "PASS {edition} instructor rating rollups across completed courses and exact current company scopes"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_evaluations() {
    if !require_portal_test_mode("db_course_evaluations") {
        return;
    }
    for edition in ["internal", "customer-managed", "customer-self-hosted"] {
        run_course_evaluations_edition(edition)
            .await
            .expect("db_course_evaluations failed");
    }
}
