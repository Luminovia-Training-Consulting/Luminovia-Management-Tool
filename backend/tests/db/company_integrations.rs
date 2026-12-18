//! Ported from `scripts/company-integrations-db-tests.mjs`.
//! Tests issued scopes, retained-data boundaries and revocation on a fresh SQL replay.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::contracts::{ContractValidator, ecma_regex_matches};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, sha256_hex};
use crate::qa::{QaError, require_portal_test_mode};

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching {pattern}, got {err}"
    );
}

fn assert_response(name: &str, value: &Value) -> Result<(), QaError> {
    ContractValidator::portal().validate_rpc_response(name, 200, value)
}

fn gateway(rpc: &str) -> String {
    format!(
        "set local request.path={};
    set local request.method='POST'; select public.require_portal_access();",
        q(&format!("/rpc/{rpc}")),
    )
}

fn lookup_sql(record: &Value, limit: i64, next: Option<&str>) -> Result<String, QaError> {
    let id = record["id"]
        .as_str()
        .ok_or_else(|| QaError::new("integration key record missing id"))?;
    let credential = record["credential"]
        .as_str()
        .ok_or_else(|| QaError::new("integration key record missing credential"))?;
    let secret = credential
        .split('_')
        .nth(2)
        .ok_or_else(|| QaError::new("integration credential missing secret part"))?;
    let hash = sha256_hex(secret.as_bytes());
    let next_sql = match next {
        Some(cursor) => q(cursor),
        None => "null".to_owned(),
    };
    Ok(format!(
        "select public.integration_course_index({},{},{limit},{next_sql})",
        q(id),
        q(&hash),
    ))
}

