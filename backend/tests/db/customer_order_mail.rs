//! Ported from `scripts/customer-order-mail-db-tests.mjs`.
//! Company request and lecturer claim RPCs through the real transactional outbox.

use crate::qa::{
    self, QaError,
    academy::{format_utc_millis, now_ms},
    db::{TestDatabase, q, with_default_test_database},
    takeover::takeover_lecturer_fixtures,
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn address(user: &str) -> String {
    format!("{user}@example.invalid")
}

fn input(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

async fn rpc(
    db: &TestDatabase,
    user: &str,
    expression: &str,
    assurance: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(user, assurance, &format!("select to_jsonb({expression})"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn service(db: &TestDatabase, name: &str, args: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin; set local role service_role;
      select coalesce(to_jsonb(public.{name}({args})), 'null'::jsonb); commit;"
    ))
    .await
}

async fn pending(db: &TestDatabase, resource: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select count(*) from private.notification_email_outbox delivery
    join public.notifications notice on notice.id = delivery.notification_id
    where notice.resource_id = {} and notice.kind like 'customer_order_%';",
        q(resource),
    ))
    .await
}

async fn receipt_leases(db: &TestDatabase, resources: &[&str]) -> Result<Vec<Value>, QaError> {
    let joined = resources.iter().map(|r| q(r)).collect::<Vec<_>>().join(",");
    let ids_val = db
        .sql_json(&format!(
            "select coalesce(jsonb_agg(delivery.id), '[]'::jsonb)
      from private.notification_email_outbox delivery
      join public.notifications notice on notice.id = delivery.notification_id
      where notice.resource_id in ({joined}) and notice.kind like 'customer_order_%';"
        ))
        .await?;
    let ids = ids_val
        .as_array()
        .ok_or_else(|| QaError::new("receipt_leases ids must be array"))?;
    let leased = service(db, "lease_notification_emails", "20").await?;
    let leased_arr = leased
        .as_array()
        .ok_or_else(|| QaError::new("lease_notification_emails did not return array"))?;
    Ok(leased_arr
        .iter()
        .filter(|item| ids.iter().any(|id| id == &item["id"]))
        .cloned()
        .collect())
}

async fn inbox(db: &TestDatabase, user: &str) -> Result<Vec<Value>, QaError> {
    let res = rpc(db, user, "public.notification_inbox()", "aal1").await?;
    let items = res["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox missing items array"))?;
    Ok(items
        .iter()
        .filter(|item| {
            item["kind"]
                .as_str()
                .is_some_and(|k| k.starts_with("customer_order_"))
        })
        .cloned()
        .collect())
}

fn assert_rejects_any_icase(res: Result<impl std::fmt::Debug, QaError>, patterns: &[&str]) {
    let err = res.expect_err("expected query/RPC rejection");
    let lower = err.message.to_ascii_lowercase();
    assert!(
        patterns
            .iter()
            .any(|p| err.matches(p) || lower.contains(&p.to_ascii_lowercase())),
        "expected error matching one of {patterns:?}, got: {err}"
    );
}

async fn prepare_lease(db: &TestDatabase, lease: &Value) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    service(
        db,
        "prepare_notification_email",
        &format!("{},{}", q(id), q(token)),
    )
    .await
}

