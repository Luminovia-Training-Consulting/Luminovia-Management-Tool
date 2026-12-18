//! Ported from `scripts/announcements-api-check.mjs`.
//! Real Auth/password-only authentication/REST publication, revision ACK, quiet attention and old-token isolation.

use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::contracts::documented_rpc;
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::sync::Arc;

fn quoted_csv<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    ids.into_iter().map(q).collect::<Vec<_>>().join(",")
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

fn maybe_single(resp: ApiResponse<Value>, label: &str) -> Result<Option<Value>, QaError> {
    let data = checked(resp, label)?;
    let arr = data
        .as_array()
        .ok_or_else(|| QaError::new(format!("{label}: expected array, got {data}")))?;
    match arr.len() {
        0 => Ok(None),
        1 => Ok(Some(arr[0].clone())),
        n => Err(QaError::new(format!(
            "{label}: expected at most 1 row, got {n}"
        ))),
    }
}

fn build_payload(suffix: &str, extra: Option<Value>) -> Result<Value, QaError> {
    let now = now_ms();
    let mut base = json!({
        "title_de": format!("Fiktiver API-Hinweis {suffix}"),
        "title_en": format!("Fictional API notice {suffix}"),
        "body_de": "Fiktiver Inhalt <script> als Text.",
        "body_en": "Fictional <script> content as text.",
        "important": true,
        "audience_roles": ["lecturer"],
        "starts_at": format_utc_millis(now - 60_000)?,
        "ends_at": format_utc_millis(now + 7 * 86_400_000)?,
        "time_zone": "Europe/Berlin",
    });
    if let (Some(base_obj), Some(Value::Object(extra_obj))) = (base.as_object_mut(), extra) {
        for (k, v) in extra_obj {
            base_obj.insert(k, v);
        }
    }
    Ok(base)
}

fn manage_args(id: Option<&str>, action: &str, version: i64, body: Value, key: String) -> Value {
    json!({
        "p_id": id,
        "p_action": action,
        "p_expected_version": version,
        "p_payload": body,
        "p_request_id": key,
    })
}

async fn manage(who: &TestActor, request: Value) -> Result<Value, QaError> {
    checked(
        who.client.rpc("manage_announcement", request).await?,
        "Actual versioned management operation",
    )
}

async fn list_announcements(who: &TestActor, extra: Option<Value>) -> Result<Value, QaError> {
    let mut params = json!({ "p_limit": 20 });
    if let (Some(obj), Some(Value::Object(extra_obj))) = (params.as_object_mut(), extra) {
        for (k, v) in extra_obj {
            obj.insert(k, v);
        }
    }
    checked(
        who.client.rpc("announcements", params).await?,
        "Actual authorized publication page",
    )
}

async fn inbox(who: &TestActor) -> Result<Value, QaError> {
    checked(
        who.client
            .rpc("notification_inbox", json!({ "p_limit": 100 }))
            .await?,
        "Actual current-authorized inbox",
    )
}

async fn notice(who: &TestActor, revision: &str) -> Result<Option<Value>, QaError> {
    maybe_single(
        who.client
            .from("notifications")
            .select("*")
            .eq("kind", "portal_announcement")
            .eq("resource_id", revision)
            .execute()
            .await?,
        "Own exact revision notice",
    )
}

fn clock_hhmm(value: i64) -> String {
    format!("{:02}:{:02}", value / 60, value % 60)
}

