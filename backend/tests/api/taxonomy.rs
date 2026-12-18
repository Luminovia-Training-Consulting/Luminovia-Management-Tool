//! Ported from `scripts/taxonomy-api-check.mjs`.
//! Actual local Auth/password-only authentication/REST taxonomy journey, guarded by the canonical fixture.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn topic_payload(label: &str, suffix: &str, parent_id: Option<&str>) -> Value {
    json!({
        "label_de": label,
        "label_en": format!("EN {label}"),
        "kind": "tool",
        "parent_id": parent_id,
        "aliases": [format!("Alias-{suffix}"), " second "],
        "description_de": "Fiktive Beschreibung",
        "description_en": "Fictional description",
    })
}

#[tokio::test]
async fn api_taxonomy() {
    if !require_portal_test_mode("api_taxonomy") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("taxonomy-manager", "management").await?;
        let lecturer = fixture.actor("taxonomy-lecturer", "lecturer").await?;
        let client = fixture.actor("taxonomy-client", "client").await?;
        let peer = fixture.actor("taxonomy-peer", "lecturer").await?;

        let ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let template = random_uuid();

        {
            let service = fixture.service.clone();
            let ids_cleanup = Arc::clone(&ids);
            let template_cleanup = template.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("course_template_topics")
                        .delete()
                        .eq("template_id", &template_cleanup)
                        .execute()
                        .await?,
                    "Remove own template links",
                )?;
                checked(
                    service
                        .from("course_templates")
                        .delete()
                        .eq("id", &template_cleanup)
                        .execute()
                        .await?,
                    "Remove own template",
                )?;
                let topic_ids = {
                    let guard = ids_cleanup.lock().expect("ids mutex");
                    guard.clone()
                };
                if !topic_ids.is_empty() {
                    let id_refs: Vec<&str> = topic_ids.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("lecturer_topics")
                            .delete()
                            .in_list("topic_id", &id_refs)
                            .execute()
                            .await?,
                        "Remove own expertise links",
                    )?;
                    checked(
                        service
                            .from("topics")
                            .delete()
                            .in_list("id", &id_refs)
                            .execute()
                            .await?,
                        "Remove own taxonomy graph",
                    )?;
                }
                Ok(())
            });
        }

        assert!(
            lecturer
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": topic_payload("Lecturer denied", &fixture.suffix, None),
                        "p_version": 0,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        fixture.password_only(&manager.client).await?;

        // Parent/child records are created through the real API; their references must stay stable after later archival.
        let parent_val = checked(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": topic_payload(&format!("Parent-{}", fixture.suffix), &fixture.suffix, None),
                        "p_version": 0,
                    }),
                )
                .await?,
            "Create actual root catalogue entry",
        )?;
        let parent = parent_val
            .as_str()
            .expect("parent topic id must be string")
            .to_owned();
        ids.lock().expect("ids mutex").push(parent.clone());

        let child_val = checked(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": topic_payload(
                            &format!("Child-{}", fixture.suffix),
                            &fixture.suffix,
                            Some(&parent),
                        ),
                        "p_version": 0,
                    }),
                )
                .await?,
            "Create actual child catalogue entry",
        )?;
        let child = child_val
            .as_str()
            .expect("child topic id must be string")
            .to_owned();
        ids.lock().expect("ids mutex").push(child.clone());

        checked(
            lecturer
                .client
                .from("lecturer_topics")
                .insert(json!({ "user_id": lecturer.id, "topic_id": child }))
                .execute()
                .await?,
            "Select active topic through actual RLS",
        )?;
        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({
                    "id": template,
                    "title": format!("Private taxonomy template {}", fixture.suffix),
                }))
                .execute()
                .await?,
            "Create private linked template",
        )?;
        checked(
            fixture
                .service
                .from("course_template_topics")
                .insert(json!({ "template_id": template, "topic_id": child }))
                .execute()
                .await?,
            "Link same real topic identity",
        )?;

        // Discovery combines alias filtering with current resource permissions without revealing private templates.
        let query = json!({
            "p_search": format!("Alias-{}", fixture.suffix),
            "p_kind": "tool",
            "p_include_archived": false,
        });
        let own = checked(
            manager.client.rpc("taxonomy_catalogue", query.clone()).await?,
            "Search normalized aliases over REST",
        )?;
        let own_arr = own.as_array().expect("own taxonomy array");
        assert_eq!(own_arr.len(), 2);
        let child_row = own_arr
            .iter()
            .find(|row| row["id"].as_str() == Some(child.as_str()))
            .expect("child topic in catalogue");
        assert_eq!(
            child_row["related_courses"][0]["id"].as_str(),
            Some(template.as_str())
        );

        for person in [&lecturer, &client] {
            let scoped = checked(
                person.client.rpc("taxonomy_catalogue", query.clone()).await?,
                "Read permission-filtered catalogue",
            )?;
            let scoped_arr = scoped.as_array().expect("scoped taxonomy array");
            assert_eq!(scoped_arr.len(), 2);
            assert!(
                scoped_arr
                    .iter()
                    .all(|row| row["related_courses"].as_array().is_some_and(Vec::is_empty))
            );
        }

        assert!(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": parent,
                        "p_payload": topic_payload(
                            &format!("Parent-{}", fixture.suffix),
                            &fixture.suffix,
                            Some(&child),
                        ),
                        "p_version": 1,
                    }),
                )
                .await?
                .error
                .is_some(),
            "REST hierarchy cycle denied"
        );

        let renamed = format!("Renamed-{}", fixture.suffix);
        checked(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": child,
                        "p_payload": topic_payload(&renamed, &fixture.suffix, Some(&parent)),
                        "p_version": 1,
                    }),
                )
                .await?,
            "Rename while preserving identity",
        )?;
        assert!(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": child,
                        "p_payload": topic_payload("Stale", &fixture.suffix, None),
                        "p_version": 1,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Stale real writer denied"
        );

        checked(
            manager
                .client
                .rpc(
                    "set_taxonomy_topic_archived",
                    json!({
                        "p_id": child,
                        "p_archived": true,
                        "p_version": 2,
                    }),
                )
                .await?,
            "Archive exact observed version",
        )?;
        assert_eq!(
            checked(
                lecturer
                    .client
                    .rpc(
                        "taxonomy_catalogue",
                        json!({
                            "p_search": renamed,
                            "p_kind": "",
                            "p_include_archived": false,
                        }),
                    )
                    .await?,
                "Archived hidden from discovery",
            )?,
            json!([])
        );

        let old_refs = checked(
            lecturer
                .client
                .from("lecturer_topics")
                .select("topic_id")
                .eq("topic_id", &child)
                .execute()
                .await?,
            "Historical expertise remains",
        )?;
        assert_eq!(
            old_refs.as_array().expect("old_refs array").len(),
            1
        );

        let archived_selection = peer
            .client
            .from("lecturer_topics")
            .insert(json!({ "user_id": peer.id, "topic_id": child }))
            .execute()
            .await?;
        assert_eq!(
            archived_selection.error_code(),
            Some("23514"),
            "Eligible peer's new archived selection is denied by the actual archive guard"
        );
        assert!(
            lecturer
                .client
                .rpc(
                    "taxonomy_catalogue",
                    json!({ "p_include_archived": true }),
                )
                .await?
                .error
                .is_some()
        );

        checked(
            manager
                .client
                .rpc(
                    "set_taxonomy_topic_archived",
                    json!({
                        "p_id": child,
                        "p_archived": false,
                        "p_version": 3,
                    }),
                )
                .await?,
            "Restore versioned entry",
        )?;

        assert!(
            manager
                .client
                .from("topics")
                .update(json!({ "label_de": "Direct forged mutation" }))
                .eq("id", &child)
                .execute()
                .await?
                .error
                .is_some(),
            "Even password-only authentication managers cannot bypass CRUD RPC"
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &manager.id)
                .execute()
                .await?,
            "Suspend test manager",
        )?;
        assert!(
            manager
                .client
                .rpc(
                    "save_taxonomy_topic",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": topic_payload("Suspended", &fixture.suffix, None),
                        "p_version": 0,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Existing suspended token immediately denied"
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST taxonomy creation/search/hierarchy, private related-template projection, optimistic conflict, archive/restore and preserved historic expertise, direct-write and existing-token suspension denial."
        );
        Ok(())
    })
    .await
    .expect("api_taxonomy failed");
}
