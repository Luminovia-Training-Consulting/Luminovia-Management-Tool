//! Ported from `scripts/web-push-db-tests.mjs`.
//! Verifies email and push preparation on fictional accounts without external delivery.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::SigningKey;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn key() -> Result<String, QaError> {
    let signing = loop {
        let mut raw = [0_u8; 32];
        getrandom::fill(&mut raw).map_err(|e| QaError::new(format!("random key: {e}")))?;
        if let Ok(k) = SigningKey::from_slice(&raw) {
            break k;
        }
    };
    let point = signing.verifying_key().to_sec1_point(false);
    Ok(URL_SAFE_NO_PAD.encode(point.as_bytes()))
}

fn random_auth() -> Result<String, QaError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| QaError::new(format!("random auth: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

async fn service(db: &TestDatabase, name: &str, args: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{name}({args})),'null'::jsonb);commit;",
    ))
    .await
}

async fn own(db: &TestDatabase, id: &str, name: &str, args: &str) -> Result<Value, QaError> {
    let result = db
        .actor_json(
            id,
            &format!("select coalesce(to_jsonb(public.{name}({args})),'null'::jsonb)"),
        )
        .await?;
    assert_lms_response(name, &result)?;
    Ok(result)
}

async fn register(db: &TestDatabase, id: &str, sub: &Value) -> Result<Value, QaError> {
    own(
        db,
        id,
        "register_push_device",
        &format!(
            "{}::jsonb,{},'Fictional device'",
            q(&sub.to_string()),
            q(&random_uuid())
        ),
    )
    .await
}

async fn queue_push(db: &TestDatabase, owner: &str) -> Result<Value, QaError> {
    db.sql(&format!(
        "insert into public.notifications(user_id,kind,resource_id)\n            values({},'claim_confirmed',{})",
        q(owner),
        q(&random_uuid()),
    ))
    .await?;
    let leased = service(db, "lease_notification_push", "1").await?;
    let arr = leased
        .as_array()
        .ok_or_else(|| QaError::new("expected array from lease_notification_push"))?;
    assert_eq!(arr.len(), 1);
    Ok(arr[0].clone())
}

async fn prepare_push(db: &TestDatabase, row: &Value) -> Result<Value, QaError> {
    let row_id = row["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing row.id"))?;
    let token = row["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("missing row.lease_token"))?;
    service(
        db,
        "prepare_notification_push",
        &format!("{},{}", q(row_id), q(token)),
    )
    .await
}

async fn prepare_channel(db: &TestDatabase, kind: &str, row: &Value) -> Result<Value, QaError> {
    let row_id = row["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing row.id"))?;
    let token = row["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("missing row.lease_token"))?;
    service(
        db,
        &format!("prepare_notification_{kind}"),
        &format!("{},{}", q(row_id), q(token)),
    )
    .await
}

