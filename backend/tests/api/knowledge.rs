//! Ported from `scripts/knowledge-api-check.mjs`.
//! Real Auth/HTTP checks for published knowledge revisions and separate forum discussions.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use crate::qa;
use crate::qa::api::{SupabaseClient, checked, with_api_fixture};
use crate::qa::contracts::documented_rpc;
use crate::qa::util::QaError;
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct KnowledgeCleanup {
    pages: Vec<String>,
    threads: Vec<String>,
    resources: Vec<String>,
    categories: Vec<String>,
    templates: Vec<String>,
}

/// Creates a minimal allowed editor tree containing literal fixture text rather than executable HTML.
fn doc(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }]
    })
}

fn rich_doc() -> Value {
    json!({
        "type": "doc",
        "content": [
            {
                "type": "heading",
                "attrs": { "level": 2 },
                "content": [{ "type": "text", "text": "Authored code" }]
            },
            {
                "type": "codeBlock",
                "attrs": { "language": "javascript" },
                "content": [
                    { "type": "text", "text": "console.log(\"<script>literal text</script>\");" }
                ]
            }
        ]
    })
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

async fn forum_subscription(
    client: &SupabaseClient,
    method: Method,
    thread_id: &str,
    subscribed: bool,
) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let body = serde_json::to_vec(&json!({
        "p_thread_id": thread_id,
        "p_subscribed": subscribed,
    }))?;
    let (status, resp_headers, bytes) = client
        .request_raw(
            method,
            "/functions/v1/portal-api/v1/subscribe_forum_thread",
            headers,
            Some(body),
        )
        .await?;
    Ok((status, resp_headers, bytes))
}

