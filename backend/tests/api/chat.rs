//! Ported from `scripts/chat-api-check.mjs`.
//! Real Auth/HTTP checks for room membership, messages, company contact and access revocation.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use crate::qa;
use crate::qa::api::{
    SupabaseClient, TestActor, checked, eventually, subscribe_to_room, with_api_fixture,
};
use crate::qa::contracts::documented_rpc;
use crate::qa::db::q;
use crate::qa::util::QaError;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

fn sorted_dm_key(a: &str, b: &str) -> String {
    if a <= b {
        format!("{a}:{b}")
    } else {
        format!("{b}:{a}")
    }
}

async fn cleanup_rooms(service: &SupabaseClient, rooms: &[String]) -> Result<(), QaError> {
    if rooms.is_empty() {
        return Ok(());
    }
    let room_refs: Vec<&str> = rooms.iter().map(String::as_str).collect();
    let messages = checked(
        service
            .from("messages")
            .select("id")
            .in_list("room_id", &room_refs)
            .execute()
            .await?,
        "Read only scoped QA messages for cleanup",
    )?;
    let ids: Vec<String> = messages
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if !ids.is_empty() {
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        checked(
            service
                .from("notifications")
                .delete()
                .in_list("resource_id", &id_refs)
                .execute()
                .await?,
            "Remove only QA notifications",
        )?;
        checked(
            service
                .from("message_reactions")
                .delete()
                .in_list("message_id", &id_refs)
                .execute()
                .await?,
            "Remove only QA reactions",
        )?;
        checked(
            service
                .from("chat_message_revisions")
                .delete()
                .in_list("message_id", &id_refs)
                .execute()
                .await?,
            "Remove only QA revisions",
        )?;
        checked(
            service
                .from("messages")
                .delete()
                .in_list("id", &id_refs)
                .execute()
                .await?,
            "Remove only QA messages",
        )?;
    }
    checked(
        service
            .from("chat_members")
            .delete()
            .in_list("room_id", &room_refs)
            .execute()
            .await?,
        "Remove only QA memberships",
    )?;
    checked(
        service
            .from("chat_rooms")
            .delete()
            .in_list("id", &room_refs)
            .execute()
            .await?,
        "Remove only QA rooms",
    )?;
    checked(
        service
            .from("audit_events")
            .delete()
            .in_list("resource_id", &room_refs)
            .execute()
            .await?,
        "Remove only QA group audit",
    )?;
    Ok(())
}

/// Contact is reciprocal, whereas the full profile projection is company-to-lecturer only.
async fn check_contact(
    tenant: &TestActor,
    lecturer: &TestActor,
    allowed: bool,
    phase: &str,
) -> Result<(), QaError> {
    for (actor, peer) in [(tenant, lecturer), (lecturer, tenant)] {
        let contacts = documented_rpc(&actor.client, "chat_contacts", json!({}), 200, None).await?;
        let has_peer = contacts
            .as_array()
            .is_some_and(|arr| arr.iter().any(|c| c["id"].as_str() == Some(&peer.id)));
        assert_eq!(
            has_peer, allowed,
            "{phase}: contact from {} to {}",
            actor.id, peer.id
        );
        if !allowed {
            documented_rpc(
                &actor.client,
                "create_dm",
                json!({ "p_user_id": peer.id }),
                403,
                Some("42501"),
            )
            .await?;
        }
    }
    let profile = json!({ "p_user_id": lecturer.id });
    if allowed {
        let visible = documented_rpc(&tenant.client, "person_profile", profile, 200, None).await?;
        assert_eq!(visible["id"].as_str(), Some(lecturer.id.as_str()));
    } else {
        documented_rpc(
            &tenant.client,
            "person_profile",
            profile,
            403,
            Some("42501"),
        )
        .await?;
    }
    documented_rpc(
        &lecturer.client,
        "person_profile",
        json!({ "p_user_id": tenant.id }),
        403,
        Some("42501"),
    )
    .await?;
    Ok(())
}

