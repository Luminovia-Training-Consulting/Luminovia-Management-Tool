//! Ported from `scripts/job-picker-api-check.mjs`.
//! Auth/password-only authentication/REST proof for purpose-scoped metadata; canonical disposable stack only.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_job_picker() {
    if !qa::require_portal_test_mode("api_job_picker") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("picker-admin", "admin").await?;
        let teacher = fixture.actor("picker-teacher", "lecturer").await?;
        let learner = fixture.actor("picker-learner", "participant").await?;
        let client = fixture.actor("picker-client", "client").await?;

        let org = random_uuid();
        let template = random_uuid();
        let old_template = random_uuid();
        let mut ids: Vec<String> = (0..1057).map(|_| random_uuid()).collect();
        ids.sort();
        let mut runs: Vec<String> = (0..1057).map(|_| random_uuid()).collect();
        runs.sort();
        let duplicate = random_uuid();
        let standalone = random_uuid();

        let label = format!("Fictional picker {}", fixture.suffix);
        let course_name = format!("{label} course");
        let needle = format!("{label} literal %_");
        let created = "2040-01-01T00:00:00Z";

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let admin_id = admin.id.clone();
            let client_id = client.id.clone();
            let org_id = org.clone();
            let template_id = template.clone();
            let old_template_id = old_template.clone();
            let run0 = runs[0].clone();
            fixture.defer(async move {
                fixture_cleanup
                    .sql(&format!(
                        "delete
                 from public.chat_members
                 where room_id in (select id from public.chat_rooms where owner_id = '{admin_id}');
                delete
                from public.chat_rooms
                where owner_id = '{admin_id}';
                update public.documents
                set current_version_id=null
                where owner_id = '{admin_id}';
                delete
                from public.document_versions
                where document_id in (select id from public.documents where owner_id = '{admin_id}');
                delete
                from public.documents
                where owner_id = '{admin_id}';
                delete
                from public.jobs
                where created_by = '{admin_id}';
                delete
                from public.course_enrolments
                where course_run_id = '{run0}';
                delete
                from public.course_sessions
                where course_run_id in (select id from public.course_runs where organisation_id = '{org_id}');
                delete
                from public.course_runs
                where organisation_id = '{org_id}';
                delete
                from public.course_templates
                where id in ('{template_id}', '{old_template_id}');
                delete
                from private.company_premium_audit
                where organisation_id = '{org_id}';
                delete
                from public.client_organisation_memberships
                where organisation_id = '{org_id}' and user_id = '{client_id}';
                delete
                from public.organisations
                where id = '{org_id}';"
                    ))
                    .await?;
                Ok(())
            });
        }

        checked(
            fixture
                .service
                .from("organisations")
                .insert(json!({ "id": org, "name": label }))
                .execute()
                .await?,
            "Create own fictional organisation",
        )?;
        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!([
                    { "id": template, "title": course_name },
                    { "id": old_template, "title": needle },
                ]))
                .execute()
                .await?,
            "Create owned course titles",
        )?;

        for offset in (0..runs.len()).step_by(100) {
            let end = (offset + 100).min(runs.len());
            let part = &runs[offset..end];
            let run_rows: Vec<Value> = part
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    json!({
                        "id": id,
                        "template_id": if offset + i == 0 { &old_template } else { &template },
                        "organisation_id": org,
                        "created_at": created,
                    })
                })
                .collect();
            checked(
                fixture
                    .service
                    .from("course_runs")
                    .insert(Value::Array(run_rows))
                    .execute()
                    .await?,
                "Create owned course run page",
            )?;

            let job_rows: Vec<Value> = part
                .iter()
                .enumerate()
                .map(|(i, course_run_id)| {
                    json!({
                        "id": ids[offset + i],
                        "course_run_id": course_run_id,
                        "title": format!("Hidden commercial {} {}", fixture.suffix, offset + i),
                        "customer_name": label,
                        "delivery_type": "online",
                        "status": "draft",
                        "amount": 25,
                        "total_amount": 100,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "terms": "Fictional private terms",
                        "requires_contract": false,
                        "created_at": created,
                        "created_by": admin.id,
                    })
                })
                .collect();
            checked(
                fixture
                    .service
                    .from("jobs")
                    .insert(Value::Array(job_rows))
                    .execute()
                    .await?,
                "Create owned offer page",
            )?;
        }

        let extra_jobs: Vec<Value> = [
            json!({
                "id": duplicate,
                "course_run_id": runs[0],
                "title": format!("Hidden duplicate {}", fixture.suffix),
                // Related historic offers still share the course binding.
                "status": "archived",
            }),
            json!({
                "id": standalone,
                "course_run_id": Value::Null,
                "title": format!("Hidden standalone {}", fixture.suffix),
                "status": "draft",
            }),
        ]
        .into_iter()
        .map(|mut row| {
            let map = row.as_object_mut().expect("job object");
            map.insert("customer_name".to_owned(), json!(label));
            map.insert("delivery_type".to_owned(), json!("online"));
            map.insert("amount".to_owned(), json!(25));
            map.insert("total_amount".to_owned(), json!(100));
            map.insert("currency".to_owned(), json!("EUR"));
            map.insert("rate_unit".to_owned(), json!("fixed_total"));
            map.insert("terms".to_owned(), json!("Fictional private terms"));
            map.insert("requires_contract".to_owned(), json!(false));
            map.insert("created_at".to_owned(), json!("2041-01-01T00:00:00Z"));
            map.insert("created_by".to_owned(), json!(admin.id));
            row
        })
        .collect();

        checked(
            fixture
                .service
                .from("jobs")
                .insert(Value::Array(extra_jobs))
                .execute()
                .await?,
            "Create one archived same-course offer and one standalone draft",
        )?;

        checked(
            fixture
                .service
                .from("course_sessions")
                .insert(json!({
                    "course_run_id": runs[0],
                    "starts_at": "2060-01-01T08:00:00Z",
                    "ends_at": "2060-01-01T10:00:00Z",
                }))
                .execute()
                .await?,
            "Create exact course schedule metadata",
        )?;

        for purpose in ["job_attachment", "participant_course"] {
            let res = admin
                .client
                .rpc("job_picker", json!({ "p_purpose": purpose }))
                .await?;
            assert!(
                res.data
                    .as_ref()
                    .and_then(|d| d.get("items"))
                    .is_some_and(Value::is_array),
                "Current admin permission authorizes the {purpose} picker"
            );
            for who in [&teacher, &learner, &client] {
                assert_eq!(
                    who.client
                        .rpc("job_picker", json!({ "p_purpose": purpose }))
                        .await?
                        .error_code(),
                    Some("42501")
                );
            }
        }

        fixture.password_only(&admin.client).await?;

        let old = checked(
            admin
                .client
                .from("jobs")
                .select("id")
                .eq("created_by", &admin.id)
                .order("created_at.desc,id", false)
                .execute()
                .await?,
            "Reproduce actual old full-table cap",
        )?;
        let old_arr = old.as_array().ok_or_else(|| QaError::new("old jobs array"))?;
        assert_eq!(old_arr.len(), 1000);
        assert!(
            !old_arr
                .iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(ids[0].as_str()))
        );

        let read = |who: &TestActor, purpose: &str, extra: Value| {
            let client = who.client.clone();
            let mut body = json!({
                "p_purpose": purpose,
                "p_search": label,
                "p_limit": 100,
            });
            if let (Some(base), Some(ext)) = (body.as_object_mut(), extra.as_object()) {
                for (k, v) in ext {
                    base.insert(k.clone(), v.clone());
                }
            }
            async move {
                checked(
                    client.rpc("job_picker", body).await?,
                    "Read actual purpose metadata",
                )
            }
        };

        for (purpose, count) in [("job_attachment", 1059_usize), ("participant_course", 1057)] {
            let mut cursor: Value = Value::Null;
            let mut items: Vec<Value> = Vec::new();
            loop {
                let page = read(&admin, purpose, json!({ "p_cursor": cursor })).await?;
                let page_items = page["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("job_picker page items array"))?;
                assert!(page_items.len() <= 100);
                items.extend(page_items.iter().cloned());
                cursor = page["next_cursor"].clone();
                assert_eq!(page["has_more"].as_bool(), Some(!cursor.is_null()));
                if cursor.is_null() {
                    break;
                }
            }
            assert_eq!(items.len(), count);
            let distinct_key = if purpose == "participant_course" {
                "course_run_id"
            } else {
                "id"
            };
            let distinct: BTreeSet<&str> = items
                .iter()
                .filter_map(|row| row.get(distinct_key).and_then(Value::as_str))
                .collect();
            assert_eq!(distinct.len(), count);
            for row in &items {
                let mut keys: Vec<&str> = row
                    .as_object()
                    .ok_or_else(|| QaError::new("job_picker row object"))?
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort_unstable();
                assert_eq!(
                    keys,
                    [
                        "course_run_id",
                        "customer_name",
                        "id",
                        "starts_at",
                        "time_zone",
                        "title",
                    ]
                );
            }
        }

        let course = read(
            &admin,
            "participant_course",
            json!({
                "p_search": needle,
                "p_selected_id": duplicate,
            }),
        )
        .await?;
        let course_items = course["items"]
            .as_array()
            .ok_or_else(|| QaError::new("course items array"))?;
        assert_eq!(course_items.len(), 1);
        assert_eq!(course_items[0]["id"], ids[0]);
        assert_eq!(course_items[0]["title"], needle);
        assert_eq!(course["selected"]["id"], duplicate);
        assert_eq!(course["selected"]["title"], needle);

        let hidden_search = read(
            &admin,
            "participant_course",
            json!({ "p_search": format!("Hidden commercial {}", fixture.suffix) }),
        )
        .await?;
        assert_eq!(
            hidden_search["items"]
                .as_array()
                .ok_or_else(|| QaError::new("hidden search items array"))?
                .len(),
            0
        );

        let first = read(&admin, "job_attachment", json!({ "p_limit": 1 })).await?;
        assert_eq!(
            admin
                .client
                .rpc(
                    "job_picker",
                    json!({
                        "p_purpose": "participant_course",
                        "p_search": label,
                        "p_cursor": first["next_cursor"],
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let chat_args = json!({
            "p_title": label,
            "p_kind": "participant_course",
            "p_member_ids": [learner.id],
            "p_job_id": course_items[0]["id"],
        });
        let without_premium = admin.client.rpc("create_chat_group", chat_args.clone()).await?;
        assert_eq!(without_premium.error_code(), Some("42501"));
        let without_premium_msg = without_premium
            .error
            .as_ref()
            .map(|e| e.message.as_str())
            .unwrap_or("");
        assert!(
            without_premium_msg.contains("Company Premium LMS is OFF"),
            "unexpected error message: {without_premium_msg}"
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Link the authorised company actor for this course",
        )?;
        fixture
            .enable_premium_and_link_participant(&admin, &client, &learner, &org)
            .await?;
        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": runs[0],
                        "p_user_id": learner.id,
                        "p_status": "enrolled",
                    }),
                )
                .await?,
            "Enrol the consenting participant in the exact selected course",
        )?;
        let room_val = checked(
            admin.client.rpc("create_chat_group", chat_args).await?,
            "Create participant channel from selected binding",
        )?;
        let room = room_val
            .as_str()
            .ok_or_else(|| QaError::new("create_chat_group returned non-string room id"))?
            .to_owned();

        let channel = checked(
            fixture
                .service
                .from("chat_rooms")
                .select("course_run_id,job_id")
                .eq("id", &room)
                .single()
                .execute()
                .await?,
            "Read actual resulting participant scope",
        )?;
        assert_eq!(channel["course_run_id"], runs[0]);
        assert_eq!(channel["job_id"], Value::Null);
        assert_eq!(
            checked(
                learner
                    .client
                    .rpc("course_chat_rooms", json!({ "p_run_id": runs[0] }))
                    .await?,
                "course_chat_rooms",
            )?,
            json!([{ "id": room, "title": label, "can_post": true }])
        );

        assert_eq!(
            admin
                .client
                .rpc(
                    "create_chat_group",
                    json!({
                        "p_title": label,
                        "p_kind": "participant_course",
                        "p_member_ids": [learner.id],
                        "p_job_id": duplicate,
                    }),
                )
                .await?
                .error_code(),
            Some("23505")
        );

        let file_choice = read(
            &admin,
            "job_attachment",
            json!({ "p_search": label, "p_selected_id": ids[0] }),
        )
        .await?["selected"]
            .clone();
        assert_eq!(file_choice["id"], ids[0]);

        let upload = checked(
            admin
                .client
                .rpc(
                    "reserve_document",
                    json!({
                        "p_name": "Fictional-picker.txt",
                        "p_mime": "text/plain",
                        "p_size": 12,
                        "p_scope": "job_after",
                        "p_kind": "material",
                        "p_room_id": Value::Null,
                        "p_job_id": file_choice["id"],
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Bind selected exact offer to actual upload reservation",
        )?;
        let doc_id = upload["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reserve_document missing document_id"))?;
        let doc = checked(
            fixture
                .service
                .from("documents")
                .select("job_id,scope,status")
                .eq("id", doc_id)
                .single()
                .execute()
                .await?,
            "Read actual reservation scope",
        )?;
        assert_eq!(doc["job_id"], ids[0]);
        assert_eq!(doc["scope"], "job_after");
        assert_eq!(doc["status"], "quarantined");

        // Internal administrators may toggle their own regular lecturer role.
        // Prove a denied senior lecturer self-assignment leaves roles and audit
        // history unchanged before checking existing-token suspension.
        let actual_roles = || {
            let admin_client = admin.client.clone();
            let admin_id = admin.id.clone();
            async move {
                checked(
                    admin_client
                        .from("user_roles")
                        .select("role")
                        .eq("user_id", &admin_id)
                        .order("role", true)
                        .execute()
                        .await?,
                    "Read current actor roles through actual RLS",
                )
            }
        };
        let roles_before_self_write = actual_roles().await?;
        assert_eq!(roles_before_self_write, json!([{ "role": "admin" }]));
        let audit_before_self_write = fixture
            .sql(&format!(
                "select count(*)
             from public.audit_events
             where actor_id = {}",
                q(&admin.id)
            ))
            .await?;
        assert_eq!(
            admin
                .client
                .rpc(
                    "set_account_roles",
                    json!({
                        "p_user_id": admin.id,
                        "p_roles": ["admin", "senior_lecturer"],
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(actual_roles().await?, roles_before_self_write);
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*)
                 from public.audit_events
                 where actor_id = {}",
                    q(&admin.id)
                ))
                .await?,
            audit_before_self_write
        );

        let origins_count: i64 = fixture
            .sql(&format!(
                "select count(*)
                     from private.participant_chat_origins
                     where room_id = {}",
                q(&room)
            ))
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("invalid count: {e}")))?;
        assert!(
            origins_count > 0,
            "The created participant room records its membership origins"
        );
        fixture
            .sql(&format!(
                "delete
                   from public.chat_members
                   where room_id = {}",
                q(&room)
            ))
            .await?;
        fixture
            .sql(&format!(
                "delete
                   from public.chat_rooms
                   where id = {}",
                q(&room)
            ))
            .await?;
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*)
                 from private.participant_chat_origins
                 where room_id = {}",
                    q(&room)
                ))
                .await?,
            "0",
            "Deleting an owned room cascades its dependent membership-origin metadata"
        );

        fixture
            .sql(&format!(
                "update public.profiles
             set active= false
             where id = {}",
                q(&admin.id)
            ))
            .await?;
        assert_eq!(
            admin
                .client
                .rpc(
                    "job_picker",
                    json!({
                        "p_purpose": "job_attachment",
                        "p_selected_id": ids[0],
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST scoped-picker roles; unchanged1000cap→1059jobs/1057distinctruns; literal/metadata privacy/cursor; real selected upload reservation and participant channel; senior lecturer self-assignment refused without role/audit mutation; existing-token suspension."
        );
        Ok(())
    })
    .await
    .expect("api_job_picker failed");
}
