//! Ported from `scripts/files-discovery-api-check.mjs`.
//! Canonical real Auth/REST cap reproduction and private document organisation.

use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::collections::HashSet;

async fn search_documents(who: &TestActor, suffix: &str, extra: Value) -> Result<Value, QaError> {
    let mut args = json!({ "p_search": suffix });
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            args[k] = v.clone();
        }
    }
    let result = checked(
        who.client.rpc("document_discovery", args).await?,
        "Read actual authorized discovery",
    )?;
    assert_lms_response("document_discovery", &result)?;
    Ok(result)
}

async fn write_document_organisation(
    who: &TestActor,
    id: &str,
    version: i64,
    tags: &[&str],
    folder: &str,
) -> Result<ApiResponse<Value>, QaError> {
    who.client
        .rpc(
            "save_document_organisation",
            json!({
                "p_document_id": id,
                "p_expected_version": version,
                "p_payload": { "tags": tags, "folder": folder },
            }),
        )
        .await
}

#[tokio::test]
async fn api_files_discovery() {
    if !require_portal_test_mode("api_files_discovery") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("file-discovery-owner", "lecturer").await?;
        let peer = fixture.actor("file-discovery-peer", "lecturer").await?;
        let admin = fixture.actor("file-discovery-admin", "admin").await?;
        let users = [owner.id.clone(), peer.id.clone(), admin.id.clone()];
        let job = random_uuid();

        {
            let service = fixture.service.clone();
            let users_cleanup = users.clone();
            let job_cleanup = job.clone();
            fixture.defer(async move {
                let user_refs: Vec<&str> = users_cleanup.iter().map(String::as_str).collect();
                checked(
                    service
                        .from("documents")
                        .delete()
                        .in_list("owner_id", &user_refs)
                        .execute()
                        .await?,
                    "Remove scoped metadata fixtures",
                )?;
                checked(
                    service
                        .from("jobs")
                        .delete()
                        .eq("id", &job_cleanup)
                        .execute()
                        .await?,
                    "Remove scoped sharing fixture",
                )?;
                Ok(())
            });
        }

        let needle = format!("Old-needle-{}.txt", fixture.suffix);
        let oldest = random_uuid();
        let now = jiff::Timestamp::now();
        let rows: Vec<Value> = (0..1005_i64)
            .map(|i| {
                let created_at = (now - jiff::SignedDuration::from_secs(i)).to_string();
                json!({
                    "id": if i == 1004 { oldest.clone() } else { random_uuid() },
                    "owner_id": owner.id,
                    "uploaded_by": owner.id,
                    "scope": "personal",
                    "kind": "material",
                    "original_name": if i == 1004 {
                        needle.clone()
                    } else {
                        format!("Recent-{}-{i}.txt", fixture.suffix)
                    },
                    "mime_type": "text/plain",
                    "size_bytes": 10,
                    "client_id": random_uuid(),
                    "created_at": created_at,
                })
            })
            .collect();

        checked(
            fixture
                .service
                .from("documents")
                .insert(Value::Array(rows))
                .execute()
                .await?,
            "Create >1000 fictional metadata rows",
        )?;
        fixture.sql("analyze public.documents;").await?;

        let legacy = checked(
            owner
                .client
                .from("documents")
                .select("id,original_name")
                .eq("owner_id", &owner.id)
                .order("created_at", false)
                .execute()
                .await?,
            "Reproduce actual capped original query",
        )?;
        let legacy_arr = legacy.as_array().expect("legacy rows must be an array");
        assert_eq!(legacy_arr.len(), 1000);
        assert!(
            !legacy_arr
                .iter()
                .any(|item| item["id"].as_str() == Some(oldest.as_str()))
        );

        assert_eq!(
            search_documents(&owner, &fixture.suffix, json!({ "p_search": needle }))
                .await?["items"][0]["id"]
                .as_str(),
            Some(oldest.as_str())
        );

        let mut page =
            search_documents(&owner, &fixture.suffix, json!({ "p_limit": 100 })).await?;
        let mut seen: Vec<String> = Vec::new();
        loop {
            let items = page["items"]
                .as_array()
                .expect("discovery items must be an array");
            for item in items {
                seen.push(
                    item["id"]
                        .as_str()
                        .expect("discovery item missing id")
                        .to_owned(),
                );
            }
            if page["has_more"].as_bool() != Some(true) {
                break;
            }
            let next_at = page["next_cursor"]["at"].clone();
            let next_id = page["next_cursor"]["id"].clone();
            page = search_documents(
                &owner,
                &fixture.suffix,
                json!({
                    "p_limit": 100,
                    "p_before_at": next_at,
                    "p_before_id": next_id,
                }),
            )
            .await?;
        }
        assert_eq!(seen.len(), 1005);
        let unique: HashSet<&str> = seen.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), 1005);

        let own = checked(
            write_document_organisation(&owner, &oldest, 0, &["Private-tag"], "Private folder")
                .await?,
            "Save actual personal organisation",
        )?;
        assert_lms_response("save_document_organisation", &own)?;
        assert_eq!(own["version"], 1);
        assert_eq!(
            search_documents(
                &owner,
                &fixture.suffix,
                json!({
                    "p_search": "",
                    "p_tag": "private-tag",
                    "p_folder": "private folder",
                }),
            )
            .await?["items"][0]["id"]
                .as_str(),
            Some(oldest.as_str())
        );
        assert_eq!(
            search_documents(
                &peer,
                &fixture.suffix,
                json!({
                    "p_search": "",
                    "p_tag": "private-tag",
                }),
            )
            .await?["items"],
            json!([])
        );
        fixture.password_only(&admin.client).await?;
        assert_eq!(
            search_documents(
                &admin,
                &fixture.suffix,
                json!({
                    "p_search": "",
                    "p_folder": "Private folder",
                }),
            )
            .await?["items"],
            json!([])
        );
        assert_eq!(
            write_document_organisation(&admin, &oldest, 0, &["Intrusion"], "Intrusion")
                .await?
                .error_code(),
            Some("42501")
        );

        let (r1, r2) = tokio::join!(
            write_document_organisation(&owner, &oldest, 1, &["A"], "A"),
            write_document_organisation(&owner, &oldest, 1, &["B"], "B"),
        );
        let concurrent = [r1?, r2?];
        assert_eq!(
            concurrent.iter().filter(|r| r.error.is_none()).count(),
            1
        );
        let conflict = concurrent
            .iter()
            .find(|r| r.error.is_some())
            .expect("expected CAS conflict");
        assert_eq!(conflict.status, 409);
        assert_eq!(conflict.error_code(), Some("PT409"));

        assert_eq!(
            owner
                .client
                .rpc("document_discovery", json!({ "p_limit": 101 }))
                .await?
                .error_code(),
            Some("22023")
        );
        assert_eq!(
            owner
                .client
                .rpc(
                    "save_document_organisation",
                    json!({
                        "p_document_id": oldest,
                        "p_expected_version": 2,
                        "p_payload": { "tags": [], "folder": "", "user_id": peer.id },
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "title": format!("Fictional sharing {}", fixture.suffix),
                    "customer_name": "Fictional client",
                    "delivery_type": "online",
                    "status": "published",
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional terms",
                    "created_by": admin.id,
                }))
                .execute()
                .await?,
            "Create scoped shared document context",
        )?;
        let shared = random_uuid();
        checked(
            fixture
                .service
                .from("documents")
                .insert(json!({
                    "id": shared,
                    "owner_id": owner.id,
                    "uploaded_by": owner.id,
                    "scope": "job_before",
                    "kind": "material",
                    "job_id": job,
                    "original_name": format!("Shared-{}.txt", fixture.suffix),
                    "mime_type": "text/plain",
                    "size_bytes": 10,
                    "client_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Shared metadata fixture",
        )?;

        checked(
            write_document_organisation(&owner, &shared, 0, &["Only A"], "A").await?,
            "Owner shared-file personal labels",
        )?;
        checked(
            write_document_organisation(&peer, &shared, 0, &["Only B"], "B").await?,
            "Peer independent shared-file labels",
        )?;
        assert_eq!(
            search_documents(
                &owner,
                &fixture.suffix,
                json!({ "p_search": format!("Shared-{}", fixture.suffix) }),
            )
            .await?["items"][0]["personal_folder"],
            "A"
        );
        assert_eq!(
            search_documents(
                &peer,
                &fixture.suffix,
                json!({ "p_search": format!("Shared-{}", fixture.suffix) }),
            )
            .await?["items"][0]["personal_folder"],
            "B"
        );

        checked(
            fixture
                .service
                .from("jobs")
                .update(json!({ "status": "draft" }))
                .eq("id", &job)
                .execute()
                .await?,
            "Revoke scoped pre-claim access",
        )?;
        assert_eq!(
            search_documents(
                &peer,
                &fixture.suffix,
                json!({ "p_search": "", "p_tag": "Only B" }),
            )
            .await?["items"],
            json!([])
        );
        assert_eq!(
            write_document_organisation(&peer, &shared, 1, &[], "")
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            owner
                .client
                .rpc(
                    "rename_document",
                    json!({
                        "p_id": oldest,
                        "p_name": needle,
                        "p_delete": true,
                    }),
                )
                .await?,
            "Archive own metadata fixture",
        )?;
        assert_eq!(
            search_documents(&owner, &fixture.suffix, json!({ "p_search": needle }))
                .await?["items"],
            json!([])
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &peer.id)
                .execute()
                .await?,
            "Suspend own peer fixture",
        )?;
        assert_eq!(
            peer.client
                .rpc_empty("document_discovery")
                .await?
                .error_code(),
            Some("42501")
        );

        let anonymous = fixture.anon_client()?;
        let denied = anonymous.rpc_empty("document_discovery").await?;
        assert!(denied.error.is_some());
        assert!(denied.data.is_none());

        println!(
            "PASS actual native Auth/REST: original1000-row loss reproduced without raising cap, complete keyset discovery, literal filename search, private tags/folders, CAS race, admin/foreign denial, context revocation, archive and old-token/anonymous guards. Metadata fixtures are not uploaded-byte acceptance."
        );
        Ok(())
    })
    .await
    .expect("api_files_discovery failed");
}