/// Requires the existing room to be hidden and normal history/write requests to be denied.
async fn check_room_denied(actor: &TestActor, room: &str, phase: &str) -> Result<(), QaError> {
    let room_args = json!({ "p_room_id": room });
    let listing = documented_rpc(
        &actor.client,
        "chat_rooms_with_manual_unread",
        json!({}),
        200,
        None,
    )
    .await?;
    assert!(
        !listing
            .as_array()
            .is_some_and(|arr| arr.iter().any(|entry| entry["id"].as_str() == Some(room))),
        "{phase}: DM must be absent from the room list"
    );
    documented_rpc(
        &actor.client,
        "chat_room_members",
        room_args.clone(),
        403,
        Some("42501"),
    )
    .await?;
    let history = actor.client.rpc("chat_messages", room_args).await?;
    assert_eq!(
        (history.status, history.error_code()),
        (403, Some("42501")),
        "{phase}: read history"
    );
    let send = actor
        .client
        .rpc(
            "send_message",
            json!({
                "p_room_id": room,
                "p_body": "Fictional DM access check",
                "p_client_id": qa::util::random_uuid(),
            }),
        )
        .await?;
    assert_eq!(
        (send.status, send.error_code()),
        (403, Some("42501")),
        "{phase}: send message"
    );
    Ok(())
}

