//! Ported from `scripts/course-authoring-db-tests.mjs`.
//! Verifies course authoring drafts, immutable revisions, learner isolation,
//! restore, migration, review workflow, scheduled publication, and validation.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn content(text: &str) -> Value {
    json!({
        "modules": [
            {
                "id": "8f9d9d23-59d7-4cb4-a996-53eb828f92c1",
                "title": format!("Fictional {text}"),
                "description": "A versioned learning module",
                "lessons": [
                    {
                        "id": "6d1bb289-55c2-4e19-8b2a-3b0a573df4a6",
                        "title": "Fictional lesson",
                        "objectives": "Read a versioned lesson",
                        "duration_minutes": 20,
                        "body": {
                            "type": "doc",
                            "content": [
                                { "type": "paragraph", "content": [{ "type": "text", "text": text }] },
                            ],
                        },
                    },
                ],
            },
        ],
    })
}

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn assert_rejects_msg<T: std::fmt::Debug>(
    res: Result<T, QaError>,
    label: &str,
    pred: impl FnOnce(&str, &QaError) -> bool,
) {
    let err = res.expect_err("expected SQL/RPC rejection");
    let lower = err.message.to_ascii_lowercase();
    assert!(pred(&lower, &err), "expected {label}, got {err}");
}

#[tokio::test]
async fn db_course_authoring() {
    if !require_portal_test_mode("db_course_authoring") {
        return;
    }

    with_default_test_database("course_authoring_studio", |db| async move {
        let admin = random_uuid();
        let learner = random_uuid();
        let later_learner = random_uuid();
        let completed_learner = random_uuid();
        let stranger = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();

        let learner_ids = [&learner, &later_learner, &completed_learner];
        let requests: Vec<String> = (0..learner_ids.len()).map(|_| random_uuid()).collect();

        let users_sql = [&admin, &learner, &later_learner, &completed_learner, &stranger]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let learner_roles_sql = learner_ids
            .iter()
            .map(|id| format!("({},'participant')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let link_requests_sql = learner_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                format!(
                    "({},{},{},{},(select luminovia_user_id from public.profiles where id={}),{},'accepted',now()+interval '1 day')",
                    q(&requests[index]),
                    q(&organisation),
                    q(&admin),
                    q(&random_uuid()),
                    q(id),
                    q(id),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let memberships_sql = learner_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                format!(
                    "({},{},'active',{},{},now(),1)",
                    q(&organisation),
                    q(id),
                    q(&requests[index]),
                    q(&admin),
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
    values {users_sql};
    insert into public.user_roles(user_id,role) values
      ({admin},'admin'),
      {learner_roles_sql},
      ({stranger},'participant');
    insert into public.organisations(id,name)
      values ({organisation},'Fictional learning organisation');
    insert into public.course_templates(id,title)
      values ({template},'Fictional authoring course');
    insert into public.course_runs(id,template_id,organisation_id,published)
      values ({run},{template},{organisation},true);
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) values {link_requests_sql};
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version
    ) values {memberships_sql};
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({run},{learner},'enrolled',{admin}),
             ({run},{completed_learner},'completed',{admin});
  ",
            admin = q(&admin),
            stranger = q(&stranger),
            organisation = q(&organisation),
            template = q(&template),
            run = q(&run),
            learner = q(&learner),
            completed_learner = q(&completed_learner),
        ))
        .await?;

        let toggle = |enabled: bool, version: i64| {
            let db = db.clone();
            let admin = admin.clone();
            let organisation = organisation.clone();
            async move {
                db.actor_json(
                    &admin,
                    &format!(
                        "select public.set_company_premium({},{enabled},{version},{})",
                        q(&organisation),
                        q(&random_uuid()),
                    ),
                )
                .await
            }
        };
        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                db.actor_json(&who, &format!("select public.course_content_studio({})", q(&run)))
                    .await
            }
        };
        let action = |who: &str, name: &str, payload: Value| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.course_content_action({},{},{}::jsonb)",
                q(&run),
                q(name),
                q(&payload.to_string()),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        assert_eq!(toggle(true, 0).await?["status"], "updated");
        assert_eq!(read(&admin).await?["published_version"], 0);
        assert_rejects_msg(
            read(&stranger).await,
            "Course unavailable|curriculum unavailable",
            |lower, _| {
                lower.contains("course unavailable") || lower.contains("curriculum unavailable")
            },
        );
        db.actor(
            &learner,
            "set local request.path='/rpc/course_content_studio';
     set local request.method='POST';
     select private.require_portal_access()",
        )
        .await?;
        assert_rejects_msg(
            db.actor(
                &learner,
                "set local request.path='/rpc/course_content_action';
       set local request.method='POST';
       select private.require_portal_access()",
            )
            .await,
            "42501",
            |lower, err| err.matches("42501") || lower.contains("42501"),
        );

        // Populate the real scanned-resource registry and reference the exact share.
        let document = random_uuid();
        let version = random_uuid();
        let private_share = random_uuid();
        let public_share = random_uuid();
        let unrelated_share = random_uuid();
        let archived_lesson = random_uuid();
        let archived_module = random_uuid();
        let sha = "a".repeat(64);
        db.sql(&format!(
            "
    insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
      values ({document}, {admin}, {admin}, 'personal', 'material', 'Fictional.pdf', 'application/pdf', 10, 'clean', {req1});
    insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
      values ({version}, {document}, {admin}, {req2}, 1, 'fictional/lesson.pdf', 'Fictional.pdf', 'application/pdf', 10, 'clean', {sha});
    update public.documents set current_version_id={version} where id={document};
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values ({public_share},{run},{version},'participants','material',{admin}),
             ({private_share},{run},{version},'staff','material',{admin});
  ",
            document = q(&document),
            admin = q(&admin),
            req1 = q(&random_uuid()),
            req2 = q(&random_uuid()),
            version = q(&version),
            sha = q(&sha),
            public_share = q(&public_share),
            private_share = q(&private_share),
            run = q(&run),
        ))
        .await?;

        let mut first_content = content("revision one");
        let mut first_module = first_content["modules"][0].clone();
        first_module["lessons"][0]["material_ids"] =
            json!([public_share, private_share, unrelated_share]);
        let mut archived_lesson_obj = first_module["lessons"][0].clone();
        archived_lesson_obj["id"] = Value::String(archived_lesson.clone());
        archived_lesson_obj["archived"] = Value::Bool(true);
        first_module["lessons"]
            .as_array_mut()
            .expect("lessons array")
            .push(archived_lesson_obj);

        let mut archived_module_obj = first_module.clone();
        archived_module_obj["id"] = Value::String(archived_module.clone());
        archived_module_obj["archived"] = Value::Bool(true);
        archived_module_obj["lessons"] = json!([]);
        first_content["modules"] = json!([first_module.clone(), archived_module_obj]);

        let mut bad_archived_module = first_module.clone();
        bad_archived_module["archived"] = Value::String("true".to_owned());
        assert_rejects_code(
            action(
                &admin,
                "save_draft",
                json!({
                    "content": { "modules": [bad_archived_module] },
                    "published_version": 0,
                    "draft_version": 0,
                }),
            )
            .await,
            "22023",
        );

        let mut dup_material_lesson = first_module["lessons"][0].clone();
        dup_material_lesson["material_ids"] = json!([public_share, public_share]);
        let mut dup_material_module = first_module.clone();
        dup_material_module["lessons"] = json!([dup_material_lesson]);
        assert_rejects_code(
            action(
                &admin,
                "save_draft",
                json!({
                    "content": { "modules": [dup_material_module] },
                    "published_version": 0,
                    "draft_version": 0,
                }),
            )
            .await,
            "22023",
        );

        let first_draft = action(
            &admin,
            "save_draft",
            json!({
                "content": first_content,
                "published_version": 0,
                "draft_version": 0,
            }),
        )
        .await?;
        assert_eq!(first_draft["draft_version"], 1);
        let hidden = read(&learner).await?;
        assert_eq!(hidden["draft_content"], Value::Null);
        assert_eq!(hidden["versions"], json!([]));
        assert_eq!(
            hidden["published_content"]["modules"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_rejects_msg(
            action(
                &learner,
                "save_draft",
                json!({
                    "content": content("unauthorised"),
                    "published_version": 0,
                    "draft_version": 0,
                }),
            )
            .await,
            "Assigned course author required",
            |lower, _| lower.contains("assigned course author required"),
        );
        assert_rejects_msg(
            action(
                &admin,
                "save_draft",
                json!({
                    "content": content("stale editor"),
                    "published_version": 0,
                    "draft_version": 0,
                }),
            )
            .await,
            "PT409.*Course draft changed",
            |lower, err| {
                let has_code = err.matches("PT409") || lower.contains("pt409");
                let has_order = lower
                    .find("pt409")
                    .is_some_and(|pos| lower[pos..].contains("course draft changed"));
                has_code && (has_order || lower.contains("course draft changed"))
            },
        );

        let first = action(
            &admin,
            "publish",
            json!({ "published_version": 0, "draft_version": 1 }),
        )
        .await?;
        assert_eq!(first["published_version"], 1);
        assert_eq!(
            first["published_content"]["modules"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        assert_eq!(
            first["published_content"]["modules"][0]["lessons"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        let projected = read(&learner).await?["published_content"].clone();
        assert_eq!(projected["modules"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            projected["modules"][0]["lessons"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            projected["modules"][0]["lessons"][0]["material_ids"],
            json!([public_share])
        );

        db.sql(&format!(
            "update private.course_resources set removed_at=now() where id={}",
            q(&public_share)
        ))
        .await?;
        assert_eq!(
            read(&learner).await?["published_content"]["modules"][0]["lessons"][0]["material_ids"],
            json!([])
        );
        assert_eq!(
            read(&learner).await?["published_content"]["modules"][0]["title"],
            "Fictional revision one"
        );
        assert_eq!(
            db.sql(&format!(
                "select course_content_version from public.course_enrolments where course_run_id={} and user_id={}",
                q(&run),
                q(&learner),
            ))
            .await?,
            "1"
        );
        assert_rejects_msg(
            db.actor(
                &learner,
                &format!(
                    "update public.course_enrolments set course_content_version=0
       where course_run_id={} and user_id={}",
                    q(&run),
                    q(&learner),
                ),
            )
            .await,
            "permission denied|42501",
            |lower, err| err.matches("42501") || lower.contains("permission denied"),
        );
        assert_eq!(
            db.sql(&format!(
                "select course_content_version from public.course_enrolments where course_run_id={} and user_id={}",
                q(&run),
                q(&completed_learner),
            ))
            .await?,
            ""
        );

        action(
            &admin,
            "save_draft",
            json!({
                "content": content("revision two"),
                "published_version": 1,
                "draft_version": 0,
            }),
        )
        .await?;
        action(
            &admin,
            "publish",
            json!({ "published_version": 1, "draft_version": 1 }),
        )
        .await?;
        assert_eq!(read(&learner).await?["published_version"], 1);
        assert_eq!(
            read(&learner).await?["published_content"]["modules"][0]["title"],
            "Fictional revision one"
        );
        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
    values ({},{},'enrolled',{});",
            q(&run),
            q(&later_learner),
            q(&admin),
        ))
        .await?;
        assert_eq!(read(&later_learner).await?["published_version"], 2);

        let restored = action(
            &admin,
            "restore",
            json!({
                "source_version": 1,
                "published_version": 2,
                "draft_version": 0,
            }),
        )
        .await?;
        assert_eq!(
            restored["draft_content"]["modules"][0]["title"],
            "Fictional revision one"
        );
        action(
            &admin,
            "publish",
            json!({ "published_version": 2, "draft_version": 1 }),
        )
        .await?;
        assert_eq!(read(&learner).await?["published_version"], 1);
        let versions: Vec<i64> = read(&admin).await?["versions"]
            .as_array()
            .ok_or_else(|| QaError::new("versions missing"))?
            .iter()
            .map(|v| v["version"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(versions, vec![3, 2, 1]);

        action(
            &admin,
            "migrate",
            json!({ "user_id": learner, "target_version": 3 }),
        )
        .await?;
        assert_eq!(read(&learner).await?["published_version"], 3);
        let migrate_action = format!("course.content.participant_migrated:{learner}:revision_3");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events
      where actor_id={} and resource_id={}
        and action={}",
                q(&admin),
                q(&run),
                q(&migrate_action),
            ))
            .await?,
            "1"
        );

        let mut linked_content = content("safe link");
        linked_content["modules"][0]["lessons"][0]["body"] = json!({
            "type": "doc",
            "content": [
                {
                    "type": "paragraph",
                    "content": [
                        {
                            "type": "text",
                            "text": "Fictional reference",
                            "marks": [
                                {
                                    "type": "link",
                                    "attrs": { "href": "https://example.invalid/reference" },
                                },
                            ],
                        },
                    ],
                },
            ],
        });
        let linked_draft = action(
            &admin,
            "save_draft",
            json!({
                "content": linked_content,
                "published_version": 3,
                "draft_version": 0,
            }),
        )
        .await?;
        assert_eq!(linked_draft["draft_version"], 1);

        let mut unsafe_content = content("unsafe link");
        unsafe_content["modules"][0]["lessons"][0]["body"] = json!({
            "type": "doc",
            "content": [
                {
                    "type": "paragraph",
                    "content": [
                        {
                            "type": "text",
                            "text": "unsafe",
                            "marks": [
                                {
                                    "type": "link",
                                    "attrs": { "href": "javascript:alert(1)" },
                                },
                            ],
                        },
                    ],
                },
            ],
        });
        assert_rejects_msg(
            action(
                &admin,
                "save_draft",
                json!({
                    "content": unsafe_content,
                    "published_version": 3,
                    "draft_version": 1,
                }),
            )
            .await,
            "Invalid course curriculum",
            |lower, _| lower.contains("invalid course curriculum"),
        );

        let mut incomplete_text = content("missing text value");
        incomplete_text["modules"][0]["lessons"][0]["body"] = json!({
            "type": "doc",
            "content": [
                {
                    "type": "paragraph",
                    "content": [{ "type": "text" }],
                },
            ],
        });
        assert_rejects_msg(
            action(
                &admin,
                "save_draft",
                json!({
                    "content": incomplete_text,
                    "published_version": 3,
                    "draft_version": 1,
                }),
            )
            .await,
            "Invalid course curriculum",
            |lower, _| lower.contains("invalid course curriculum"),
        );

        let expected = json!({ "published_version": 3, "draft_version": 1 });
        assert_eq!(
            action(&admin, "request_review", expected.clone()).await?["review"]["state"],
            "requested"
        );
        assert!(read(&learner).await?.get("review").is_none());
        assert_rejects_code(
            action(&learner, "approve_review", expected.clone()).await,
            "42501",
        );
        assert_rejects_code(action(&admin, "publish", expected.clone()).await, "PT409");
        assert_rejects_code(
            action(
                &admin,
                "save_draft",
                json!({
                    "published_version": 3,
                    "draft_version": 1,
                    "content": linked_content,
                }),
            )
            .await,
            "PT409",
        );
        assert_eq!(
            action(&admin, "return_review", expected.clone()).await?["review"]["state"],
            "returned"
        );
        assert_eq!(
            action(&admin, "request_review", expected.clone()).await?["review"]["state"],
            "requested"
        );
        assert_eq!(
            action(&admin, "approve_review", expected.clone()).await?["review"]["state"],
            "approved"
        );
        assert_rejects_code(
            action(
                &admin,
                "schedule_publish",
                json!({
                    "published_version": 3,
                    "draft_version": 1,
                    "publish_at": "2022-01-01T00:00:00Z",
                }),
            )
            .await,
            "22023",
        );
        let publish_at = format_utc_millis(now_ms() + 60_000)?;
        assert_eq!(
            action(
                &admin,
                "schedule_publish",
                json!({
                    "published_version": 3,
                    "draft_version": 1,
                    "publish_at": publish_at,
                }),
            )
            .await?["review"]["state"],
            "scheduled"
        );
        assert_eq!(
            db.sql("select private.run_scheduled_course_publications()")
                .await?,
            "0"
        );
        assert_rejects_code(
            db.actor(&admin, "select private.run_scheduled_course_publications()")
                .await,
            "42501",
        );
        db.sql(&format!(
            "update private.course_curriculum_reviews set publish_at=clock_timestamp() - interval '1 second'
    where run_id={} and state='scheduled'",
            q(&run)
        ))
        .await?;
        assert_eq!(
            db.sql("select private.run_scheduled_course_publications()")
                .await?,
            "1"
        );
        assert_eq!(
            db.sql("select private.run_scheduled_course_publications()")
                .await?,
            "0"
        );
        assert_eq!(read(&admin).await?["published_version"], 4);
        assert_eq!(read(&learner).await?["published_version"], 3);

        action(
            &admin,
            "save_draft",
            json!({
                "published_version": 4,
                "draft_version": 0,
                "content": content("revoked scheduler"),
            }),
        )
        .await?;
        let new_draft = json!({ "published_version": 4, "draft_version": 1 });
        action(&admin, "request_review", new_draft.clone()).await?;
        action(&admin, "approve_review", new_draft).await?;
        action(
            &admin,
            "schedule_publish",
            json!({
                "published_version": 4,
                "draft_version": 1,
                "publish_at": format_utc_millis(now_ms() + 60_000)?,
            }),
        )
        .await?;
        db.sql(&format!(
            "update public.profiles set active=false where id={};
    update private.course_curriculum_reviews set publish_at=clock_timestamp() - interval '1 second'
    where run_id={} and state='scheduled'",
            q(&admin),
            q(&run),
        ))
        .await?;
        assert_eq!(
            db.sql("select private.run_scheduled_course_publications()")
                .await?,
            "0"
        );
        db.sql(&format!(
            "update public.profiles set active=true where id={}",
            q(&admin)
        ))
        .await?;
        assert_eq!(read(&admin).await?["review"]["state"], "blocked");
        assert_eq!(read(&admin).await?["published_version"], 4);

        db.sql(&format!(
            "update public.course_enrolments set status='removed'
    where course_run_id={} and user_id={};",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_rejects_msg(
            read(&learner).await,
            "unavailable|access denied|curriculum",
            |lower, _| {
                lower.contains("unavailable")
                    || lower.contains("access denied")
                    || lower.contains("curriculum")
            },
        );
        println!(
            "PASS course authoring drafts, immutable revisions, learner isolation, restore, migration and validation"
        );

        Ok(())
    })
    .await
    .expect("db_course_authoring failed");
}
