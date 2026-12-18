//! Ported from `scripts/course-curriculum-catalogue-db-tests.mjs`.
//! Verify live author scopes and exact material remapping against disposable PostgreSQL.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use crate::qa::{QaError, require_portal_test_mode};

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching {pattern}, got {err}"
    );
}

fn make_lesson(title: &str, extra: Option<Value>) -> Value {
    let mut obj = json!({
        "id": random_uuid(),
        "title": title,
        "objectives": "Fictional learning objective",
        "duration_minutes": 25,
        "body": {
            "type": "doc",
            "content": [
                {
                    "type": "paragraph",
                    "content": [{ "type": "text", "text": "Fictional body" }],
                }
            ],
        },
    });
    if let (Some(map), Some(Value::Object(extra_map))) = (obj.as_object_mut(), extra) {
        for (k, v) in extra_map {
            map.insert(k, v);
        }
    }
    obj
}

fn make_module(title: &str, lessons: Vec<Value>, extra: Option<Value>) -> Value {
    let mut obj = json!({
        "id": random_uuid(),
        "title": title,
        "description": "",
        "lessons": lessons,
    });
    if let (Some(map), Some(Value::Object(extra_map))) = (obj.as_object_mut(), extra) {
        for (k, v) in extra_map {
            map.insert(k, v);
        }
    }
    obj
}