/// Checks the relationship boundary using the same signed-in actors before and after each committed change.
#[tokio::test]
async fn api_chat_company_lecturer_access() {
    if !qa::require_portal_test_mode("api_chat_company_lecturer_access") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let suffix = fixture.suffix.clone();
        let company = fixture.actor("company", "client").await?;
        let foreign = fixture.actor("foreign-company", "client").await?;
        let lecturer = fixture.actor("assigned-lecturer", "lecturer").await?;

        let org = qa::util::random_uuid();
        let foreign_org = qa::util::random_uuid();
        let template = qa::util::random_uuid();
        let run = qa::util::random_uuid();
        let job = qa::util::random_uuid();
        let claim = qa::util::random_uuid();
        let organisations = format!("{}, {}", q(&org), q(&foreign_org));

        {
            let fixture_ref = Arc::clone(&fixture);
            let orgs_sql = organisations.clone();
            let claim_c = claim.clone();
            let job_c = job.clone();
            let run_c = run.clone();
            let template_c = template.clone();
            let company_id = company.id.clone();
            let foreign_id = foreign.id.clone();
            let lecturer_id = lecturer.id.clone();
            fixture.defer(async move {
                // Include a fixture DM even if an expected denial unexpectedly created it.
                let k1 = sorted_dm_key(&company_id, &lecturer_id);
                let k2 = sorted_dm_key(&foreign_id, &lecturer_id);
                let keys = [k1.as_str(), k2.as_str()];
                let fixture_rooms = checked(
                    fixture_ref
                        .service
                        .from("chat_rooms")
                        .select("id")
                        .eq("kind", "dm")
                        .in_list("dm_key", &keys)
                        .execute()
                        .await?,
                    "Find only company/lecturer fixture DMs for cleanup",
                )?;
                let room_ids: Vec<String> = fixture_rooms
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|r| r["id"].as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                cleanup_rooms(&fixture_ref.service, &room_ids).await?;

                fixture_ref
                    .sql(&format!(
                        "
        begin;
        delete from public.job_claims where id = {};
        delete from public.jobs where id = {};
        delete from public.course_runs where id = {};
        delete from public.course_templates where id = {};
        delete from public.client_organisation_memberships where organisation_id in ({});
        delete from public.organisations where id in ({});
        commit;
    ",
                        q(&claim_c),
                        q(&job_c),
                        q(&run_c),
                        q(&template_c),
                        orgs_sql,
                        orgs_sql,
                    ))
                    .await?;
                Ok(())
            });
        }

        // Give both tenants Premium to test the assignment boundary, not an entitlement difference.
        let org_name = format!("Fictional Chat Company {suffix}");
        let foreign_org_name = format!("Fictional Other Company {suffix}");
        fixture
            .sql(&format!(
                "
        begin;
        insert into public.organisations(id, name) values
            ({}, {}),
            ({}, {});
        insert into public.client_organisation_memberships(user_id, organisation_id) values
            ({}, {}), ({}, {});
        insert into private.company_premium_settings(organisation_id, enabled) values
            ({}, true), ({}, true);
        insert into public.course_templates(id, title) values ({}, 'Fictional Chat Course');
        insert into public.course_runs(id, template_id, organisation_id) values ({}, {}, {});
        insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency,
                                rate_unit, total_amount, terms)
        values ({}, {}, 'Fictional Chat Assignment', 'Fictional Chat Company', 'online', 'filled',
                100, 'EUR', 'fixed_total', 100, 'Fictional terms');
        commit;
    ",
                q(&org),
                q(&org_name),
                q(&foreign_org),
                q(&foreign_org_name),
                q(&company.id),
                q(&org),
                q(&foreign.id),
                q(&foreign_org),
                q(&org),
                q(&foreign_org),
                q(&template),
                q(&run),
                q(&template),
                q(&org),
                q(&job),
                q(&run),
            ))
            .await?;

        check_contact(&company, &lecturer, false, "Before confirmed assignment").await?;
        fixture
            .sql(&format!(
                "
        insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, status, amount, currency,
                                      rate_unit, total_amount, terms, terms_version)
        values ({}, {}, {}, {}, 'confirmed',
                100, 'EUR', 'fixed_total', 100, 'Fictional terms', 1);
    ",
                q(&claim),
                q(&job),
                q(&lecturer.id),
                q(&qa::util::random_uuid()),
            ))
            .await?;
        check_contact(&company, &lecturer, true, "After confirmed assignment").await?;
        check_contact(&foreign, &lecturer, false, "Different Premium tenant").await?;

        let room_val = documented_rpc(
            &company.client,
            "create_dm",
            json!({ "p_user_id": lecturer.id }),
            200,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &lecturer.client,
                "create_dm",
                json!({ "p_user_id": company.id }),
                200,
                None,
            )
            .await?,
            room_val
        );
        let room = required_str(&room_val, "created company/lecturer DM")?.to_owned();
        let room_args = json!({ "p_room_id": room });

        for (sender, recipient) in [(&company, &lecturer), (&lecturer, &company)] {
            let listing = documented_rpc(
                &sender.client,
                "chat_rooms_with_manual_unread",
                json!({}),
                200,
                None,
            )
            .await?;
            assert!(
                listing
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|entry| {
                        entry["id"].as_str() == Some(&room) && entry["kind"].as_str() == Some("dm")
                    }))
            );
            let members = documented_rpc(
                &sender.client,
                "chat_room_members",
                room_args.clone(),
                200,
                None,
            )
            .await?;
            let member_set: BTreeSet<&str> = members
                .as_array()
                .map(|arr| arr.iter().filter_map(|m| m["user_id"].as_str()).collect())
                .unwrap_or_default();
            assert_eq!(
                member_set,
                BTreeSet::from([company.id.as_str(), lecturer.id.as_str()])
            );
            let body = format!("Fictional assignment DM from {}", sender.id);
            let message_val = checked(
                sender
                    .client
                    .rpc(
                        "send_message",
                        json!({
                            "p_room_id": room,
                            "p_body": body,
                            "p_client_id": qa::util::random_uuid(),
                        }),
                    )
                    .await?,
                "Send from an assigned DM member",
            )?;
            let message_id = required_str(&message_val, "DM message id")?;
            let history = checked(
                recipient
                    .client
                    .rpc("chat_messages", room_args.clone())
                    .await?,
                "Read from the other DM member",
            )?;
            let received = history
                .as_array()
                .and_then(|arr| {
                    arr.iter().find(|entry| {
                        entry["id"].as_str() == Some(message_id)
                            && entry["sender_id"].as_str() == Some(&sender.id)
                    })
                });
            assert_eq!(
                received.and_then(|entry| entry["body"].as_str()),
                Some(body.as_str())
            );
        }

        check_room_denied(&foreign, &room, "Different Premium tenant").await?;

        // Revoke only the company membership; leave the assignment and DM intact.
        let now_iso = jiff::Timestamp::now().to_string();
        checked(
            fixture
                .service
                .from("client_organisation_memberships")
                .update(json!({ "removed_at": now_iso }))
                .eq("organisation_id", &org)
                .eq("user_id", &company.id)
                .filter_null("removed_at")
                .select("user_id")
                .single()
                .execute()
                .await?,
            "Revoke the active fixture company membership",
        )?;

        check_contact(&company, &lecturer, false, "After company membership revocation").await?;
        check_room_denied(&company, &room, "Revoked company member").await?;
        check_room_denied(&lecturer, &room, "Lecturer after company membership revocation").await?;

        println!(
            "PASS: assignment-scoped company/lecturer contacts, profiles and DMs; tenant separation and immediate revocation of DM reads and writes."
        );
        Ok(())
    })
    .await
    .expect("api_chat_company_lecturer_access failed");
}