#[tokio::test]
async fn api_announcements() {
    if !require_portal_test_mode("api_announcements") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("announcement-admin", "admin").await?;
        let manager = fixture.actor("announcement-management", "management").await?;
        let teacher = fixture.actor("announcement-lecturer", "lecturer").await?;
        let client = fixture.actor("announcement-client", "client").await?;
        let users = vec![
            admin.id.clone(),
            manager.id.clone(),
            teacher.id.clone(),
            client.id.clone(),
        ];

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            fixture.defer(async move {
                let owned = quoted_csv(cleanup_users.iter().map(String::as_str));
                cleanup_fixture
                    .sql(&format!(
                        "begin;delete from public.notifications where kind='portal_announcement' and resource_id in(select r.id from private.announcement_revisions r join private.portal_announcements a on a.id=r.announcement_id where a.created_by in({owned}));update private.portal_announcements set draft_revision_id=null,published_revision_id=null where created_by in({owned});delete from private.portal_announcements where created_by in({owned});delete from private.announcement_requests where actor_id in({owned});commit;"
                    ))
                    .await?;
                Ok(())
            });
        }

        let mut checks = 0_u32;
        let mut pass = |name: &str| {
            checks += 1;
            println!("PASS {name}");
        };

        fixture.password_only(&admin.client).await?;
        fixture.password_only(&manager.client).await?;

        let mut draft = manage(
            &admin,
            manage_args(
                None,
                "save",
                0,
                build_payload(&fixture.suffix, None)?,
                random_uuid(),
            ),
        )
        .await?;
        let draft_id = required_str(&draft["id"], "draft.id")?.to_owned();
        let draft_rev_id = required_str(&draft["draft"]["id"], "draft.draft.id")?.to_owned();
        assert_eq!(
            list_announcements(&teacher, None).await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        assert_eq!(
            teacher
                .client
                .rpc("admin_announcement", json!({ "p_id": draft_id }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            teacher
                .client
                .rpc("announcement", json!({ "p_revision_id": draft_rev_id }))
                .await?
                .error_code(),
            Some("42501")
        );

        let management = manage(
            &manager,
            manage_args(
                None,
                "save",
                0,
                build_payload(&fixture.suffix, Some(json!({ "important": false })))?,
                random_uuid(),
            ),
        )
        .await?;
        assert!(
            management["draft"]["id"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        pass("actual password/password-only authentication roles gate management and draft IDs remain unavailable to ordinary accounts");

        let draft_version = draft["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("draft.version must be integer"))?;
        let publish = manage_args(
            Some(&draft_id),
            "publish",
            draft_version,
            json!({}),
            random_uuid(),
        );
        let published = manage(&admin, publish.clone()).await?;
        assert_eq!(manage(&admin, publish).await?, published);
        let published_rev_id =
            required_str(&published["published"]["id"], "published.published.id")?.to_owned();
        assert_eq!(
            list_announcements(&teacher, None).await?["items"][0]["id"],
            published["published"]["id"]
        );
        assert_eq!(
            list_announcements(&client, None).await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );

        let first = notice(&teacher, &published_rev_id)
            .await?
            .ok_or_else(|| QaError::new("first notice must exist"))?;
        let first_id = required_str(&first["id"], "first.id")?.to_owned();
        let inbox_page = inbox(&teacher).await?;
        let first_item = inbox_page["items"]
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&first_id)))
            .ok_or_else(|| QaError::new("first notice missing from inbox"))?;
        assert_eq!(
            first_item["href"],
            format!("/announcements?revision={published_rev_id}")
        );
        assert_eq!(notice(&client, &published_rev_id).await?, None);

        let original = checked(
            teacher
                .client
                .rpc("announcement", json!({ "p_revision_id": published_rev_id }))
                .await?,
            "Exact public revision",
        )?["body_de"]
            .clone();

        let published_version = published["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("published.version must be integer"))?;
        draft = manage(
            &admin,
            manage_args(
                Some(&draft_id),
                "save",
                published_version,
                build_payload(
                    &fixture.suffix,
                    Some(json!({
                        "body_de": "Fiktiver neuer vertraulicher Entwurf",
                        "title_de": format!("Fiktiver API-Hinweis v2 {}", fixture.suffix),
                    })),
                )?,
                random_uuid(),
            ),
        )
        .await?;
        let after_draft_list = list_announcements(&teacher, None).await?;
        assert_eq!(after_draft_list["items"][0]["body_de"], original);
        assert!(!after_draft_list.to_string().contains("vertraulicher"));
        pass("important publish retries create one exact revision notice and a newer draft cannot overwrite the public snapshot");

        let acknowledgement = json!({ "p_revision_id": published_rev_id });
        let ack = documented_rpc(
            &teacher.client,
            "acknowledge_announcement",
            acknowledgement.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &teacher.client,
                "acknowledge_announcement",
                acknowledgement.clone(),
                200,
                None,
            )
            .await?,
            ack
        );
        documented_rpc(
            &client.client,
            "acknowledge_announcement",
            acknowledgement,
            403,
            Some("42501"),
        )
        .await?;
        assert_eq!(
            list_announcements(&teacher, Some(json!({ "p_unacknowledged": true })))
                .await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        let acked_notice = notice(&teacher, &published_rev_id)
            .await?
            .ok_or_else(|| QaError::new("acked notice must exist"))?;
        assert!(!acked_notice["read_at"].is_null());

        // Read the actual PostgreSQL minute; keep the real window wide enough for
        // publication and REST assertions to cross a minute boundary safely.
        let minute: i64 = fixture
            .sql("select extract(hour from now() at time zone 'UTC')::integer*60+extract(minute from now() at time zone 'UTC')::integer")
            .await?
            .trim()
            .parse()
            .map_err(|e| QaError::new(format!("Invalid minute from DB: {e}")))?;
        checked(
            teacher
                .client
                .rpc(
                    "save_attention_preferences",
                    json!({
                        "p_payload": {
                            "enabled": true,
                            "start_time": clock_hhmm((minute + 1410) % 1440),
                            "end_time": clock_hhmm((minute + 30) % 1440),
                            "time_zone": "UTC",
                        },
                        "p_expected_version": 0,
                    }),
                )
                .await?,
            "Enable actual current quiet window",
        )?;

        let draft_v2_version = draft["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("draft v2 version must be integer"))?;
        let v2 = manage(
            &admin,
            manage_args(
                Some(&draft_id),
                "publish",
                draft_v2_version,
                json!({}),
                random_uuid(),
            ),
        )
        .await?;
        let v2_id = required_str(&v2["id"], "v2.id")?.to_owned();
        let v2_rev_id = required_str(&v2["published"]["id"], "v2.published.id")?.to_owned();
        assert_eq!(
            list_announcements(&teacher, Some(json!({ "p_unacknowledged": true })))
                .await?["items"][0]["id"],
            v2["published"]["id"]
        );

        let mut current_inbox = inbox(&teacher).await?;
        assert_eq!(current_inbox["quiet_active"], true);
        assert_eq!(current_inbox["attention_count"], 1);
        let old = current_inbox["items"]
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&first_id)))
            .ok_or_else(|| QaError::new("old notice missing from inbox"))?;
        assert_eq!(old["href"], Value::Null);
        assert_eq!(old["title"], "");
        assert_eq!(
            teacher
                .client
                .rpc(
                    "acknowledge_announcement",
                    json!({ "p_revision_id": published_rev_id }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        pass("actual per-revision ACK hides only v1, v2 resurfaces and important current notices bypass quiet suppression without stale critical counts");

        let second_notice = notice(&teacher, &v2_rev_id).await?;
        let v2_version = v2["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("v2.version must be integer"))?;
        let archived = manage(
            &admin,
            manage_args(Some(&v2_id), "archive", v2_version, json!({}), random_uuid()),
        )
        .await?;
        assert_eq!(
            list_announcements(&teacher, None).await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        current_inbox = inbox(&teacher).await?;
        assert_eq!(current_inbox["attention_count"], 0);

        let archived_version = archived["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("archived.version must be integer"))?;
        let recovered = manage(
            &admin,
            manage_args(
                Some(&v2_id),
                "recover",
                archived_version,
                json!({}),
                random_uuid(),
            ),
        )
        .await?;
        assert_eq!(recovered["published"]["id"], v2["published"]["id"]);
        let recovered_rev_id = required_str(&recovered["published"]["id"], "recovered rev id")?;
        assert_eq!(notice(&teacher, recovered_rev_id).await?, second_notice);

        let company = random_uuid();
        fixture
            .sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional announcement company')",
                q(&company)
            ))
            .await?;
        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_company = company.clone();
            fixture.defer(async move {
                cleanup_fixture
                    .sql(&format!(
                        "delete from public.client_organisation_memberships where organisation_id={c};delete from public.organisations where id={c}",
                        c = q(&cleanup_company)
                    ))
                    .await?;
                Ok(())
            });
        }

        checked(
            admin
                .client
                .rpc(
                    "set_account_roles_with_organisation",
                    json!({
                        "p_user_id": teacher.id,
                        "p_roles": ["client"],
                        "p_organisation_id": company,
                    }),
                )
                .await?,
            "Revoke actual lecturer audience role",
        )?;
        assert_eq!(
            list_announcements(&teacher, None).await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        assert_eq!(
            teacher
                .client
                .rpc("announcement", json!({ "p_revision_id": v2_rev_id }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            teacher
                .client
                .rpc(
                    "acknowledge_announcement",
                    json!({ "p_revision_id": v2_rev_id }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        current_inbox = inbox(&teacher).await?;
        assert_eq!(current_inbox["attention_count"], 0);

        checked(
            teacher
                .client
                .request_json(
                    reqwest::Method::PUT,
                    "/auth/v1/user",
                    None,
                    None,
                    Some(json!({ "data": { "roles": ["admin"], "role": "admin" } })),
                )
                .await?,
            "Editable metadata cannot grant announcement authority",
        )?;
        assert_eq!(
            teacher
                .client
                .rpc(
                    "manage_announcement",
                    manage_args(
                        None,
                        "save",
                        0,
                        build_payload(&fixture.suffix, None)?,
                        random_uuid(),
                    ),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            list_announcements(&teacher, None).await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        pass("archive/recover retains publication identity; current database roles and forged metadata cannot bypass old-token audience/ACK guards");

        checked(
            admin
                .client
                .rpc(
                    "set_account_roles",
                    json!({
                        "p_user_id": teacher.id,
                        "p_roles": ["lecturer"],
                    }),
                )
                .await?,
            "Restore own fixture audience for paging",
        )?;
        let mut info = manage(
            &admin,
            manage_args(
                None,
                "save",
                0,
                build_payload(
                    &fixture.suffix,
                    Some(json!({
                        "important": false,
                        "title_de": format!("Fiktiver API-Hinweis Info {}", fixture.suffix),
                    })),
                )?,
                random_uuid(),
            ),
        )
        .await?;
        let info_id = required_str(&info["id"], "info.id")?.to_owned();
        let info_version = info["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("info.version must be integer"))?;
        info = manage(
            &admin,
            manage_args(Some(&info_id), "publish", info_version, json!({}), random_uuid()),
        )
        .await?;
        let info_rev_id = required_str(&info["published"]["id"], "info.published.id")?;
        assert_eq!(notice(&teacher, info_rev_id).await?, None);

        let page = checked(
            admin
                .client
                .rpc(
                    "admin_announcements",
                    json!({ "p_search": fixture.suffix, "p_limit": 1 }),
                )
                .await?,
            "Actual bounded administration search",
        )?;
        let page_items = page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("page.items must be array"))?;
        assert_eq!(page_items.len(), 1);
        assert_eq!(page["has_more"], true);

        let next = checked(
            admin
                .client
                .rpc(
                    "admin_announcements",
                    json!({
                        "p_search": fixture.suffix,
                        "p_limit": 1,
                        "p_before_at": page["next_cursor"]["at"],
                        "p_before_id": page["next_cursor"]["id"],
                    }),
                )
                .await?,
            "Actual next tuple page",
        )?;
        let next_items = next["items"]
            .as_array()
            .ok_or_else(|| QaError::new("next.items must be array"))?;
        assert_eq!(next_items.len(), 1);
        assert_ne!(next_items[0]["id"], page_items[0]["id"]);
        assert!(
            page_items
                .iter()
                .all(|item| !item.as_object().is_some_and(|m| m.contains_key("body_de")))
        );

        let future = manage(
            &admin,
            manage_args(
                None,
                "save",
                0,
                build_payload(
                    &fixture.suffix,
                    Some(json!({
                        "important": false,
                        "starts_at": format_utc_millis(now_ms() + 86_400_000)?,
                    })),
                )?,
                random_uuid(),
            ),
        )
        .await?;
        let future_id = required_str(&future["id"], "future.id")?.to_owned();
        let future_version = future["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("future.version must be integer"))?;
        assert_eq!(
            admin
                .client
                .rpc(
                    "manage_announcement",
                    manage_args(
                        Some(&future_id),
                        "publish",
                        future_version,
                        json!({}),
                        random_uuid(),
                    ),
                )
                .await?
                .error_code(),
            Some("22023")
        );
        assert!(
            teacher
                .client
                .schema("private")
                .from("announcement_revisions")
                .select("*")
                .execute()
                .await?
                .error
                .is_some()
        );
        pass("information notices stay inbox-free; real administrative cursors are bounded and future starts remain explicitly manual");
        println!("{checks} actual Auth/password-only authentication/REST announcement groups passed.");
        Ok(())
    })
    .await
    .expect("api_announcements failed");
}