#[tokio::test]
async fn api_knowledge() {
    if !qa::require_portal_test_mode("api_knowledge") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let cleanup = Arc::new(Mutex::new(KnowledgeCleanup::default()));
        {
            let service = fixture.service.clone();
            let cleanup = Arc::clone(&cleanup);
            fixture.defer(async move {
                let state = {
                    let mut guard = cleanup.lock().expect("cleanup mutex");
                    std::mem::take(&mut *guard)
                };
                if !state.threads.is_empty() {
                    let thread_refs: Vec<&str> = state.threads.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("notifications")
                            .delete()
                            .in_list("resource_id", &thread_refs)
                            .execute()
                            .await?,
                        "Remove scoped QA notifications",
                    )?;
                    checked(
                        service
                            .from("forum_threads")
                            .delete()
                            .in_list("id", &thread_refs)
                            .execute()
                            .await?,
                        "Remove scoped QA threads/posts/reports",
                    )?;
                }
                if !state.pages.is_empty() {
                    let page_refs: Vec<&str> = state.pages.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("wiki_pages")
                            .delete()
                            .in_list("id", &page_refs)
                            .execute()
                            .await?,
                        "Remove scoped QA wiki revisions",
                    )?;
                }
                if !state.templates.is_empty() {
                    let tpl_refs: Vec<&str> = state.templates.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("course_templates")
                            .delete()
                            .in_list("id", &tpl_refs)
                            .execute()
                            .await?,
                        "Remove scoped QA templates after their wiki references",
                    )?;
                }
                if !state.categories.is_empty() {
                    let cat_refs: Vec<&str> = state.categories.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("knowledge_categories")
                            .delete()
                            .in_list("id", &cat_refs)
                            .execute()
                            .await?,
                        "Remove scoped QA categories after dependent content",
                    )?;
                }
                let mut audit_ids = Vec::with_capacity(
                    state.pages.len() + state.threads.len() + state.resources.len(),
                );
                audit_ids.extend(state.pages.iter().map(String::as_str));
                audit_ids.extend(state.threads.iter().map(String::as_str));
                audit_ids.extend(state.resources.iter().map(String::as_str));
                if !audit_ids.is_empty() {
                    checked(
                        service
                            .from("audit_events")
                            .delete()
                            .in_list("resource_id", &audit_ids)
                            .execute()
                            .await?,
                        "Remove scoped QA audit metadata",
                    )?;
                }
                Ok(())
            });
        }

        let suffix = fixture.suffix.clone();
        let rich = rich_doc();

        let a = fixture.actor("author", "lecturer").await?;
        let b = fixture.actor("reader", "senior_lecturer").await?;
        let manager = fixture.actor("manager", "admin").await?;
        let participant = fixture.actor("participant", "participant").await?;

        fixture.password_only(&manager.client).await?;

        // Capabilities reflect current database authorization, never an editable role hint.
        assert_eq!(
            checked(
                a.client.rpc_empty("knowledge_access").await?,
                "Actual staff author capabilities",
            )?,
            json!({
                "can_author": true,
                "can_publish_wiki": false,
                "can_moderate_forum": false,
            })
        );
        assert_eq!(
            participant
                .client
                .rpc_empty("knowledge_access")
                .await?
                .error_code(),
            Some("42501"),
            "Retired participant has no operational portal access"
        );
        assert_eq!(
            checked(
                manager.client.rpc_empty("knowledge_access").await?,
                "Password-only manager retains database-authorized capabilities",
            )?,
            json!({
                "can_author": true,
                "can_publish_wiki": true,
                "can_moderate_forum": true,
            })
        );

        let wiki_cats =
            documented_rpc(&a.client, "knowledge_categories", json!({ "p_kind": "wiki" }), 200, None)
                .await?;
        let wiki = required_str(&wiki_cats[0]["id"], "wiki category id")?.to_owned();
        let forum_cats =
            documented_rpc(&a.client, "knowledge_categories", json!({ "p_kind": "forum" }), 200, None)
                .await?;
        let forum = required_str(&forum_cats[0]["id"], "forum category id")?.to_owned();

        let mut base = json!({
            "p_title": format!("Knowledge test {suffix}"),
            "p_locale": "de",
            "p_category_id": wiki,
            "p_content": rich,
            "p_status": "draft",
            "p_expected_version": null,
        });
        let mut create_args = base.clone();
        create_args["p_id"] = Value::Null;
        let created = checked(
            a.client.rpc("save_wiki_page", create_args).await?,
            "Persist private wiki draft",
        )?;
        let page = required_str(&created["page_id"], "created.page_id")?.to_owned();
        cleanup.lock().expect("cleanup mutex").pages.push(page.clone());

        assert!(
            b.client
                .rpc("wiki_page", json!({ "p_id": page }))
                .await?
                .error
                .is_some()
        );
        let raw_drafts = checked(
            b.client
                .from("wiki_revisions")
                .select("id")
                .eq("page_id", &page)
                .execute()
                .await?,
            "Raw draft RLS",
        )?;
        assert_eq!(raw_drafts.as_array().map_or(0, Vec::len), 0);

        // Category creation and moderation use current database roles without password-only authentication.
        let category_payload = json!({
            "p_id": null,
            "p_kind": "wiki",
            "p_slug": format!("qa-{suffix}"),
            "p_label_de": "Fiktive API-Lehrpraxis",
            "p_label_en": "Fictional API teaching",
            "p_archived": false,
        });
        documented_rpc(
            &a.client,
            "save_knowledge_category",
            category_payload.clone(),
            403,
            Some("42501"),
        )
        .await?;
        let category_val = documented_rpc(
            &manager.client,
            "save_knowledge_category",
            category_payload.clone(),
            200,
            None,
        )
        .await?;
        let category = required_str(&category_val, "saved category id")?.to_owned();
        {
            let mut guard = cleanup.lock().expect("cleanup mutex");
            guard.categories.push(category.clone());
            guard.resources.push(category.clone());
        }
        documented_rpc(
            &manager.client,
            "save_knowledge_category",
            category_payload.clone(),
            409,
            Some("23505"),
        )
        .await?;

        let staff_cats = checked(
            b.client
                .rpc("knowledge_categories", json!({ "p_kind": "wiki" }))
                .await?,
            "Staff receives approved category",
        )?;
        let category_row = staff_cats
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&category)))
            .ok_or_else(|| QaError::new("Approved category missing for staff"))?;
        assert_eq!(category_row["label_de"], category_payload["p_label_de"]);
        assert_eq!(category_row["label_en"], category_payload["p_label_en"]);

        let mut archive_cat = category_payload.clone();
        archive_cat["p_id"] = json!(category);
        archive_cat["p_archived"] = json!(true);
        checked(
            manager
                .client
                .rpc("save_knowledge_category", archive_cat)
                .await?,
            "Password-only manager archives category",
        )?;

        let staff_cats_after_archive = checked(
            b.client
                .rpc("knowledge_categories", json!({ "p_kind": "wiki" }))
                .await?,
            "Archived category hidden from staff",
        )?;
        assert!(
            !staff_cats_after_archive
                .as_array()
                .is_some_and(|arr| arr.iter().any(|item| item["id"].as_str() == Some(&category)))
        );

        let manager_cats = checked(
            manager
                .client
                .rpc("knowledge_categories", json!({ "p_kind": "wiki" }))
                .await?,
            "Manager can recover archived category",
        )?;
        let archived_cat_row = manager_cats
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&category)))
            .ok_or_else(|| QaError::new("Archived category missing for manager"))?;
        assert_eq!(archived_cat_row["archived"], true);

        let mut restore_cat = category_payload.clone();
        restore_cat["p_id"] = json!(category);
        checked(
            manager
                .client
                .rpc("save_knowledge_category", restore_cat)
                .await?,
            "Password-only manager restores category",
        )?;
        base["p_category_id"] = json!(category);

        let template = qa::util::random_uuid();
        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({ "id": template, "title": "Fictional wiki reference" }))
                .execute()
                .await?,
            "Create scoped template fixture",
        )?;
        cleanup
            .lock()
            .expect("cleanup mutex")
            .templates
            .push(template.clone());

        let reference = json!({
            "p_page_id": page,
            "p_revision": 1,
            "p_template_id": template,
            "p_remove": false,
        });
        documented_rpc(
            &b.client,
            "manage_wiki_course_template",
            reference.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &manager.client,
            "manage_wiki_course_template",
            reference.clone(),
            204,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &manager.client,
                "wiki_course_templates",
                json!({ "p_page_id": page }),
                200,
                None,
            )
            .await?,
            json!([{
                "template_id": template,
                "title": "Fictional wiki reference",
                "archived": false,
            }])
        );

        let mut publish_args = base.clone();
        publish_args["p_id"] = json!(page);
        publish_args["p_status"] = json!("published");
        publish_args["p_expected_version"] = json!(1);
        let published = checked(
            manager.client.rpc("save_wiki_page", publish_args).await?,
            "Publish with password-only role authorization",
        )?;
        assert_eq!(published["published_version"], 2);

        documented_rpc(
            &manager.client,
            "manage_wiki_course_template",
            reference,
            500,
            Some("40001"),
        )
        .await?;

        let visible = checked(
            b.client.rpc("wiki_page", json!({ "p_id": page })).await?,
            "Read authoritative published page",
        )?;
        assert_eq!(visible["content"], rich);

        let mut draft_args = base.clone();
        draft_args["p_id"] = json!(page);
        draft_args["p_title"] = json!("Private correction");
        draft_args["p_content"] = doc("Not published yet");
        draft_args["p_expected_version"] = json!(2);
        let draft = checked(
            a.client.rpc("save_wiki_page", draft_args).await?,
            "Save correction without replacing live snapshot",
        )?;
        assert_eq!(draft["version"], 3);

        let reader = checked(
            b.client.rpc("wiki_page", json!({ "p_id": page })).await?,
            "Reader still receives published snapshot",
        )?;
        assert_eq!(reader["version"], 2);
        assert_eq!(reader["content"], rich);

        let history = checked(
            b.client
                .rpc("wiki_page_history", json!({ "p_id": page }))
                .await?,
            "Published-only revision history",
        )?;
        assert_eq!(history.as_array().map_or(0, Vec::len), 1);

        let mut stale_args = base.clone();
        stale_args["p_id"] = json!(page);
        stale_args["p_expected_version"] = json!(2);
        assert!(
            a.client
                .rpc("save_wiki_page", stale_args)
                .await?
                .error
                .is_some(),
            "Stale author revision is rejected"
        );

        // Search the actor's authorised revision: an unpublished correction must not leak through filters.
        let published_search = documented_rpc(
            &b.client,
            "wiki_pages_list",
            json!({
                "p_search": suffix,
                "p_locale": "de",
                "p_category_id": category,
            }),
            200,
            None,
        )
        .await?;
        let search_ids: Vec<&str> = published_search
            .as_array()
            .map(|arr| arr.iter().filter_map(|item| item["id"].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(search_ids, vec![page.as_str()]);
        assert_eq!(published_search[0]["version"], 2);
        assert_eq!(published_search[0]["has_draft"], false);

        assert_eq!(
            checked(
                b.client
                    .rpc(
                        "wiki_pages_list",
                        json!({
                            "p_search": suffix,
                            "p_locale": "en",
                            "p_category_id": category,
                        }),
                    )
                    .await?,
                "Language filter excludes German authored content",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                b.client
                    .rpc(
                        "wiki_pages_list",
                        json!({
                            "p_search": "Not published yet",
                            "p_category_id": category,
                        }),
                    )
                    .await?,
                "Search cannot leak unpublished correction",
            )?,
            json!([])
        );
        let author_search = checked(
            a.client
                .rpc(
                    "wiki_pages_list",
                    json!({
                        "p_search": "Not published yet",
                        "p_category_id": category,
                    }),
                )
                .await?,
            "Author can find own unpublished correction",
        )?;
        assert_eq!(author_search[0]["id"].as_str(), Some(page.as_str()));

        let mut unsafe_doc = doc("Unsafe link");
        unsafe_doc["content"][0]["content"][0]["marks"] =
            json!([{ "type": "link", "attrs": { "href": "javascript:alert(1)" } }]);
        let mut unsafe_args = base.clone();
        unsafe_args["p_id"] = Value::Null;
        unsafe_args["p_content"] = unsafe_doc;
        assert!(
            a.client
                .rpc("save_wiki_page", unsafe_args)
                .await?
                .error
                .is_some(),
            "Unsafe rich text is rejected at the actual API"
        );

        let thread_val = checked(
            a.client
                .rpc(
                    "create_forum_thread",
                    json!({
                        "p_category_id": forum,
                        "p_title": format!("Real API question {suffix}"),
                        "p_content": doc("How does the teaching exercise work?"),
                    }),
                )
                .await?,
            "Persist forum thread",
        )?;
        let thread = required_str(&thread_val, "created thread id")?.to_owned();
        cleanup
            .lock()
            .expect("cleanup mutex")
            .threads
            .push(thread.clone());

        let key = qa::util::random_uuid();
        let reply_val = checked(
            b.client
                .rpc(
                    "add_forum_post",
                    json!({
                        "p_thread_id": thread,
                        "p_content": rich,
                        "p_client_id": key,
                    }),
                )
                .await?,
            "Persist forum answer",
        )?;
        let reply = required_str(&reply_val, "created reply id")?.to_owned();
        cleanup
            .lock()
            .expect("cleanup mutex")
            .resources
            .push(reply.clone());

        assert_eq!(
            checked(
                b.client
                    .rpc(
                        "add_forum_post",
                        json!({
                            "p_thread_id": thread,
                            "p_content": rich,
                            "p_client_id": key,
                        }),
                    )
                    .await?,
                "Idempotent forum retry",
            )?,
            reply_val
        );

        // A committed reply notifies its subscribers once; retrying it cannot renew a read notice.
        let first_notice = checked(
            a.client
                .from("notifications")
                .select("id,created_at,read_at")
                .eq("kind", "forum_reply")
                .eq("resource_id", &thread)
                .single()
                .execute()
                .await?,
            "Committed reply creates exactly one subscriber notice",
        )?;
        let first_notice_id = required_str(&first_notice["id"], "first_notice.id")?.to_owned();

        let self_notices = checked(
            b.client
                .from("notifications")
                .select("id")
                .eq("kind", "forum_reply")
                .eq("resource_id", &thread)
                .execute()
                .await?,
            "Author receives no self notification",
        )?;
        assert_eq!(self_notices.as_array().map_or(0, Vec::len), 0);

        checked(
            a.client
                .rpc(
                    "mark_notifications",
                    json!({ "p_ids": [first_notice_id], "p_read": true }),
                )
                .await?,
            "Read actual forum reply notice",
        )?;
        let read_notice = checked(
            a.client
                .from("notifications")
                .select("id,created_at,read_at")
                .eq("id", &first_notice_id)
                .single()
                .execute()
                .await?,
            "Read persisted notice state",
        )?;
        assert!(read_notice["read_at"].as_str().is_some_and(|s| !s.is_empty()));

        assert_eq!(
            checked(
                b.client
                    .rpc(
                        "add_forum_post",
                        json!({
                            "p_thread_id": thread,
                            "p_content": rich,
                            "p_client_id": key,
                        }),
                    )
                    .await?,
                "Retry after subscriber read",
            )?,
            reply_val
        );
        assert_eq!(
            checked(
                a.client
                    .from("notifications")
                    .select("id,created_at,read_at")
                    .eq("id", &first_notice_id)
                    .single()
                    .execute()
                    .await?,
                "Idempotent retry cannot reannounce already read post",
            )?,
            read_notice
        );
        assert_eq!(
            b.client
                .rpc(
                    "add_forum_post",
                    json!({
                        "p_thread_id": thread,
                        "p_content": doc("Changed retry content"),
                        "p_client_id": key,
                    }),
                )
                .await?
                .error_code(),
            Some("22023"),
            "Changed idempotent content is explicitly rejected"
        );

        // Subscription aliases use the same personal scope and persistent notifications.
        let (wrong_status, wrong_headers, wrong_bytes) =
            forum_subscription(&b.client, Method::DELETE, &thread, true).await?;
        assert_eq!(wrong_status, 400);
        assert_eq!(
            wrong_headers
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        let wrong_json: Value = serde_json::from_slice(&wrong_bytes)?;
        assert_eq!(wrong_json["error"], "action_not_allowed");
        assert_eq!(wrong_json["status"], 400);
        assert!(
            wrong_json["detail"].as_str().is_some_and(|d| !d.is_empty()),
            "expected non-empty RFC 9457 detail in {wrong_json}"
        );
        assert!(
            wrong_json["type"]
                .as_str()
                .is_some_and(|t| t.starts_with("urn:luminovia:problem:")),
            "expected RFC 9457 problem type in {wrong_json}"
        );
        let (put_status, _, _) = forum_subscription(&b.client, Method::PUT, &thread, true).await?;
        assert_eq!(put_status, 204);

        checked(
            b.client
                .rpc(
                    "subscribe_forum_thread",
                    json!({ "p_thread_id": thread, "p_subscribed": true }),
                )
                .await?,
            "Retry subscription without duplicate row",
        )?;
        let own_subs = checked(
            b.client
                .from("forum_subscriptions")
                .select("user_id")
                .eq("thread_id", &thread)
                .execute()
                .await?,
            "Read only own subscription",
        )?;
        assert_eq!(own_subs.as_array().map_or(0, Vec::len), 1);

        let owner_subs = checked(
            a.client
                .from("forum_subscriptions")
                .select("user_id")
                .eq("thread_id", &thread)
                .execute()
                .await?,
            "Thread owner cannot enumerate other subscriptions",
        )?;
        assert!(
            owner_subs
                .as_array()
                .is_some_and(|arr| arr.iter().all(|item| item["user_id"].as_str() == Some(&a.id)))
        );

        let thread_proj = checked(
            b.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?,
            "Thread projection reflects subscription",
        )?;
        assert_eq!(thread_proj["subscribed"], true);

        checked(
            a.client
                .rpc(
                    "add_forum_post",
                    json!({
                        "p_thread_id": thread,
                        "p_content": doc("Actual subscription follow-up"),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Create subscribed follow-up",
        )?;
        let subscription_notice = checked(
            b.client
                .from("notifications")
                .select("id,created_at,read_at")
                .eq("kind", "forum_reply")
                .eq("resource_id", &thread)
                .single()
                .execute()
                .await?,
            "Subscribed reader receives one actual notice",
        )?;
        let sub_notice_id =
            required_str(&subscription_notice["id"], "subscription_notice.id")?.to_owned();
        let inbox = checked(
            b.client.rpc_empty("notification_inbox").await?,
            "Authorised forum notification projection",
        )?;
        let linked_notice = inbox["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(&sub_notice_id)))
            .ok_or_else(|| QaError::new("Linked forum notification missing from inbox"))?;
        assert_eq!(
            linked_notice["href"].as_str(),
            Some(format!("/forum?thread={thread}").as_str())
        );

        let (del_status, _, _) =
            forum_subscription(&b.client, Method::DELETE, &thread, false).await?;
        assert_eq!(del_status, 204);
        checked(
            b.client
                .rpc(
                    "mark_notifications",
                    json!({ "p_ids": [sub_notice_id], "p_read": true }),
                )
                .await?,
            "Mark previous subscribed notice read",
        )?;
        let unsubscribed_notice = checked(
            b.client
                .from("notifications")
                .select("id,created_at,read_at")
                .eq("id", &sub_notice_id)
                .single()
                .execute()
                .await?,
            "Read old notice after unsubscribe",
        )?;
        checked(
            a.client
                .rpc(
                    "add_forum_post",
                    json!({
                        "p_thread_id": thread,
                        "p_content": doc("Actual unsubscribed follow-up"),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Post after reader unsubscribes",
        )?;
        assert_eq!(
            checked(
                b.client
                    .from("notifications")
                    .select("id,created_at,read_at")
                    .eq("id", &sub_notice_id)
                    .single()
                    .execute()
                    .await?,
                "Unsubscribed reader receives no renewed notice",
            )?,
            unsubscribed_notice
        );
        let unsub_thread = checked(
            b.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?,
            "Thread projection reflects unsubscribe",
        )?;
        assert_eq!(unsub_thread["subscribed"], false);

        // The author alone can revise a post, with exact version checking and a private previous-content record.
        let corrected = doc(&format!("searchable-correction-{suffix}"));
        assert_eq!(
            a.client
                .rpc(
                    "edit_forum_post",
                    json!({
                        "p_post_id": reply,
                        "p_content": corrected,
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501"),
            "Thread owner cannot rewrite another author"
        );
        checked(
            b.client
                .rpc(
                    "edit_forum_post",
                    json!({
                        "p_post_id": reply,
                        "p_content": corrected,
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Edit actual authored reply with expected version",
        )?;
        assert_eq!(
            b.client
                .rpc(
                    "edit_forum_post",
                    json!({
                        "p_post_id": reply,
                        "p_content": doc("Stale edit"),
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("40001"),
            "Stale API edit cannot overwrite committed correction"
        );
        let posts = checked(
            a.client
                .rpc("forum_posts", json!({ "p_thread_id": thread }))
                .await?,
            "Read committed edited reply",
        )?;
        let edited = posts
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&reply)))
            .ok_or_else(|| QaError::new("Edited reply missing from forum_posts"))?;
        assert_eq!(edited["version"], 2);
        assert_eq!(edited["content"], corrected);
        assert!(edited["edited_at"].as_str().is_some_and(|s| !s.is_empty()));

        let revision = checked(
            b.client
                .from("forum_post_revisions")
                .select("version,previous_content")
                .eq("post_id", &reply)
                .single()
                .execute()
                .await?,
            "Author can inspect exact prior revision",
        )?;
        assert_eq!(revision["version"], 1);
        assert_eq!(revision["previous_content"], rich);
        assert_eq!(
            checked(
                a.client
                    .from("forum_post_revisions")
                    .select("id")
                    .eq("post_id", &reply)
                    .execute()
                    .await?,
                "Thread owner has no private revision bypass",
            )?,
            json!([])
        );

        let discussion_search = documented_rpc(
            &b.client,
            "forum_threads_list",
            json!({
                "p_search": format!("searchable-correction-{suffix}"),
                "p_category_id": forum,
            }),
            200,
            None,
        )
        .await?;
        let disc_ids: Vec<&str> = discussion_search
            .as_array()
            .map(|arr| arr.iter().filter_map(|item| item["id"].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(disc_ids, vec![thread.as_str()]);

        let historical_search = checked(
            b.client
                .rpc(
                    "forum_threads_list",
                    json!({
                        "p_search": "console.log",
                        "p_category_id": forum,
                    }),
                )
                .await?,
            "Historical reply body is absent from current search",
        )?;
        assert!(
            !historical_search
                .as_array()
                .is_some_and(|arr| arr.iter().any(|item| item["id"].as_str() == Some(&thread)))
        );

        documented_rpc(
            &a.client,
            "accept_forum_answer",
            json!({ "p_thread_id": thread, "p_post_id": reply }),
            204,
            None,
        )
        .await?;
        let accepted_thread = checked(
            b.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?,
            "Read accepted answer",
        )?;
        assert_eq!(accepted_thread["accepted_post_id"].as_str(), Some(reply.as_str()));

        let change = json!({
            "p_thread_id": thread,
            "p_title": "Fictional reviewed discussion",
            "p_category_id": forum,
            "p_expected_version": 1,
        });
        documented_rpc(
            &b.client,
            "edit_forum_thread_metadata",
            change.clone(),
            403,
            Some("42501"),
        )
        .await?;
        assert_eq!(
            documented_rpc(&a.client, "edit_forum_thread_metadata", change.clone(), 200, None)
                .await?,
            2
        );
        documented_rpc(
            &a.client,
            "edit_forum_thread_metadata",
            change,
            500,
            Some("40001"),
        )
        .await?;

        let flags = json!({
            "p_thread_id": thread,
            "p_locked": true,
            "p_pinned": true,
        });
        documented_rpc(
            &a.client,
            "moderate_forum_thread",
            flags.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(&manager.client, "moderate_forum_thread", flags, 204, None).await?;
        assert!(
            b.client
                .rpc(
                    "add_forum_post",
                    json!({
                        "p_thread_id": thread,
                        "p_content": doc("Cannot bypass lock"),
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );
        checked(
            manager
                .client
                .rpc(
                    "moderate_forum_thread",
                    json!({ "p_thread_id": thread, "p_locked": false }),
                )
                .await?,
            "Unlock actual discussion",
        )?;

        let report_args = json!({
            "p_post_id": reply,
            "p_reason": "Fictional review request for QA",
        });
        let report_val =
            documented_rpc(&a.client, "report_forum_post", report_args.clone(), 200, None).await?;
        assert_eq!(
            documented_rpc(&a.client, "report_forum_post", report_args, 200, None).await?,
            report_val
        );
        let report = required_str(&report_val, "report id")?.to_owned();
        cleanup
            .lock()
            .expect("cleanup mutex")
            .resources
            .push(report.clone());

        let b_reports = documented_rpc(&b.client, "forum_reports", json!({}), 200, None).await?;
        assert_eq!(
            b_reports
                .as_array()
                .map(|arr| arr.iter().filter(|r| r["id"].as_str() == Some(&report)).count())
                .unwrap_or(0),
            0
        );

        let resolution = json!({ "p_report_id": report, "p_resolved": true });
        documented_rpc(
            &a.client,
            "resolve_forum_report",
            resolution.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(&manager.client, "resolve_forum_report", resolution, 204, None).await?;
        let a_reports = documented_rpc(&a.client, "forum_reports", json!({}), 200, None).await?;
        let resolved_status = a_reports
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"].as_str() == Some(&report)))
            .and_then(|r| r["status"].as_str());
        assert_eq!(resolved_status, Some("resolved"));

        // Archiving revokes both current reads and old notification links; explicit recovery restores access.
        checked(
            manager
                .client
                .rpc(
                    "moderate_forum_thread",
                    json!({ "p_thread_id": thread, "p_archived": true }),
                )
                .await?,
            "Archive actual discussion",
        )?;
        assert_eq!(
            b.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?
                .error_code(),
            Some("42501"),
            "Archived discussion is no longer readable by peer"
        );
        let archived_inbox = checked(
            b.client.rpc_empty("notification_inbox").await?,
            "Archived discussion revalidates stored notification",
        )?;
        let archived_notice = archived_inbox["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(&sub_notice_id)))
            .ok_or_else(|| QaError::new("Archived notice missing from inbox"))?;
        assert_eq!(archived_notice["href"], Value::Null);
        assert_eq!(archived_notice["title"], "");
        assert_eq!(
            b.client
                .rpc(
                    "subscribe_forum_thread",
                    json!({ "p_thread_id": thread, "p_subscribed": true }),
                )
                .await?
                .error_code(),
            Some("42501"),
            "Archived discussion cannot be subscribed through stale ID"
        );

        checked(
            manager
                .client
                .rpc(
                    "moderate_forum_thread",
                    json!({ "p_thread_id": thread, "p_archived": false }),
                )
                .await?,
            "Recover archived discussion",
        )?;
        let restored = checked(
            b.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?,
            "Restored discussion is readable",
        )?;
        assert_eq!(restored["archived"], false);

        documented_rpc(
            &a.client,
            "delete_forum_post",
            json!({ "p_post_id": reply }),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &b.client,
            "delete_forum_post",
            json!({ "p_post_id": reply }),
            204,
            None,
        )
        .await?;
        let after_delete = checked(
            a.client
                .rpc("forum_thread", json!({ "p_id": thread }))
                .await?,
            "Deleted answer clears accepted pointer",
        )?;
        assert_eq!(after_delete["accepted_post_id"], Value::Null);

        for rpc in ["wiki_pages_list", "forum_threads_list"] {
            assert_eq!(
                participant.client.rpc_empty(rpc).await?.error_code(),
                Some("42501"),
                "Retired participant cannot call {rpc}"
            );
        }
        assert!(
            participant
                .client
                .rpc("forum_posts", json!({ "p_thread_id": thread }))
                .await?
                .error
                .is_some()
        );
        assert!(
            b.client
                .from("forum_threads")
                .update(json!({ "pinned": true }))
                .eq("id", &thread)
                .execute()
                .await?
                .error
                .is_some(),
            "Raw table bypass is denied"
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &b.id)
                .execute()
                .await?,
            "Suspend temporary QA reader",
        )?;
        assert!(
            b.client
                .rpc("wiki_page", json!({ "p_id": page }))
                .await?
                .error
                .is_some()
        );
        assert_eq!(
            b.client
                .rpc_empty("forum_threads_list")
                .await?
                .error_code(),
            Some("42501"),
            "Suspended token loses forum access"
        );
        assert_eq!(
            b.client
                .rpc_empty("knowledge_access")
                .await?
                .error_code(),
            Some("42501"),
            "Suspension removes existing-session knowledge access"
        );

        println!(
            "PASS: actual password-only Auth/REST: private drafts, bilingual category archive/recovery, combined permission-aware wiki filters, published code preservation, independent unpublished corrections/history RLS, version conflicts and unsafe-content rejection, durable/idempotent forum replies and notices, subscription/unsubscription and current links, own versioned edits/restricted revisions/current-body search, accepted answers, role-scoped pin/lock/report moderation and archive recovery, tombstones, participant and suspended-token denial."
        );
        Ok(())
    })
    .await
    .expect("api_knowledge failed");
}