#[tokio::test]
async fn db_web_push() {
    if !qa::require_portal_test_mode("db_web_push") {
        return;
    }

    with_default_test_database("web_push_test", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id, email)\n         values ({}, 'push-owner@example.invalid'),\n                ({}, 'push-peer@example.invalid'),\n                ({}, 'push-admin@example.invalid');\n        insert into public.user_roles(user_id, role)\n        values ({}, 'lecturer'),\n               ({}, 'lecturer'),\n               ({}, 'admin')",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&owner),
            q(&peer),
            q(&admin),
        ))
        .await?;

        let subscription = json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/fictional-provider-token",
            "keys": {
                "p256dh": key()?,
                "auth": random_auth()?,
            },
        });

        assert_eq!(
            own(&db, &owner, "my_push_devices", "").await?,
            json!({
                "enabled": false,
                "public_key": null,
                "devices": [],
            })
        );
        let err = register(&db, &owner, &subscription)
            .await
            .expect_err("expected 55000 before configure_web_push");
        assert!(err.matches("55000"), "{err}");

        service(&db, "configure_web_push", &format!("{},true", q(&key()?))).await?;
        let err = db
            .actor(
                &owner,
                &format!("select public.configure_web_push({},true)", q(&key()?)),
            )
            .await
            .expect_err("expected permission denied for non-service configure_web_push");
        assert!(err.matches("permission denied"), "{err}");

        for endpoint in [
            "http://127.0.0.1/private",
            "https://fcm.googleapis.com.evil.invalid/token",
            "https://user:pass@fcm.googleapis.com/token",
            "https://fcm.googleapis.com:8443/token",
            "https://fcm.googleapis.com/token?secret=x",
        ] {
            let mut bad_sub = subscription.clone();
            bad_sub["endpoint"] = json!(endpoint);
            let err = register(&db, &owner, &bad_sub)
                .await
                .expect_err("expected 22023 for invalid endpoint");
            assert!(err.matches("22023"), "{err}");
        }

        let id = register(&db, &owner, &subscription).await?;
        let id_str = id
            .as_str()
            .ok_or_else(|| QaError::new("expected string device id"))?
            .to_owned();
        assert_eq!(
            own(&db, &owner, "my_push_devices", "").await?["devices"]
                .as_array()
                .ok_or_else(|| QaError::new("missing devices array"))?
                .len(),
            1
        );
        let err = register(&db, &peer, &subscription)
            .await
            .expect_err("expected 42501 for peer register");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            own(&db, &admin, "my_push_devices", "").await?["devices"],
            json!([])
        );
        assert_eq!(
            own(&db, &peer, "remove_push_device", &q(&id_str)).await?,
            json!(false)
        );
        let err = db
            .actor(&admin, "select * from private.push_subscriptions")
            .await
            .expect_err("expected permission denied on private.push_subscriptions");
        assert!(err.matches("permission denied"), "{err}");
        let err = db
            .actor(&owner, "select public.lease_notification_push(1)")
            .await
            .expect_err("expected permission denied on lease_notification_push");
        assert!(err.matches("permission denied"), "{err}");

        let notice = random_uuid();
        db.sql(&format!(
            "update public.profiles set locale='en' where id={}",
            q(&owner)
        ))
        .await?;
        db.sql(&format!(
            "begin;insert into public.notifications(id,user_id,kind,resource_id) values({},{},'claim_cancelled',{});rollback",
            q(&notice),
            q(&owner),
            q(&random_uuid()),
        ))
        .await?;
        assert_eq!(
            service(&db, "lease_notification_push", "").await?,
            json!([])
        );
        db.sql(&format!(
            "insert into public.notifications(id, user_id, kind, resource_id)\n         values ({}, {}, 'claim_cancelled', {})",
            q(&notice),
            q(&owner),
            q(&random_uuid()),
        ))
        .await?;

        let mut set = JoinSet::new();
        for _ in 0..50 {
            let db_clone = db.clone();
            set.spawn(async move { service(&db_clone, "lease_notification_push", "1").await });
        }
        let mut leased_items = Vec::new();
        while let Some(res) = set.join_next().await {
            let arr = res
                .map_err(|e| QaError::new(format!("lease task panicked: {e}")))??
                .as_array()
                .ok_or_else(|| QaError::new("expected array from lease_notification_push"))?
                .clone();
            leased_items.extend(arr);
        }
        assert_eq!(leased_items.len(), 1);
        let lease = leased_items[0].clone();
        let lease_id = lease["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing lease.id"))?;
        let lease_token = lease["lease_token"]
            .as_str()
            .ok_or_else(|| QaError::new("missing lease.lease_token"))?;

        assert_eq!(
            service(
                &db,
                "prepare_notification_push",
                &format!("{},{}", q(lease_id), q(&random_uuid())),
            )
            .await?,
            Value::Null
        );
        let row = prepare_push(&db, &lease).await?;
        assert_eq!(row["subscription"]["endpoint"], subscription["endpoint"]);
        assert_eq!(row["locale"], "en");
        assert!(row.get("title").is_none());
        assert!(row.get("body").is_none());

        assert_eq!(
            service(
                &db,
                "finish_notification_push",
                &format!("{},{},'accepted'", q(lease_id), q(lease_token)),
            )
            .await?,
            json!(true)
        );
        assert_eq!(
            service(
                &db,
                "finish_notification_push",
                &format!("{},{},'accepted'", q(lease_id), q(lease_token)),
            )
            .await?,
            json!(true)
        );
        assert_eq!(
            service(
                &db,
                "finish_notification_push",
                &format!("{},{},'retry'", q(lease_id), q(lease_token)),
            )
            .await?,
            json!(false)
        );

        let second = random_uuid();
        db.sql(&format!(
            "insert into public.notifications(user_id, kind, resource_id)\n         values ({}, 'claim_cancelled', {})",
            q(&owner),
            q(&second),
        ))
        .await?;
        let gone = service(&db, "lease_notification_push", "").await?[0].clone();
        let gone_id = gone["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing gone.id"))?;
        let gone_token = gone["lease_token"]
            .as_str()
            .ok_or_else(|| QaError::new("missing gone.lease_token"))?;
        prepare_push(&db, &gone).await?;
        assert_eq!(
            service(
                &db,
                "finish_notification_push",
                &format!(
                    "{},{},'gone','subscription_gone'",
                    q(gone_id),
                    q(gone_token)
                ),
            )
            .await?,
            json!(true)
        );
        assert_eq!(
            own(&db, &owner, "my_push_devices", "").await?["devices"],
            json!([])
        );

        register(&db, &owner, &subscription).await?;
        db.sql(&format!(
            "insert into public.notifications(user_id, kind, resource_id)\n         values ({}, 'claim_cancelled', {})",
            q(&owner),
            q(&random_uuid()),
        ))
        .await?;
        let revoked = service(&db, "lease_notification_push", "").await?[0].clone();
        own(&db, &owner, "remove_push_device", &q(&id_str)).await?;
        assert_eq!(prepare_push(&db, &revoked).await?, Value::Null);

        // A verified, previously opted-in account can keep an active device after
        // demotion. Neither worker may prepare its already committed receipt.
        register(&db, &owner, &subscription).await?;
        let retired_notice = random_uuid();
        db.sql(&format!(
            "\n      update auth.users set email_confirmed_at=now() where id={owner_q};\n      update private.delivery_preferences set email_enabled=true,version=2 where user_id={owner_q};\n      insert into public.notifications(id,user_id,kind,resource_id)\n        values ({retired_q}, {owner_q}, 'claim_cancelled', {res_q});\n    ",
            owner_q = q(&owner),
            retired_q = q(&retired_notice),
            res_q = q(&random_uuid()),
        ))
        .await?;
        let guest_push_arr = service(&db, "lease_notification_push", "1").await?;
        let guest_mail_arr = service(&db, "lease_notification_emails", "1").await?;
        let guest_push = guest_push_arr
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| QaError::new("expected guest_push lease"))?;
        let guest_mail = guest_mail_arr
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| QaError::new("expected guest_mail lease"))?;

        db.sql(&format!(
            "update public.user_roles set role='guest' where user_id={}",
            q(&owner)
        ))
        .await?;
        assert_eq!(prepare_channel(&db, "push", guest_push).await?, Value::Null);
        assert_eq!(prepare_channel(&db, "email", guest_mail).await?, Value::Null);
        for channel in ["push", "email"] {
            assert_eq!(
                db.sql(&format!(
                    "select state from private.notification_{channel}_outbox\n          where notification_id={}",
                    q(&retired_notice)
                ))
                .await?,
                "suppressed"
            );
        }

        db.sql(&format!(
            "update public.user_roles set role='lecturer' where user_id={};\n        delete from private.notification_push_outbox; delete from private.notification_email_outbox",
            q(&owner)
        ))
        .await?;
        let renewed = random_uuid();
        db.sql(&format!(
            "insert into public.notifications(id,user_id,kind,resource_id)\n        values({}, {},'claim_confirmed',{})",
            q(&renewed),
            q(&owner),
            q(&random_uuid()),
        ))
        .await?;
        let channels = [
            ("email", "lease_notification_emails"),
            ("push", "lease_notification_push"),
        ];
        let (prev_email, prev_push) = tokio::join!(
            service(&db, channels[0].1, "1"),
            service(&db, channels[1].1, "1"),
        );
        let previous = [prev_email?, prev_push?];
        db.sql(&format!(
            "update public.notifications set created_at=created_at+interval '1 second' where id={}",
            q(&renewed)
        ))
        .await?;

        for (index, (kind, lease_fn)) in channels.iter().enumerate() {
            let table = format!("private.notification_{kind}_outbox");
            let old = &previous[index][0];
            let old_id = old["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing old.id"))?;
            assert_eq!(prepare_channel(&db, kind, old).await?, Value::Null);
            assert_eq!(
                db.sql(&format!("select state from {table} where id={}", q(old_id)))
                    .await?,
                "suppressed"
            );
            let mut current = service(&db, lease_fn, "1").await?[0].clone();
            for _ in 0..6 {
                let current_id = current["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("missing current.id"))?;
                db.sql(&format!(
                    "update {table} set lease_until=now()-interval '1 second' where id={}",
                    q(current_id)
                ))
                .await?;
                let recovered = service(&db, lease_fn, "1").await?[0].clone();
                assert_eq!(recovered["id"], current["id"]);
                assert_ne!(recovered["lease_token"], current["lease_token"]);
                current = recovered;
            }
            let current_id = current["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing current.id"))?;
            assert_eq!(
                db.sql(&format!(
                    "select attempts from {table} where id={}",
                    q(current_id)
                ))
                .await?,
                "1"
            );
            let prepared = prepare_channel(&db, kind, &current).await?;
            assert!(!prepared.is_null(), "expected prepared row for {kind}");
            db.sql(&format!(
                "update {table} set lease_until=now()-interval '1 second' where id={}",
                q(current_id)
            ))
            .await?;
            assert_eq!(service(&db, lease_fn, "1").await?, json!([]));
            assert_eq!(
                db.sql(&format!(
                    "select state from {table} where id={}",
                    q(current_id)
                ))
                .await?,
                "uncertain"
            );
        }
        println!(
            "PASS both channels suppress replaced occurrences, reuse unprepared leases and fence stale sends"
        );

        let live_binding = own(&db, &owner, "my_push_devices", "").await?["devices"][0].clone();
        let live_device_token = live_binding["device_token"]
            .as_str()
            .ok_or_else(|| QaError::new("missing live_binding.device_token"))?
            .to_owned();
        let renew_consent = || async {
            assert_eq!(
                own(&db, &owner, "remove_push_device", &q(&id_str)).await?,
                json!(true)
            );
            assert_eq!(
                own(
                    &db,
                    &owner,
                    "register_push_device",
                    &format!(
                        "{},{},'Fictional device'",
                        q(&subscription.to_string()),
                        q(&live_device_token),
                    ),
                )
                .await?,
                id
            );
            Ok::<(), QaError>(())
        };

        let from_old_consent = queue_push(&db, &owner).await?;
        renew_consent().await?;
        assert_eq!(prepare_push(&db, &from_old_consent).await?, Value::Null);
        let sending = queue_push(&db, &owner).await?;
        assert_eq!(
            prepare_push(&db, &sending).await?["device_token"],
            live_device_token
        );
        renew_consent().await?;
        let sending_id = sending["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing sending.id"))?;
        let sending_token = sending["lease_token"]
            .as_str()
            .ok_or_else(|| QaError::new("missing sending.lease_token"))?;
        assert_eq!(
            service(
                &db,
                "finish_notification_push",
                &format!("{},{},'gone'", q(sending_id), q(sending_token)),
            )
            .await?,
            json!(true)
        );
        assert_eq!(
            own(&db, &owner, "my_push_devices", "").await?["devices"]
                .as_array()
                .ok_or_else(|| QaError::new("missing devices array"))?
                .len(),
            1
        );
        println!("PASS queued and in-flight push work stays bound to its original device consent");

        let peer_sub = json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/fictional-peer-token",
            "keys": subscription["keys"],
        });
        register(&db, &peer, &peer_sub).await?;
        let mut sorted_users = [owner.clone(), peer.clone()];
        sorted_users.sort();
        let [already_scanned, never_scanned] = sorted_users;
        db.sql(&format!(
            "insert into private.notification_preferences(user_id,reminders)\n        values({},true),({},true)\n        on conflict(user_id) do update set reminders=true;\n        update private.push_subscriptions set last_reminder_scan_at =\n          case when user_id={} then null else now()-interval '16 minutes' end\n        where user_id in ({},{})",
            q(&owner),
            q(&peer),
            q(&never_scanned),
            q(&owner),
            q(&peer),
        ))
        .await?;
        service(&db, "refresh_push_reminders", "1").await?;
        assert_eq!(
            db.sql(
                "select user_id from private.push_subscriptions\n        where last_reminder_scan_at>now()-interval '1 minute'"
            )
            .await?,
            never_scanned
        );
        service(&db, "refresh_push_reminders", "1").await?;
        assert_eq!(
            db.sql(&format!(
                "select user_id from private.push_subscriptions\n        where user_id={} and last_reminder_scan_at>now()-interval '1 minute'",
                q(&already_scanned)
            ))
            .await?,
            already_scanned
        );
        println!("PASS a bounded push refresh prioritizes the least recently seen eligible recipient");
        println!(
            "PASS push defaults/identity/configuration, endpoints/key validation, foreign/admin isolation, rollback,50worker race, minimal payload, fencing/idempotency,410revocation and queued opt-out"
        );
        println!("PASS queued email and push receipts honor the recipient's current operational role");
        Ok(())
    })
    .await
    .expect("db_web_push failed");
}
