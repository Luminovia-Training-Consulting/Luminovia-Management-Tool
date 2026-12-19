//! Ported from `scripts/unified-search-api-check.mjs`.
//! Actual authenticated cursor pagination and resource revocation.

use std::collections::HashSet;
use std::sync::Arc;

use jiff::Timestamp;
use serde_json::{Value, json};
use url::Url;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

async fn search(
    client: &SupabaseClient,
    query: &str,
    cursor: Option<&Value>,
) -> Result<Value, QaError> {
    checked(
        client
            .rpc(
                "unified_search",
                json!({
                    "p_query": query,
                    "p_kind": "files",
                    "p_after_kind": cursor.and_then(|c| c.get("kind")).cloned().unwrap_or(Value::Null),
                    "p_after_title": cursor.and_then(|c| c.get("title")).cloned().unwrap_or(Value::Null),
                    "p_after_id": cursor.and_then(|c| c.get("id")).cloned().unwrap_or(Value::Null),
                    "p_limit": 40,
                }),
            )
            .await?,
        "Search with actual authenticated REST",
    )
}

#[tokio::test]
async fn api_unified_search() {
    if !qa::require_portal_test_mode("api_unified_search") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("unified-search-owner", "lecturer").await?;
        let peer = fixture.actor("unified-search-peer", "lecturer").await?;
        let file = random_uuid();
        let peer_file = random_uuid();
        let prefix = format!("Fictional-search-{}", random_uuid());

        let cleanup_fixture = Arc::clone(&fixture);
        let owner_id = owner.id.clone();
        let peer_id = peer.id.clone();
        fixture.defer(async move {
            let owner_q = q(&owner_id);
            let peer_q = q(&peer_id);
            cleanup_fixture
                .sql(&format!(
                    "delete\n\
                     from public.documents\n\
                     where owner_id in ({owner_q}, {peer_q});\n\
                    delete\n\
                    from public.notifications\n\
                    where user_id in ({owner_q}, {peer_q});"
                ))
                .await?;
            Ok(())
        });

        let expected_name = format!("{prefix} ä %_&?#.pdf");
        checked(
            fixture
                .service
                .from("documents")
                .insert(json!([
                    {
                        "id": file,
                        "owner_id": owner.id,
                        "uploaded_by": owner.id,
                        "scope": "personal",
                        "kind": "material",
                        "original_name": expected_name,
                        "mime_type": "application/pdf",
                        "size_bytes": 1,
                        "status": "clean",
                        "client_id": random_uuid(),
                    },
                    {
                        "id": peer_file,
                        "owner_id": peer.id,
                        "uploaded_by": peer.id,
                        "scope": "personal",
                        "kind": "material",
                        "original_name": format!("{prefix} peer private.pdf"),
                        "mime_type": "application/pdf",
                        "size_bytes": 1,
                        "status": "clean",
                        "client_id": random_uuid(),
                    },
                ]))
                .execute()
                .await?,
            "Create only fictional file metadata",
        )?;

        let result = search(&owner.client, &prefix, None).await?;
        let owner_ids: Vec<&str> = result["items"]
            .as_array()
            .ok_or_else(|| QaError::new("unified_search items must be an array"))?
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(owner_ids, vec![file.as_str()]);

        let item_url = result["items"][0]["url"]
            .as_str()
            .ok_or_else(|| QaError::new("search result item missing url"))?;
        let parsed_url = Url::parse("https://example.invalid")
            .map_err(|e| QaError::new(e.to_string()))?
            .join(item_url)
            .map_err(|e| QaError::new(format!("Invalid search result URL {item_url}: {e}")))?;
        let q_param = parsed_url
            .query_pairs()
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned());
        assert_eq!(q_param.as_deref(), Some(expected_name.as_str()));

        let peer_result = search(&peer.client, &prefix, None).await?;
        let peer_ids: Vec<&str> = peer_result["items"]
            .as_array()
            .ok_or_else(|| QaError::new("peer unified_search items must be an array"))?
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(peer_ids, vec![peer_file.as_str()]);

        let owner_q = q(&owner.id);
        let page_prefix_q = q(&format!("{prefix} page "));
        fixture
            .sql(&format!(
                "insert into public.documents(owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)\n\
                 select {owner_q},\n\
                        {owner_q},\n\
                        'personal',\n\
                        'material',\n\
                        {page_prefix_q} || lpad(i::text, 4, '0') || '.txt',\n\
                        'text/plain',\n\
                        1,\n\
                        'clean',\n\
                        gen_random_uuid()\n\
                 from generate_series(1, 1005) i;"
            ))
            .await?;
        fixture.sql("analyze public.documents;").await?;

        let mut ids = HashSet::new();
        let mut cursor: Option<Value> = None;
        let page_query = format!("{prefix} page");
        loop {
            let page = search(&owner.client, &page_query, cursor.as_ref()).await?;
            let items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("paginated unified_search items must be an array"))?;
            for row in items {
                let id = row["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("search item missing id"))?
                    .to_owned();
                assert!(ids.insert(id), "Duplicate row id across cursor pages");
            }
            let next_cursor = page
                .get("next_cursor")
                .filter(|v| !v.is_null())
                .cloned();
            assert_eq!(page["has_more"], json!(next_cursor.is_some()));
            cursor = next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(
            ids.len(),
            1005,
            "Actual REST traverses beyond its 1000-row cap"
        );

        checked(
            fixture
                .service
                .from("documents")
                .update(json!({ "deleted_at": Timestamp::now().to_string() }))
                .eq("id", &file)
                .execute()
                .await?,
            "Soft delete owner document",
        )?;
        assert_eq!(
            search(&owner.client, &format!("{prefix} ä"), None).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "Suspend owner profile",
        )?;
        assert_eq!(
            owner
                .client
                .rpc("unified_search", json!({ "p_query": prefix }))
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "Actual Auth/REST unified search: 1005-row cursor traversal, peer isolation, exact Unicode URLs, current removal and suspension passed."
        );
        Ok(())
    })
    .await
    .expect("api_unified_search failed");
}