#[tokio::test]
async fn api_chat_rooms_and_realtime() {
    if !qa::require_portal_test_mode("api_chat_rooms_and_realtime") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let rooms = Arc::new(Mutex::new(Vec::<String>::new()));
        let general_room: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let user_ids = Arc::new(Mutex::new(Vec::<String>::new()));

        {
            let service = fixture.service.clone();
            let rooms = Arc::clone(&rooms);
            let general_room = Arc::clone(&general_room);
            let user_ids = Arc::clone(&user_ids);
            fixture.defer(async move {
                let gen_room = general_room.lock().expect("general_room mutex").take();
                let users = user_ids.lock().expect("user_ids mutex").clone();
                if let Some(gen_id) = gen_room
                    && !users.is_empty()
                {
                    let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("chat_members")
                            .delete()
                            .eq("room_id", &gen_id)
                            .in_list("user_id", &user_refs)
                            .execute()
                            .await?,
                        "Remove only this fixture's lecturer-room memberships",
                    )?;
                }
                let room_list = {
                    let mut guard = rooms.lock().expect("rooms mutex");
                    std::mem::take(&mut *guard)
                };
                cleanup_rooms(&service, &room_list).await?;
                Ok(())
            });
        }

        let a = fixture.actor("alpha", "lecturer").await?;
        let b = fixture.actor("beta", "lecturer").await?;
        let outsider = fixture.actor("outsider", "lecturer").await?;
        let admin = fixture.actor("admin", "admin").await?;
        let participant = fixture.actor("participant", "participant").await?;
        {
            let mut guard = user_ids.lock().expect("user_ids mutex");
            guard.extend([
                a.id.clone(),
                b.id.clone(),
                outsider.id.clone(),
                admin.id.clone(),
                participant.id.clone(),
            ]);
        }

        let contacts = documented_rpc(&a.client, "chat_contacts", json!({}), 200, None).await?;
        let contacts_arr = contacts
            .as_array()
            .ok_or_else(|| QaError::new("chat_contacts must return array"))?;
        assert!(contacts_arr.iter().any(|p| p["id"].as_str() == Some(&b.id)));
        assert!(
            !contacts_arr
                .iter()
                .any(|p| p["id"].as_str() == Some(&participant.id))
        );
        assert!(contacts_arr.iter().all(|p| {
            p.as_object().is_some_and(|obj| {
                obj.keys()
                    .all(|k| matches!(k.as_str(), "id" | "display_name" | "roles"))
            })
        }));

        let (dm_a, dm_b) = tokio::join!(
            documented_rpc(
                &a.client,
                "create_dm",
                json!({ "p_user_id": b.id }),
                200,
                None,
            ),
            documented_rpc(
                &b.client,
                "create_dm",
                json!({ "p_user_id": a.id }),
                200,
                None,
            ),
        );
        let dm_a = dm_a?;
        let dm_b = dm_b?;
        assert_eq!(dm_a, dm_b);
        let dm = required_str(&dm_a, "dm id")?.to_owned();
        rooms.lock().expect("rooms mutex").push(dm.clone());

        // The membership endpoint exposes only current room members and their minimal public labels.
        let members = checked(
            a.client
                .rpc("chat_room_members", json!({ "p_room_id": dm }))
                .await?,
            "Actual private DM members",
        )?;
        let members_arr = members
            .as_array()
            .ok_or_else(|| QaError::new("chat_room_members must return array"))?;
        let member_ids: BTreeSet<&str> = members_arr
            .iter()
            .filter_map(|m| m["user_id"].as_str())
            .collect();
        assert_eq!(member_ids, BTreeSet::from([a.id.as_str(), b.id.as_str()]));
        assert!(
            members_arr.iter().all(|m| {
                m.as_object().is_some_and(|obj| {
                    obj.keys()
                        .all(|k| matches!(k.as_str(), "user_id" | "display_name" | "joined_at"))
                })
            }),
            "Membership projection contains no private profile fields"
        );

        let key = qa::util::random_uuid();
        let member_rooms =
            documented_rpc(&a.client, "chat_rooms_with_manual_unread", json!({}), 200, None)
                .await?;
        let outsider_rooms = documented_rpc(
            &outsider.client,
            "chat_rooms_with_manual_unread",
            json!({}),
            200,
            None,
        )
        .await?;
        assert!(
            member_rooms
                .as_array()
                .is_some_and(|arr| arr.iter().any(|room| {
                    room["id"].as_str() == Some(&dm) && room["kind"].as_str() == Some("dm")
                }))
        );
        assert!(
            !outsider_rooms
                .as_array()
                .is_some_and(|arr| arr.iter().any(|room| room["id"].as_str() == Some(&dm)))
        );

        checked(
            a.client
                .rpc("set_chat_pin", json!({ "p_room_id": dm, "p_pinned": true }))
                .await?,
            "Pin the caller's room",
        )?;
        checked(
            a.client
                .rpc(
                    "set_chat_personal_archive",
                    json!({ "p_room_id": dm, "p_archived": true }),
                )
                .await?,
            "Archive the caller's room",
        )?;
        assert_eq!(
            documented_rpc(&a.client, "chat_pinned_rooms", json!({}), 200, None).await?,
            json!([dm])
        );
        assert_eq!(
            documented_rpc(&a.client, "chat_personal_archives", json!({}), 200, None).await?,
            json!([dm])
        );
        assert_eq!(
            documented_rpc(&b.client, "chat_pinned_rooms", json!({}), 200, None).await?,
            json!([])
        );
        assert_eq!(
            documented_rpc(&b.client, "chat_personal_archives", json!({}), 200, None).await?,
            json!([])
        );

        let message_val = checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": dm,
                        "p_body": "Actual private message",
                        "p_client_id": key,
                    }),
                )
                .await?,
            "Send actual private message",
        )?;
        let message = required_str(&message_val, "message id")?.to_owned();
        assert_eq!(
            checked(
                a.client
                    .rpc(
                        "send_message",
                        json!({
                            "p_room_id": dm,
                            "p_body": "Actual private message",
                            "p_client_id": key,
                        }),
                    )
                    .await?,
                "Retry actual message",
            )?,
            message_val
        );
        let durable = checked(
            fixture
                .service
                .from("messages")
                .select("id")
                .eq("room_id", &dm)
                .execute()
                .await?,
            "Check durable message row",
        )?;
        assert_eq!(durable.as_array().map_or(0, Vec::len), 1);

        assert_eq!(
            b.client
                .from("messages")
                .select("body")
                .eq("id", &message)
                .execute()
                .await?
                .error_code(),
            Some("42501"),
            "A current DM member reads content through history, not the invalidation source"
        );
        let dm_history = checked(
            b.client
                .rpc("chat_messages", json!({ "p_room_id": dm }))
                .await?,
            "Read authorized DM history",
        )?;
        assert_eq!(dm_history[0]["body"], "Actual private message");

        for actor in [&outsider, &admin] {
            let direct = checked(
                actor
                    .client
                    .from("messages")
                    .select("id")
                    .eq("room_id", &dm)
                    .execute()
                    .await?,
                "Private-message RLS",
            )?;
            assert_eq!(direct.as_array().map_or(0, Vec::len), 0);
            assert_eq!(
                actor
                    .client
                    .rpc("chat_room_members", json!({ "p_room_id": dm }))
                    .await?
                    .error_code(),
                Some("42501"),
                "Nonmember cannot enumerate private room members"
            );
            assert!(
                actor
                    .client
                    .rpc("chat_messages", json!({ "p_room_id": dm }))
                    .await?
                    .error
                    .is_some()
            );
            assert!(
                actor
                    .client
                    .rpc(
                        "send_message",
                        json!({
                            "p_room_id": dm,
                            "p_body": "Forged",
                            "p_client_id": qa::util::random_uuid(),
                        }),
                    )
                    .await?
                    .error
                    .is_some()
            );
        }

        assert_eq!(
            participant
                .client
                .from("messages")
                .select("id")
                .eq("room_id", &dm)
                .execute()
                .await?
                .error_code(),
            Some("42501"),
            "Retired participant access is denied at the operational portal boundary"
        );
        assert_eq!(
            participant
                .client
                .rpc("chat_room_members", json!({ "p_room_id": dm }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            participant
                .client
                .rpc("chat_messages", json!({ "p_room_id": dm }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            participant
                .client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": dm,
                        "p_body": "Forged",
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        documented_rpc(
            &participant.client,
            "ensure_general_chat",
            json!({}),
            403,
            Some("42501"),
        )
        .await?;
        let general_val =
            documented_rpc(&a.client, "ensure_general_chat", json!({}), 200, None).await?;
        let gen_id = required_str(&general_val, "general room id")?.to_owned();
        *general_room.lock().expect("general_room mutex") = Some(gen_id);
        assert_eq!(
            documented_rpc(&a.client, "ensure_general_chat", json!({}), 200, None).await?,
            general_val
        );

        assert!(
            a.client
                .from("chat_members")
                .insert(json!({ "room_id": dm, "user_id": outsider.id }))
                .execute()
                .await?
                .error
                .is_some()
        );

        documented_rpc(
            &b.client,
            "react_to_message",
            json!({ "p_message_id": message, "p_emoji": "👍" }),
            204,
            None,
        )
        .await?;
        let with_reaction = checked(
            a.client
                .rpc("chat_messages", json!({ "p_room_id": dm }))
                .await?,
            "Read real message with reaction",
        )?;
        assert_eq!(
            with_reaction[0]["reactions"],
            json!([{ "emoji": "👍", "count": 1, "mine": false }])
        );

        documented_rpc(
            &b.client,
            "mark_chat_read",
            json!({ "p_room_id": dm, "p_message_id": message }),
            204,
            None,
        )
        .await?;
        let unread_list = checked(
            b.client.rpc_empty("chat_rooms_list").await?,
            "Unread room list",
        )?;
        let unread_entry = unread_list
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"].as_str() == Some(&dm)))
            .ok_or_else(|| QaError::new("DM missing from chat_rooms_list"))?;
        assert_eq!(unread_entry["unread_count"], 0);

        checked(
            a.client
                .rpc(
                    "edit_message",
                    json!({
                        "p_message_id": message,
                        "p_body": "Private corrected text",
                    }),
                )
                .await?,
            "Edit actual message",
        )?;
        for actor in [&a, &admin] {
            let audit = actor
                .client
                .from("chat_message_revisions")
                .select("id")
                .eq("message_id", &message)
                .execute()
                .await?;
            assert_eq!(audit.status, 403);
            assert_eq!(audit.error_code(), Some("42501"));
            assert!(audit.data.is_none());
        }

        checked(
            a.client
                .rpc("delete_message", json!({ "p_message_id": message }))
                .await?,
            "Delete via tombstone while the DM is accessible",
        )?;
        let deleted = checked(
            b.client
                .rpc("chat_messages", json!({ "p_room_id": dm }))
                .await?,
            "Other participant can read the deleted tombstone",
        )?;
        assert_eq!(deleted[0]["body"], "");
        assert!(deleted[0]["deleted_at"].as_str().is_some_and(|s| !s.is_empty()));

        let group_val = documented_rpc(
            &a.client,
            "create_chat_group",
            json!({
                "p_title": "Fictional Realtime test group",
                "p_member_ids": [b.id],
            }),
            200,
            None,
        )
        .await?;
        let group = required_str(&group_val, "group id")?.to_owned();
        rooms.lock().expect("rooms mutex").push(group.clone());

        let group_members = checked(
            b.client
                .rpc("chat_room_members", json!({ "p_room_id": group }))
                .await?,
            "Actual group membership",
        )?;
        let group_member_ids: BTreeSet<&str> = group_members
            .as_array()
            .map(|arr| arr.iter().filter_map(|m| m["user_id"].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(
            group_member_ids,
            BTreeSet::from([a.id.as_str(), b.id.as_str()])
        );

        let group_settings = documented_rpc(
            &b.client,
            "chat_group_settings",
            json!({ "p_room_id": group }),
            200,
            None,
        )
        .await?;
        let version = group_settings["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("chat_group_settings missing integer version"))?;
        let settings = json!({
            "p_room_id": group,
            "p_title": "Fictional group with updated settings",
            "p_description": "Visible only to current members.",
            "p_expected_version": version,
        });
        documented_rpc(
            &b.client,
            "update_chat_group_settings",
            settings.clone(),
            403,
            Some("42501"),
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &a.client,
                "update_chat_group_settings",
                settings.clone(),
                200,
                None,
            )
            .await?,
            version + 1
        );
        documented_rpc(
            &a.client,
            "update_chat_group_settings",
            settings.clone(),
            500,
            Some("40001"),
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &b.client,
                "chat_group_settings",
                json!({ "p_room_id": group }),
                200,
                None,
            )
            .await?,
            json!({
                "title": settings["p_title"],
                "description": settings["p_description"],
                "version": version + 1,
            })
        );

        let owner_events = Arc::new(Mutex::new(Vec::<Value>::new()));
        let member_events = Arc::new(Mutex::new(Vec::<Value>::new()));
        let outsider_events = Arc::new(Mutex::new(Vec::<Value>::new()));

        let owner_sub = subscribe_to_room(
            &a.client,
            &group,
            "messages",
            &["INSERT", "UPDATE"],
            Arc::clone(&owner_events),
        )
        .await?;
        let member_sub = subscribe_to_room(
            &b.client,
            &group,
            "messages",
            &["INSERT", "UPDATE"],
            Arc::clone(&member_events),
        )
        .await?;
        let outsider_sub = subscribe_to_room(
            &outsider.client,
            &group,
            "messages",
            &["INSERT", "UPDATE"],
            Arc::clone(&outsider_events),
        )
        .await?;

        let visible_val = checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": group,
                        "p_body": "Visible before removal",
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Send Realtime fixture",
        )?;
        let visible = required_str(&visible_val, "visible message id")?.to_owned();
        eventually(
            || {
                let owner_ok = owner_events
                    .lock()
                    .expect("owner_events")
                    .iter()
                    .any(|m| m["id"].as_str() == Some(&visible));
                let member_ok = member_events
                    .lock()
                    .expect("member_events")
                    .iter()
                    .any(|m| m["id"].as_str() == Some(&visible));
                owner_ok && member_ok
            },
            "Both actual authorised subscribers receive the committed invalidation",
            None,
        )
        .await?;

        checked(
            a.client
                .rpc(
                    "edit_message",
                    json!({ "p_message_id": visible, "p_body": "Fictional edit via RPC" }),
                )
                .await?,
            "Edit Realtime fixture",
        )?;
        eventually(
            || {
                let owner_count = owner_events
                    .lock()
                    .expect("owner_events")
                    .iter()
                    .filter(|e| e["id"].as_str() == Some(&visible))
                    .count();
                let member_count = member_events
                    .lock()
                    .expect("member_events")
                    .iter()
                    .filter(|e| e["id"].as_str() == Some(&visible))
                    .count();
                owner_count == 2 && member_count == 2
            },
            "Both authorised subscribers receive the edit invalidation too",
            None,
        )
        .await?;

        {
            let owner_guard = owner_events.lock().expect("owner_events");
            let member_guard = member_events.lock().expect("member_events");
            for event in owner_guard.iter().chain(member_guard.iter()) {
                assert_eq!(
                    *event,
                    json!({ "id": visible, "room_id": group }),
                    "No message text or other fields on the wire"
                );
            }
        }
        assert_eq!(
            outsider_events.lock().expect("outsider_events").len(),
            0,
            "Nonmember receives no persisted private events"
        );

        checked(
            a.client
                .rpc(
                    "manage_chat_member",
                    json!({
                        "p_room_id": group,
                        "p_user_id": b.id,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Remove existing subscriber",
        )?;
        let hidden_val = checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": group,
                        "p_body": "Not visible after removal",
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Send after membership revocation",
        )?;
        let hidden = required_str(&hidden_val, "hidden message id")?.to_owned();
        eventually(
            || {
                owner_events
                    .lock()
                    .expect("owner_events")
                    .iter()
                    .any(|m| m["id"].as_str() == Some(&hidden))
            },
            "Owner Realtime remains healthy after removal",
            None,
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !member_events
                .lock()
                .expect("member_events")
                .iter()
                .any(|m| m["id"].as_str() == Some(&hidden)),
            "An already subscribed removed member receives no later message"
        );

        assert!(
            b.client
                .rpc("chat_messages", json!({ "p_room_id": group }))
                .await?
                .error
                .is_some()
        );
        // An existing signed-in session loses membership enumeration immediately after removal.
        assert_eq!(
            b.client
                .rpc("chat_room_members", json!({ "p_room_id": group }))
                .await?
                .error_code(),
            Some("42501"),
            "Already signed-in removed member cannot enumerate membership"
        );
        let remaining_members = checked(
            a.client
                .rpc("chat_room_members", json!({ "p_room_id": group }))
                .await?,
            "Removed member disappears from current projection",
        )?;
        let remaining_ids: Vec<&str> = remaining_members
            .as_array()
            .map(|arr| arr.iter().filter_map(|m| m["user_id"].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(remaining_ids, vec![a.id.as_str()]);

        assert!(
            b.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": group,
                        "p_body": "Removed member forged send",
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let revoked_direct = checked(
            b.client
                .from("messages")
                .select("id")
                .eq("room_id", &group)
                .execute()
                .await?,
            "Revoked direct REST read",
        )?;
        assert_eq!(revoked_direct.as_array().map_or(0, Vec::len), 0);

        checked(
            a.client
                .rpc(
                    "manage_chat_member",
                    json!({
                        "p_room_id": group,
                        "p_user_id": b.id,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Re-add fixture member",
        )?;
        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &b.id)
                .execute()
                .await?,
            "Suspend only temporary QA account",
        )?;
        let suspended_val = checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": group,
                        "p_body": "Not visible after suspension",
                        "p_client_id": qa::util::random_uuid(),
                    }),
                )
                .await?,
            "Send after suspension",
        )?;
        let suspended = required_str(&suspended_val, "suspended message id")?.to_owned();
        eventually(
            || {
                owner_events
                    .lock()
                    .expect("owner_events")
                    .iter()
                    .any(|m| m["id"].as_str() == Some(&suspended))
            },
            "Owner delivery remains healthy after suspension",
            None,
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !member_events
                .lock()
                .expect("member_events")
                .iter()
                .any(|m| m["id"].as_str() == Some(&suspended)),
            "A subscribed suspended account receives no later persisted event"
        );
        assert_eq!(
            b.client.rpc_empty("chat_rooms_list").await?.error_code(),
            Some("42501"),
            "Suspended accounts cannot enumerate operational chat rooms"
        );
        assert_eq!(
            b.client
                .rpc("chat_room_members", json!({ "p_room_id": group }))
                .await?
                .error_code(),
            Some("42501"),
            "Already signed-in suspended member cannot enumerate membership"
        );
        let delete_denied = a
            .client
            .rpc("delete_message", json!({ "p_message_id": message }))
            .await?;
        assert_eq!(
            (delete_denied.status, delete_denied.error_code()),
            (403, Some("42501"))
        );

        owner_sub.unsubscribe().await;
        member_sub.unsubscribe().await;
        outsider_sub.unsubscribe().await;

        println!(
            "PASS: actual Auth/REST and real WebSockets: race-safe private DMs, durable/idempotent messages, minimal directory, unread/reactions/edit/delete, admin/outsider/participant privacy, forged writes denied, active Realtime before removal, no later delivery after revocation or suspension."
        );
        Ok(())
    })
    .await
    .expect("api_chat_rooms_and_realtime failed");
}