#[tokio::test]
async fn db_customer_order_mail() {
    if !qa::require_portal_test_mode("db_customer_order_mail") {
        return;
    }

    with_default_test_database("customer_order_mail", |db: Arc<TestDatabase>| async move {
        let requester = random_uuid();
        let contact = random_uuid();
        let outsider = random_uuid();
        let lecturer = random_uuid();
        let admin = random_uuid();
        let company = random_uuid();
        let foreign = random_uuid();
        let contact_id = random_uuid();

        let user_values = [&requester, &contact, &outsider, &lecturer, &admin]
            .iter()
            .map(|u| format!("({},{},now())", q(u), q(&address(u))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {user_values};
    insert into public.user_roles(user_id,role) values
      ({},'client'),({},'client'),({},'client'),
      ({},'lecturer'),({},'admin');
    update public.profiles set locale = 'en' where id = {};
    insert into public.organisations(id,name) values ({},'Fictional company'),({},'Foreign company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{}),({},{}),({},{});
    insert into public.organisation_contacts(id,organisation_id,name,email)
      values ({},{},'Standard contact',{});
    insert into private.company_dispatch_settings(organisation_id,contact_id)
      values ({},{});
  ",
            q(&requester),
            q(&contact),
            q(&outsider),
            q(&lecturer),
            q(&admin),
            q(&requester),
            q(&company),
            q(&foreign),
            q(&requester),
            q(&company),
            q(&contact),
            q(&company),
            q(&outsider),
            q(&foreign),
            q(&contact_id),
            q(&company),
            q(&address(&contact)),
            q(&company),
            q(&contact_id),
        ))
        .await?;

        let title = "Example course order";
        let now = now_ms();
        let payload = json!({
            "title": title,
            "description": "Synthetic course brief",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "gross_amount": 400,
            "gross_total_amount": 400,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "sessions": [
                {
                    "starts_at": format_utc_millis(now + 10 * 86_400_000)?,
                    "ends_at": format_utc_millis(now + 10 * 86_400_000 + 3_600_000)?,
                }
            ],
        });
        let client_id = random_uuid();
        let submit = |user: &str, key: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let company = company.clone();
            let payload_sql = input(&payload);
            let key = key.to_owned();
            async move {
                rpc(
                    &db,
                    &user,
                    &format!("public.create_client_request({},{payload_sql},{})", q(&company), q(&key)),
                    "aal1",
                )
                .await
            }
        };

        assert_rejects_any_icase(
            submit(&outsider, &client_id).await,
            &["access", "permission"],
        );
        let request_val = submit(&requester, &client_id).await?;
        assert_eq!(submit(&requester, &client_id).await?, request_val);
        let request = request_val
            .as_str()
            .ok_or_else(|| QaError::new("create_client_request must return UUID string"))?
            .to_owned();
        assert_eq!(pending(&db, &request).await?, "1");

        let job_val = rpc(
            &db,
            &admin,
            &format!(
                "public.publish_client_request({},null,'Fictional terms',false,null)",
                q(&request)
            ),
            "aal2",
        )
        .await?;
        let job = job_val
            .as_str()
            .ok_or_else(|| QaError::new("publish_client_request must return UUID string"))?
            .to_owned();
        assert_eq!(pending(&db, &job).await?, "0");

        let offers = rpc(&db, &lecturer, "public.job_offers()", "aal1").await?;
        let offer = offers
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&job)))
            .cloned()
            .ok_or_else(|| QaError::new("expected published job in job_offers"))?;
        let terms_version = offer["terms_version"]
            .as_i64()
            .ok_or_else(|| QaError::new("offer missing terms_version"))?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;
        let claim_key = random_uuid();
        let claim = || {
            let db = db.clone();
            let lecturer = lecturer.clone();
            let job = job.clone();
            let claim_key = claim_key.clone();
            async move {
                rpc(
                    &db,
                    &lecturer,
                    &format!(
                        "public.claim_job({},{},{terms_version})",
                        q(&job),
                        q(&claim_key),
                    ),
                    "aal1",
                )
                .await
            }
        };

        let assignment = claim().await?;
        let claim_id = assignment["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_job missing claim_id"))?
            .to_owned();
        assert_eq!(assignment["status"], "confirmed");
        assert_eq!(claim().await?["claim_id"], claim_id);
        assert_eq!(pending(&db, &claim_id).await?, "1");

        db.sql(&format!(
            "update public.job_claims set status = status where id = {}",
            q(&claim_id)
        ))
        .await?;
        assert_eq!(pending(&db, &claim_id).await?, "1");
        assert_eq!(inbox(&db, &outsider).await?, Vec::<Value>::new());
        assert_eq!(inbox(&db, &contact).await?, Vec::<Value>::new());

        let receipts = inbox(&db, &requester).await?;
        let mut receipt_kinds: Vec<&str> = receipts
            .iter()
            .filter_map(|item| item["kind"].as_str())
            .collect();
        receipt_kinds.sort_unstable();
        assert_eq!(
            receipt_kinds,
            vec![
                "customer_order_lecturer_confirmed",
                "customer_order_submitted",
            ]
        );
        assert!(receipts.iter().all(|item| {
            item["href"]
                .as_str()
                .is_some_and(|h| h == "/client" || h.starts_with("/client?request="))
                && item["title"].as_str() == Some(title)
        }));

        // Keep the catalogue history outside the creation rate-limit window.
        db.sql(&format!(
            "update private.client_course_requests set created_at = now() - interval '2 days'
    where id = {};
    insert into private.client_course_requests
      (organisation_id, requested_by, client_id, payload, creation_options, status, created_at)
    select original.organisation_id, original.requested_by, gen_random_uuid(),
      original.payload, original.creation_options, 'cancelled', original.created_at + interval '1 day'
    from private.client_course_requests original cross join generate_series(1, 500)
    where original.id = {};",
            q(&request),
            q(&request),
        ))
        .await?;

        let recent_orders = rpc(
            &db,
            &requester,
            &format!(
                "(select jsonb_build_object('count', count(*), 'has_target', bool_or(id = {}))
      from public.client_requests(null))",
                q(&request),
            ),
            "aal1",
        )
        .await?;
        assert_eq!(recent_orders, json!({ "count": 500, "has_target": false }));

        let exact_order = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let request = request.clone();
            async move {
                rpc(
                    &db,
                    &who,
                    &format!(
                        "(select coalesce(jsonb_agg(id), '[]'::jsonb) from public.client_requests(null, {}))",
                        q(&request),
                    ),
                    "aal1",
                )
                .await
            }
        };
        assert_eq!(exact_order(&requester).await?, json!([request]));
        assert_eq!(exact_order(&outsider).await?, json!([]));

        let quiet_time = db
            .sql(
                "select to_char((now() at time zone 'UTC') - interval '1 hour','HH24:MI')
    || '|' || to_char((now() at time zone 'UTC') + interval '1 hour','HH24:MI')",
            )
            .await?;
        let (quiet_start, quiet_end) = quiet_time
            .split_once('|')
            .ok_or_else(|| QaError::new("expected quiet_start|quiet_end"))?;
        db.sql(&format!(
            "update private.delivery_preferences set time_zone = 'UTC', quiet_start = {},
    quiet_end = {} where user_id = {}",
            q(quiet_start),
            q(quiet_end),
            q(&requester),
        ))
        .await?;

        let deferred = receipt_leases(&db, &[&request, &claim_id]).await?;
        assert_eq!(deferred.len(), 2);
        let (d0, d1) = tokio::join!(prepare_lease(&db, &deferred[0]), prepare_lease(&db, &deferred[1]));
        assert_eq!(vec![d0?, d1?], vec![Value::Null, Value::Null]);
        assert_eq!(
            db.sql("select count(*) from private.notification_email_outbox where error_code = 'quiet_hours'")
                .await?,
            "2"
        );

        db.sql(&format!(
            "update private.delivery_preferences set quiet_start = null, quiet_end = null where user_id = {};
    update private.notification_email_outbox set available_at = now() where error_code = 'quiet_hours';",
            q(&requester),
        ))
        .await?;

        let leases = receipt_leases(&db, &[&request, &claim_id]).await?;
        assert_eq!(leases.len(), 2);
        let (p0, p1) = tokio::join!(prepare_lease(&db, &leases[0]), prepare_lease(&db, &leases[1]));
        let prepared = [p0?, p1?];
        let mut delivery_kinds: Vec<&str> = prepared
            .iter()
            .filter_map(|item| item["kind"].as_str())
            .collect();
        delivery_kinds.sort_unstable();
        assert_eq!(
            delivery_kinds,
            vec![
                "customer_order_lecturer_confirmed",
                "customer_order_submitted",
            ]
        );
        let expected_recipient = address(&requester);
        assert!(prepared.iter().all(|item| {
            item["recipient"].as_str() == Some(expected_recipient.as_str())
                && item["locale"].as_str() == Some("en")
                && item["customer_order_request_id"].as_str() == Some(request.as_str())
        }));

        let finish_lease = |lease: &Value| {
            let db = db.clone();
            let id = lease["id"].as_str().unwrap_or_default().to_owned();
            let token = lease["lease_token"].as_str().unwrap_or_default().to_owned();
            async move {
                service(
                    &db,
                    "finish_notification_email",
                    &format!("{},{},'accepted'", q(&id), q(&token)),
                )
                .await
            }
        };
        let (a0, a1) = tokio::join!(finish_lease(&leases[0]), finish_lease(&leases[1]));
        assert_eq!(vec![a0?, a1?], vec![json!(true), json!(true)]);

        assert_rejects_any_icase(
            rpc(
                &db,
                &outsider,
                &format!("public.decide_company_lecturer({},'accepted')", q(&claim_id)),
                "aal1",
            )
            .await,
            &["access"],
        );
        db.actor(
            &requester,
            &format!("select public.decide_company_lecturer({},'accepted')", q(&claim_id)),
        )
        .await?;
        let decisions = rpc(
            &db,
            &requester,
            &format!("public.company_lecturer_decisions({})", q(&job)),
            "aal1",
        )
        .await?;
        let decision_status = decisions
            .as_array()
            .and_then(|arr| arr.iter().find(|d| d["claim_id"].as_str() == Some(&claim_id)))
            .and_then(|d| d["status"].as_str());
        assert_eq!(decision_status, Some("accepted"));

        let staff_request_val = rpc(
            &db,
            &admin,
            &format!(
                "public.create_client_request({},{},{})",
                q(&company),
                input(&payload),
                q(&random_uuid()),
            ),
            "aal2",
        )
        .await?;
        let staff_request = staff_request_val
            .as_str()
            .ok_or_else(|| QaError::new("staff create_client_request must return UUID string"))?
            .to_owned();
        assert_eq!(pending(&db, &staff_request).await?, "1");
        let contact_leases = receipt_leases(&db, &[&staff_request]).await?;
        let contact_lease = contact_leases
            .first()
            .ok_or_else(|| QaError::new("expected contact_lease"))?;
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at = now() where user_id = {}",
            q(&contact),
        ))
        .await?;
        assert_eq!(prepare_lease(&db, contact_lease).await?, Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select state from private.notification_email_outbox where id = {}",
                q(contact_lease["id"].as_str().unwrap_or_default()),
            ))
            .await?,
            "suppressed"
        );
        assert_eq!(inbox(&db, &contact).await?, Vec::<Value>::new());

        let receipt_scope = db
            .sql(&format!(
                "select private.deletion_selector(private.deletion_scope('assignment', {}), 'private.customer_order_receipts')",
                q(&claim_id),
            ))
            .await?;
        assert!(receipt_scope.contains("claim_id"));
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.customer_order_receipts x where {receipt_scope}"
            ))
            .await?,
            "1"
        );
        let snapshot = db
            .sql_json(&format!(
                "select private.deletion_snapshot('assignment', {})",
                q(&claim_id),
            ))
            .await?;
        assert_eq!(snapshot["counts"]["private.customer_order_receipts"], 1);
        assert!(
            !snapshot["blockers"]
                .as_array()
                .is_some_and(|arr| {
                    arr.iter()
                        .any(|b| b["kind"] == "private.customer_order_receipts")
                })
        );
        db.sql(&format!(
            "delete from public.notifications where kind = 'customer_order_submitted' and resource_id = {}",
            q(&staff_request),
        ))
        .await?;
        assert_eq!(pending(&db, &staff_request).await?, "0");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.customer_order_receipts where request_id = {}",
                q(&staff_request),
            ))
            .await?,
            "0"
        );

        println!(
            "PASS company order and confirmed lecturer receipts, deduplication, scoped delivery, quiet hours, acceptance and deletion scope."
        );

        let queued_request = submit(&requester, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("queued_request must return UUID string"))?
            .to_owned();
        assert_eq!(pending(&db, &queued_request).await?, "1");
        let queued_leases = receipt_leases(&db, &[&queued_request]).await?;
        let queued_lease = queued_leases
            .first()
            .ok_or_else(|| QaError::new("expected queued_lease"))?;
        let mut channels = rpc(
            &db,
            &requester,
            "public.notification_channel_preferences()",
            "aal1",
        )
        .await?["channels"]
            .clone();
        channels["email"]["company_orders"] = json!(false);
        rpc(
            &db,
            &requester,
            &format!(
                "public.save_notification_channel_preferences({},0)",
                input(&channels),
            ),
            "aal1",
        )
        .await?;
        assert_eq!(prepare_lease(&db, queued_lease).await?, Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select state from private.notification_email_outbox where id = {}",
                q(queued_lease["id"].as_str().unwrap_or_default()),
            ))
            .await?,
            "suppressed"
        );

        let opted_out_request = submit(&requester, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("opted_out_request must return UUID string"))?
            .to_owned();
        assert_eq!(pending(&db, &opted_out_request).await?, "0");
        assert_eq!(
            inbox(&db, &requester)
                .await?
                .iter()
                .filter(|item| item["kind"] == "customer_order_submitted")
                .count(),
            3
        );
        assert_eq!(inbox(&db, &outsider).await?, Vec::<Value>::new());

        println!(
            "PASS company receipt email opt-out suppresses queued and new delivery while retaining scoped inbox entries."
        );
        Ok(())
    })
    .await
    .expect("db_customer_order_mail failed");
}