#[tokio::test]
async fn db_course_curriculum_catalogue() {
    if !require_portal_test_mode("db_course_curriculum_catalogue") {
        return;
    }

    with_default_test_database(
        "course_curriculum_catalogue",
        |db: Arc<TestDatabase>| async move {
            let manager = random_uuid();
            let teacher = random_uuid();
            let participant = random_uuid();
            let org = random_uuid();
            let other_org = random_uuid();
            let template = random_uuid();
            let destination = random_uuid();
            let source = random_uuid();
            let other = random_uuid();
            let foreign = random_uuid();
            let unpublished = random_uuid();
            let document = random_uuid();
            let version = random_uuid();
            let obsolete_version = random_uuid();
            let source_share = random_uuid();
            let destination_share = random_uuid();
            let obsolete_share = random_uuid();
            let staff_share = random_uuid();

            let roles = [
                (manager.as_str(), "admin"),
                (teacher.as_str(), "lecturer"),
                (participant.as_str(), "participant"),
            ];
            let runs = [
                (destination.as_str(), org.as_str(), true),
                (source.as_str(), org.as_str(), true),
                (other.as_str(), org.as_str(), true),
                (foreign.as_str(), other_org.as_str(), true),
                (unpublished.as_str(), org.as_str(), false),
            ];
            let teaching = [
                (destination.as_str(), random_uuid(), random_uuid()),
                (source.as_str(), random_uuid(), random_uuid()),
            ];
            let membership = random_uuid();

            let users_sql = roles
                .iter()
                .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let roles_sql = roles
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");
            let runs_sql = runs
                .iter()
                .map(|(id, organisation, published)| {
                    format!("({},{},{},{published})", q(id), q(&template), q(organisation))
                })
                .collect::<Vec<_>>()
                .join(",");
            let jobs_sql = teaching
                .iter()
                .map(|(run, job, _)| {
                    format!(
                        "({},{},'Fictional teaching','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms')",
                        q(job),
                        q(run),
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let claims_sql = teaching
                .iter()
                .map(|(_, job, claim)| {
                    format!(
                        "({},{},{},{},100,'EUR','fixed_total',100,'Fictional confirmed terms',1)",
                        q(claim),
                        q(job),
                        q(&teacher),
                        q(&random_uuid()),
                    )
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
    insert into auth.users(id,email,email_confirmed_at) values
      {users_sql};
    insert into public.user_roles(user_id,role) values
      {roles_sql};
    insert into public.organisations(id,name) values ({},'Fictional academy'),({},'Other fictional academy');
    insert into public.course_templates(id,title) values ({},'Fictional curriculum catalogue');
    insert into public.course_runs(id,template_id,organisation_id,published) values
      {runs_sql};
    insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
      select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
      from public.profiles where id={};
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
      values ({},{},'active',{},{},now());
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({},{},'enrolled',{});
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values
      {jobs_sql};
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values
      {claims_sql};
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ({},{},{},'personal','material','Fictional.pdf','application/pdf',10,'clean',{});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values ({},{},{},{},2,'fictional/current.pdf','Fictional.pdf','application/pdf',10,'clean',{}),
             ({},{},{},{},1,'fictional/previous.pdf','Fictional.pdf','application/pdf',10,'clean',{});
    update public.documents set current_version_id={} where id={};
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values ({},{},{},'participants','material',{}),
             ({},{},{},'all','material',{}),
             ({},{},{},'participants','material',{}),
             ({},{},{},'staff','material',{});
  ",
                q(&org),
                q(&other_org),
                q(&template),
                q(&membership),
                q(&org),
                q(&manager),
                q(&random_uuid()),
                q(&participant),
                q(&org),
                q(&participant),
                q(&membership),
                q(&manager),
                q(&destination),
                q(&participant),
                q(&manager),
                q(&document),
                q(&manager),
                q(&manager),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(&manager),
                q(&random_uuid()),
                q(&"a".repeat(64)),
                q(&obsolete_version),
                q(&document),
                q(&manager),
                q(&random_uuid()),
                q(&"b".repeat(64)),
                q(&version),
                q(&document),
                q(&source_share),
                q(&source),
                q(&version),
                q(&manager),
                q(&destination_share),
                q(&destination),
                q(&version),
                q(&manager),
                q(&obsolete_share),
                q(&destination),
                q(&obsolete_version),
                q(&manager),
                q(&staff_share),
                q(&destination),
                q(&version),
                q(&manager),
            ))
            .await?;

            for company in [&org, &other_org] {
                db.actor(
                    &manager,
                    &format!(
                        "select public.set_company_premium({},true,0,{})",
                        q(company),
                        q(&random_uuid()),
                    ),
                )
                .await?;
            }

            let shared = make_lesson(
                "Eligible reusable lesson",
                Some(json!({ "material_ids": [source_share] })),
            );
            let archived_lesson = make_lesson("Archived lesson", Some(json!({ "archived": true })));
            let archived_module = make_module(
                "Archived module",
                vec![make_lesson("Archived module lesson", None)],
                Some(json!({ "archived": true })),
            );
            let mut lessons_for_published = vec![shared.clone(), archived_lesson.clone()];
            for index in 1..=21 {
                lessons_for_published.push(make_lesson(&format!("Indexed lesson {index}"), None));
            }
            let source_content = json!({
                "modules": [
                    make_module("Fictional published module", lessons_for_published, None),
                    archived_module,
                ],
            });

            let publish_fixture = |run: &str, revision: i64, content: &Value| {
                let db = Arc::clone(&db);
                let run = run.to_owned();
                let manager = manager.clone();
                let content_res = serde_json::to_string(content);
                async move {
                    let content_json = content_res?;
                    db.sql(&format!(
                        "insert into private.course_content_revisions(course_run_id,version,content,published_by)
    values ({},{revision},{},{})",
                        q(&run),
                        q(&content_json),
                        q(&manager),
                    ))
                    .await
                }
            };

            publish_fixture(&source, 1, &source_content).await?;
            for (run, title) in [
                (&other, "Unassigned course lesson"),
                (&foreign, "Foreign course lesson"),
                (&unpublished, "Unpublished course lesson"),
            ] {
                publish_fixture(
                    run,
                    1,
                    &json!({
                        "modules": [make_module("Fictional module", vec![make_lesson(title, None)], None)],
                    }),
                )
                .await?;
            }

            let draft_content_json = serde_json::to_string(&json!({
                "modules": [make_module("Private draft", vec![make_lesson("Draft-only lesson", None)], None)],
            }))?;
            db.sql(&format!(
                "insert into private.course_content_drafts(course_run_id,base_version,version,content,updated_by)
    values ({},1,1,{},{})",
                q(&source),
                q(&draft_content_json),
                q(&manager),
            ))
            .await?;

            let call = |who: &str, args: &str| {
                let db = Arc::clone(&db);
                let who = who.to_owned();
                let destination = destination.clone();
                let args = args.to_owned();
                async move {
                    db.actor_json(
                        &who,
                        &format!(
                            "set local request.path='/rpc/course_curriculum_catalogue';
     set local request.method='GET';
     select public.require_portal_access();
     select public.course_curriculum_catalogue({}{args})",
                            q(&destination),
                        ),
                    )
                    .await
                }
            };

            let read_lesson = |who: &str, run: &str, id: &str, revision: i64| {
                call(
                    who,
                    &format!(
                        ", p_source_run_id=>{}, p_source_version=>{revision}, p_lesson_id=>{}",
                        q(run),
                        q(id),
                    ),
                )
            };

            let shared_id = shared["id"]
                .as_str()
                .ok_or_else(|| QaError::new("shared lesson missing id"))?
                .to_owned();
            let archived_lesson_id = archived_lesson["id"]
                .as_str()
                .ok_or_else(|| QaError::new("archived lesson missing id"))?
                .to_owned();

            let first = call(&teacher, "").await?;
            let first_items = first["items"]
                .as_array()
                .ok_or_else(|| QaError::new("first items missing"))?;
            assert_eq!(first_items.len(), 20);
            assert_eq!(first["next_offset"], 20);

            let last = call(&teacher, ", p_offset=>20").await?;
            let last_items = last["items"]
                .as_array()
                .ok_or_else(|| QaError::new("last items missing"))?;
            assert_eq!(last_items.len(), 2);
            assert_eq!(last["next_offset"], Value::Null);

            let unique_lessons: BTreeSet<&str> = first_items
                .iter()
                .chain(last_items.iter())
                .filter_map(|item| item["lesson_id"].as_str())
                .collect();
            assert_eq!(unique_lessons.len(), 22);

            let unassigned_search = call(&manager, ", p_search=>'UNASSIGNED'").await?;
            assert_eq!(
                unassigned_search["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("missing search items"))?
                    .len(),
                1
            );
            assert_eq!(
                call(&teacher, ", p_search=>'unassigned'").await?,
                json!({ "items": [], "next_offset": null })
            );
            for term in ["foreign", "unpublished course lesson", "draft-only", "archived"] {
                assert_eq!(
                    call(&manager, &format!(", p_search=>{}", q(term))).await?,
                    json!({ "items": [], "next_offset": null })
                );
            }
            assert_eq!(first["items"][0]["source_run_id"], source);
            let first_serialized = serde_json::to_string(&first)?;
            assert!(!first_serialized.contains("Fictional body"));
            assert!(!first_serialized.contains("material_ids"));
            assert!(!first_serialized.contains("draft_content"));

            assert_err_matches(call(&participant, "").await, "42501");
            assert_err_matches(read_lesson(&manager, &foreign, &shared_id, 1).await, "42501");
            assert_err_matches(read_lesson(&teacher, &other, &shared_id, 1).await, "42501");
            assert_err_matches(
                read_lesson(&teacher, &source, &archived_lesson_id, 1).await,
                "42501",
            );
            assert_err_matches(call(&teacher, ", p_source_version=>1").await, "22023");

            let selected = read_lesson(&teacher, &source, &shared_id, 1).await?["lesson"].clone();
            let mut expected_selected = shared
                .as_object()
                .cloned()
                .ok_or_else(|| QaError::new("shared must be object"))?;
            expected_selected.insert("material_ids".to_owned(), json!([destination_share]));
            assert_eq!(selected, Value::Object(expected_selected));

            db.sql(&format!(
                "update private.course_resources set removed_at=now() where id={}",
                q(&destination_share),
            ))
            .await?;
            assert_eq!(
                read_lesson(&teacher, &source, &shared_id, 1).await?["lesson"]["material_ids"],
                json!([])
            );

            let draft = |content: &Value, expected: i64| {
                let db = Arc::clone(&db);
                let teacher = teacher.clone();
                let destination = destination.clone();
                let payload_res = serde_json::to_string(&json!({
                    "content": content,
                    "published_version": 0,
                    "draft_version": expected,
                }));
                async move {
                    let payload_json = payload_res?;
                    db.actor_json(
                        &teacher,
                        &format!(
                            "select public.course_content_action({},
    'save_draft',{})",
                            q(&destination),
                            q(&payload_json),
                        ),
                    )
                    .await
                }
            };

            let mut imported = selected
                .as_object()
                .cloned()
                .ok_or_else(|| QaError::new("selected must be object"))?;
            imported.insert("id".to_owned(), Value::String(random_uuid()));
            imported.insert("material_ids".to_owned(), json!([]));
            let destination_content = json!({
                "modules": [make_module("Fictional destination module", vec![Value::Object(imported)], None)],
            });
            assert_eq!(
                draft(&destination_content, 0).await?["draft_content"],
                destination_content
            );
            assert_err_matches(draft(&destination_content, 0).await, "PT409");
            assert_eq!(
                db.sql_json(&format!(
                    "select content from private.course_content_revisions
    where course_run_id={} and version=1",
                    q(&source),
                ))
                .await?,
                source_content
            );

            publish_fixture(
                &source,
                2,
                &json!({
                    "modules": [make_module("Fictional revision two", vec![shared], None)],
                }),
            )
            .await?;
            assert_err_matches(read_lesson(&teacher, &source, &shared_id, 1).await, "PT409");
            assert_eq!(call(&teacher, "").await?["items"][0]["source_version"], 2);
            db.sql(&format!(
                "update public.job_claims set status='cancelled' where id={}",
                q(&teaching[1].2),
            ))
            .await?;
            assert_eq!(call(&teacher, "").await?["items"], json!([]));
            assert_err_matches(read_lesson(&teacher, &source, &shared_id, 2).await, "42501");

            println!(
                "Current course scopes, published lesson search, material remapping and independent optimistic drafts passed."
            );
            Ok(())
        },
    )
    .await
    .expect("db_course_curriculum_catalogue failed");
}