#[tokio::test]
async fn db_company_integrations() {
    if !require_portal_test_mode("db_company_integrations") {
        return;
    }

    with_default_test_database("company_integrations", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let staff = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let a = random_uuid();
        let b = random_uuid();
        let template = random_uuid();
        let course_a = random_uuid();
        let course_a2 = random_uuid();
        let course_b = random_uuid();
        let unpublished = random_uuid();
        let archived = random_uuid();

        db.sql(&format!(
            "
        insert into auth.users(id,email,email_confirmed_at) values
          ({},'admin@example.invalid',now()),({},'staff@example.invalid',now()),
          ({},'company@example.invalid',now()),({},'outsider@example.invalid',now());
        insert into public.user_roles(user_id,role) values
          ({},'admin'),({},'management'),({},'client'),({},'lecturer');
        insert into public.organisations(id,name) values ({},'Fictional A'),({},'Fictional B');
        insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});
        insert into public.course_templates(id,title,description) values
          ({},'Fictional title','Fictional restricted description');
        insert into public.course_runs(id,template_id,organisation_id,published,archived_at) values
          ({},{},{},true,null),
          ({},{},{},true,null),
          ({},{},{},true,null),
          ({},{},{},false,null),
          ({},{},{},true,now());
    ",
            q(&admin),
            q(&staff),
            q(&client),
            q(&outsider),
            q(&admin),
            q(&staff),
            q(&client),
            q(&outsider),
            q(&a),
            q(&b),
            q(&client),
            q(&a),
            q(&template),
            q(&course_a),
            q(&template),
            q(&a),
            q(&course_a2),
            q(&template),
            q(&a),
            q(&course_b),
            q(&template),
            q(&b),
            q(&unpublished),
            q(&template),
            q(&a),
            q(&archived),
            q(&template),
            q(&a),
        ))
        .await?;

        let issue = |who: &str,
                     organisation: &str,
                     reference: Option<&str>,
                     version: Option<i64>,
                     expiry: &str| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let organisation = organisation.to_owned();
            let ref_sql = match reference {
                Some(r) => q(r),
                None => "null".to_owned(),
            };
            let ver_sql = match version {
                Some(v) => v.to_string(),
                None => "null".to_owned(),
            };
            let expiry = expiry.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.issue_company_integration_key({},'Fictional integration',
            {expiry},{ref_sql},{ver_sql})",
                        gateway("issue_company_integration_key"),
                        q(&organisation),
                    ),
                )
                .await
            }
        };

        let list = |who: &str, organisation: &str| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let organisation = organisation.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.company_integration_keys({})",
                        gateway("company_integration_keys"),
                        q(&organisation),
                    ),
                )
                .await
            }
        };

        let revoke = |who: &str, key: &Value| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let id = key["id"].as_str().unwrap_or_default().to_owned();
            let version = key["version"].as_i64().unwrap_or_default();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{}select public.revoke_company_integration_key({},{version})",
                        gateway("revoke_company_integration_key"),
                        q(&id),
                    ),
                )
                .await
            }
        };

        let read = |record: &Value, limit: i64, next: Option<&str>| {
            let db = Arc::clone(&db);
            let lookup_res = lookup_sql(record, limit, next);
            async move {
                let sql_text = lookup_res?;
                db.sql_json(&format!("set role service_role; {sql_text}"))
                    .await
            }
        };

        let default_expiry = "now()+interval '30 days'";

        assert_err_matches(
            issue(&outsider, &a, None, None, default_expiry).await,
            "42501",
        );
        assert_err_matches(list(&outsider, &a).await, "42501");
        assert_err_matches(list(&client, &b).await, "42501");
        assert_err_matches(issue(&client, &b, None, None, default_expiry).await, "42501");
        assert_eq!(list(&staff, &a).await?, json!([]));
        assert_eq!(list(&client, &a).await?, json!([]));
        assert_response("company_integration_keys", &list(&admin, &a).await?)?;

        let original = issue(&admin, &a, None, None, default_expiry).await?;
        assert_response("issue_company_integration_key", &original)?;
        let original_cred = original["credential"]
            .as_str()
            .ok_or_else(|| QaError::new("original missing credential"))?;
        assert!(ecma_regex_matches(
            r"^lvi_[0-9a-f-]{36}_[a-f0-9]{64}$",
            original_cred,
        )?);
        let original_id = original["id"]
            .as_str()
            .ok_or_else(|| QaError::new("original missing id"))?;

        assert_err_matches(
            db.actor(&admin, &lookup_sql(&original, 50, None)?).await,
            "42501",
        );
        assert_err_matches(
            db.sql("set role service_role; select secret_hash from private.company_integration_keys")
                .await,
            "42501",
        );

        let key_list = list(&admin, &a).await?;
        assert_response("company_integration_keys", &key_list)?;
        let key_arr = key_list
            .as_array()
            .ok_or_else(|| QaError::new("key_list must be array"))?;
        assert_eq!(key_arr.len(), 1);
        assert_eq!(key_arr[0]["label"], "Fictional integration");
        assert!(key_arr[0].get("secret_hash").is_none());
        assert!(key_arr[0].get("credential").is_none());
        assert_eq!(key_arr[0]["last_used_at"], Value::Null);
        assert_eq!(key_arr[0]["webhook_eligible"], true);

        let page1 = read(&original, 1, None).await?;
        assert_eq!(page1["status"], "ok");
        assert_eq!(
            page1["items"]
                .as_array()
                .ok_or_else(|| QaError::new("page1 items must be array"))?
                .len(),
            1
        );
        assert_eq!(page1["next_cursor"], page1["items"][0]["id"]);
        let page2 = read(&original, 1, page1["next_cursor"].as_str()).await?;
        assert_eq!(page2["next_cursor"], Value::Null);

        let mut actual_ids = vec![
            page1["items"][0]["id"].as_str().unwrap_or_default().to_owned(),
            page2["items"][0]["id"].as_str().unwrap_or_default().to_owned(),
        ];
        actual_ids.sort();
        let mut expected_ids = vec![course_a.clone(), course_a2.clone()];
        expected_ids.sort();
        assert_eq!(actual_ids, expected_ids);

        let mut item_keys: Vec<&str> = page1["items"][0]
            .as_object()
            .ok_or_else(|| QaError::new("page1 item must be object"))?
            .keys()
            .map(String::as_str)
            .collect();
        item_keys.sort();
        assert_eq!(item_keys, vec!["id", "time_zone", "title"]);
        assert!(!list(&admin, &a).await?[0]["last_used_at"].is_null());

        let mut bad_cred = original.clone();
        bad_cred["credential"] = Value::String(format!("lvi_{original_id}_{}", "f".repeat(64)));
        assert_eq!(
            read(&bad_cred, 50, None).await?,
            json!({ "status": "denied" })
        );

        assert_err_matches(
            issue(&admin, &b, Some(original_id), Some(1), default_expiry).await,
            "PT409",
        );
        let rotated = issue(&admin, &a, Some(original_id), Some(1), default_expiry).await?;
        assert_response("issue_company_integration_key", &rotated)?;
        assert_err_matches(
            issue(&admin, &a, Some(original_id), Some(1), default_expiry).await,
            "PT409",
        );
        assert_eq!(rotated["version"], 2);
        assert_eq!(
            read(&original, 50, None).await?,
            json!({ "status": "denied" })
        );
        assert_eq!(read(&rotated, 50, None).await?["status"], "ok");
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "select public.revoke_company_integration_key({},1)",
                    q(original_id),
                ),
            )
            .await,
            "PT409",
        );

        let rotated_id = rotated["id"]
            .as_str()
            .ok_or_else(|| QaError::new("rotated missing id"))?;
        db.sql(&format!(
            "update private.company_integration_keys set window_requests=60,window_started_at=clock_timestamp()
        where id={}",
            q(rotated_id),
        ))
        .await?;
        assert_eq!(
            read(&rotated, 50, None).await?,
            json!({ "status": "rate_limited" })
        );
        db.sql(&format!(
            "update private.company_integration_keys set window_started_at=clock_timestamp()-interval '2 minutes'
        where id={}",
            q(rotated_id),
        ))
        .await?;
        assert_eq!(read(&rotated, 50, None).await?["status"], "ok");
        db.actor(
            &admin,
            &format!(
                "select public.revoke_company_integration_key({},2)",
                q(rotated_id),
            ),
        )
        .await?;
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "select public.revoke_company_integration_key({},2)",
                    q(rotated_id),
                ),
            )
            .await,
            "PT409",
        );
        assert_response("company_integration_keys", &list(&admin, &a).await?)?;
        assert_eq!(
            read(&rotated, 50, None).await?,
            json!({ "status": "denied" })
        );

        let expiring = issue(&admin, &a, None, None, default_expiry).await?;
        let expiring_id = expiring["id"]
            .as_str()
            .ok_or_else(|| QaError::new("expiring missing id"))?;
        db.sql(&format!(
            "update private.company_integration_keys set expires_at=now()-interval '1 second' where id={}",
            q(expiring_id),
        ))
        .await?;
        assert_eq!(
            read(&expiring, 50, None).await?,
            json!({ "status": "denied" })
        );
        let archived_company = issue(&admin, &a, None, None, default_expiry).await?;
        db.sql(&format!(
            "update public.organisations set archived_at=now() where id={}",
            q(&a),
        ))
        .await?;
        assert_eq!(
            read(&archived_company, 50, None).await?,
            json!({ "status": "denied" })
        );
        let suspended_issuer = issue(&admin, &b, None, None, default_expiry).await?;
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&admin),
        ))
        .await?;
        assert_eq!(
            read(&suspended_issuer, 50, None).await?,
            json!({ "status": "denied" })
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action like 'integration.%'")
                .await?,
            "6"
        );
        println!(
            "PASS company-scoped credential lifecycle, rotation, paging, rate limit, expiry and source revocation"
        );

        db.sql(&format!(
            "update public.organisations set archived_at=null where id={}",
            q(&a),
        ))
        .await?;
        let own = issue(&client, &a, None, None, "null").await?;
        let managed = issue(&staff, &b, None, None, "null").await?;
        let own_list = list(&client, &a).await?;
        assert_response("company_integration_keys", &own_list)?;
        let own_arr = own_list
            .as_array()
            .ok_or_else(|| QaError::new("own_list must be array"))?;
        let own_metadata = own_arr
            .iter()
            .find(|key| key["id"] == own["id"])
            .ok_or_else(|| QaError::new("own metadata missing in list"))?;
        assert_eq!(own_metadata["expires_at"], Value::Null);
        assert!(own_metadata.get("webhook_eligible").is_none());

        db.sql(&format!(
            "update public.profiles set active=true where id={}",
            q(&admin),
        ))
        .await?;
        let admin_list = list(&admin, &a).await?;
        let admin_own_metadata = admin_list
            .as_array()
            .ok_or_else(|| QaError::new("admin_list must be array"))?
            .iter()
            .find(|key| key["id"] == own["id"])
            .ok_or_else(|| QaError::new("own metadata missing in admin list"))?;
        assert_eq!(admin_own_metadata["webhook_eligible"], false);
        assert!(
            own_arr
                .iter()
                .all(|key| key["id"] != managed["id"] && key.get("credential").is_none())
        );

        let own_index = read(&own, 50, None).await?;
        assert_eq!(own_index["status"], "ok");
        let mut own_index_ids: Vec<String> = own_index["items"]
            .as_array()
            .ok_or_else(|| QaError::new("own_index items must be array"))?
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        own_index_ids.sort();
        assert_eq!(own_index_ids, expected_ids);

        let managed_index = read(&managed, 50, None).await?;
        let managed_ids: Vec<&str> = managed_index["items"]
            .as_array()
            .ok_or_else(|| QaError::new("managed_index items must be array"))?
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(managed_ids, vec![course_b.as_str()]);

        let managed_id = managed["id"]
            .as_str()
            .ok_or_else(|| QaError::new("managed missing id"))?;
        let managed_version = managed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("managed missing version"))?;
        assert_err_matches(
            issue(&client, &a, Some(managed_id), Some(managed_version), "null").await,
            "PT409",
        );
        assert_err_matches(revoke(&client, &managed).await, "42501");
        assert_err_matches(
            issue(&client, &a, None, None, "'infinity'::timestamptz").await,
            "22023",
        );
        assert_err_matches(
            issue(&client, &a, None, None, "now()+interval '181 days'").await,
            "22023",
        );

        let own_id = own["id"]
            .as_str()
            .ok_or_else(|| QaError::new("own missing id"))?;
        let own_version = own["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("own missing version"))?;
        let renewed = issue(&client, &a, Some(own_id), Some(own_version), "null").await?;
        assert_eq!(read(&own, 50, None).await?, json!({ "status": "denied" }));
        assert_eq!(read(&renewed, 50, None).await?["status"], "ok");

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()
    where user_id={} and organisation_id={}",
            q(&client),
            q(&a),
        ))
        .await?;
        assert_eq!(
            read(&renewed, 50, None).await?,
            json!({ "status": "denied" })
        );
        assert_err_matches(list(&client, &a).await, "42501");
        assert_err_matches(revoke(&client, &renewed).await, "42501");
        revoke(&staff, &renewed).await?;
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=null
    where user_id={} and organisation_id={}",
            q(&client),
            q(&a),
        ))
        .await?;
        assert_eq!(
            read(&renewed, 50, None).await?,
            json!({ "status": "denied" })
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&staff),
        ))
        .await?;
        assert_eq!(
            read(&managed, 50, None).await?,
            json!({ "status": "denied" })
        );
        assert_eq!(
            db.sql(
                "select count(*) from public.audit_events
    where action in ('integration.created','integration.rotated') and details->'expires_at'='null'::jsonb"
            )
            .await?,
            "3"
        );
        println!(
            "PASS permanent scoped keys, company isolation, management delegation and live issuer revocation"
        );
        Ok(())
    })
    .await
    .expect("db_company_integrations failed");
}
