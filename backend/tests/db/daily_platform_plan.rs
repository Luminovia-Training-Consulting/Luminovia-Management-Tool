//! Ported from `scripts/daily-platform-plan-db-tests.mjs`.
//! Native UUID-scoped regression for direct, plan and token edits of open offer daily pricing.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, sha256_hex};

fn json_cast(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn sql_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => json_cast(value),
    }
}

fn document(operations: Value) -> Value {
    json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    })
}

fn read_job(id: &str) -> Value {
    json!([{ "key": "read-price", "kind": "job", "action": "read", "id": id }])
}

fn edit_job(id: &str, revision: &str, values: Value) -> Value {
    json!([{
        "key": "edit-price",
        "kind": "job",
        "action": "update",
        "id": id,
        "revision": revision,
        "values": values,
    }])
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq(actual, expected),
        "expected JSON {expected}, got {actual}"
    );
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn native(db: &TestDatabase, who: &str, expression: &str) -> Result<String, QaError> {
    db.actor(who, &format!("select {expression}")).await
}

async fn read(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    let raw = native(db, who, expression).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn create_capacity_job(
    db: &TestDatabase,
    who: &str,
    org: &str,
    title: &str,
) -> Result<String, QaError> {
    let payload = json!({
        "title": title,
        "description": "Fictional offer data",
        "delivery_type": "online",
        "time_zone": "Europe/Berlin",
        "gross_amount": 333.33,
        "gross_total_amount": 333.33,
        "currency": "EUR",
        "rate_unit": "fixed_total",
        "status": "published",
        "terms": "Fictional current terms",
        "requires_contract": false,
        "topic_ids": [],
        "sessions": [
            { "starts_at": "2042-06-07T08:00:00+02:00", "ends_at": "2042-06-07T10:00:00+02:00" },
            { "starts_at": "2042-06-08T23:30:00+02:00", "ends_at": "2042-06-09T00:00:00+02:00" },
        ],
    });
    native(
        db,
        who,
        &format!(
            "public.create_capacity_job({},1,{},{},40)",
            json_cast(&payload),
            q(&random_uuid()),
            q(org),
        ),
    )
    .await
}

async fn plan(
    db: &TestDatabase,
    who: &str,
    operations: Value,
    apply: bool,
    request: &str,
) -> Result<Value, QaError> {
    read(
        db,
        who,
        &format!(
            "public.platform_json_plan({},{},{apply})",
            json_cast(&document(operations)),
            q(request),
        ),
    )
    .await
}

async fn snapshot(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    read(
        db,
        who,
        &format!("public.job_direct_edit_snapshot({})", q(id)),
    )
    .await
}

async fn split(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select jsonb_build_array(gross_total_amount,lecturer_net_total_amount,
    platform_total_amount,platform_share_per_teaching_day) from private.job_commission_offers where job_id={}",
        q(id),
    ))
    .await
}

async fn direct(
    db: &TestDatabase,
    who: &str,
    id: &str,
    version: i64,
    values: &Value,
    request_id: &str,
) -> Result<Value, QaError> {
    read(
        db,
        who,
        &format!(
            "public.apply_job_direct_edit({},{version},{},{},'Fictional approval reason')",
            q(id),
            q(request_id),
            json_cast(values),
        ),
    )
    .await
}

async fn dispatch_token(
    db: &TestDatabase,
    token_id: &str,
    hash: &str,
    operations: Value,
    apply: bool,
    request_id: &str,
) -> Result<Value, QaError> {
    let payload = json!({
        "p_document": document(operations),
        "p_request_id": request_id,
        "p_apply": apply,
    });
    db.sql_json(&format!(
        "begin;set local role service_role;
      select public.use_account_api_token({},{},'token_planning_plan',
        {});commit;",
        q(token_id),
        q(hash),
        json_cast(&payload),
    ))
    .await
}

#[tokio::test]
async fn db_daily_platform_plan() {
    if !qa::require_portal_test_mode("db_daily_platform_plan") {
        return;
    }

    with_default_test_database("daily_platform_plan", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let org = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email_confirmed_at) values ({},now()),({},now()),({},now());
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'management'),({},'lecturer');
    insert into public.organisations(id,name) values ({},'Fictional JSON pricing customer');",
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&org),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let own = create_capacity_job(&db, &manager, &org, "Fictional owned offer").await?;
        let other = create_capacity_job(&db, &admin, &org, "Fictional other offer").await?;
        let field = "platform_share_per_teaching_day";

        let first = plan(&db, &manager, read_job(&own), false, &random_uuid()).await?["results"][0]
            .clone();
        assert_eq!(first["values"][field], Value::Null);
        assert!(
            first["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == field))
        );
        assert!(
            !first["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == "gross_total_amount"))
        );
        assert_eq!(first["values"]["gross_total_amount"], Value::Null);
        assert!(
            snapshot(&db, &manager, &other).await?["fields"]
                .get(field)
                .is_none()
        );

        let protected_job = plan(&db, &manager, read_job(&other), false, &random_uuid()).await?
            ["results"][0]
            .clone();
        assert!(
            !protected_job["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == field))
        );
        let protected_rev = protected_job["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("protected_job.revision missing"))?;
        assert_err_matches(
            plan(
                &db,
                &manager,
                edit_job(&other, protected_rev, json!({ field: 50.13 })),
                true,
                &random_uuid(),
            )
            .await,
            "42501",
        );
        assert_err_matches(
            plan(&db, &lecturer, read_job(&own), false, &random_uuid()).await,
            "42501",
        );

        let first_rev = first["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("first.revision missing"))?;
        let operation = edit_job(
            &own,
            first_rev,
            json!({ field: 50.13, "title": "Fictional daily offer" }),
        );
        assert_eq!(
            plan(&db, &manager, operation.clone(), false, &random_uuid()).await?["applied"],
            false
        );
        assert_json_eq(&split(&db, &own).await?, &json!([333.33, 200, 133.33, null]));

        let request = random_uuid();
        let applied = plan(&db, &manager, operation.clone(), true, &request).await?;
        assert_eq!(applied["applied"], true);
        assert_json_eq(
            &split(&db, &own).await?,
            &json!([333.33, 233.07, 100.26, 50.13]),
        );
        assert_eq!(
            plan(&db, &manager, operation.clone(), true, &request).await?,
            applied
        );
        assert_err_matches(
            plan(&db, &manager, operation.clone(), true, &random_uuid()).await,
            "PT409",
        );

        let audit = db
            .sql_json(&format!(
                "select details from public.audit_events where actor_id={} and resource_id={}
    and action='job.staff_direct_edit'",
                q(&manager),
                q(&own),
            ))
            .await?;
        assert!(
            audit["fields"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == field))
        );
        assert!(!audit.to_string().contains("50.13"));

        let after = snapshot(&db, &manager, &own).await?;
        assert_eq!(after["fields"]["title"], "Fictional daily offer");
        assert_json_eq(&after["fields"][field], &json!(50.13));
        let after_version = after["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("after.version missing"))?;
        let after_version_str = after_version.to_string();

        assert_err_matches(
            plan(
                &db,
                &manager,
                edit_job(&own, &after_version_str, json!({ field: null })),
                true,
                &random_uuid(),
            )
            .await,
            "22023",
        );
        assert_err_matches(
            plan(
                &db,
                &manager,
                edit_job(&own, &after_version_str, json!({ field: 50.131 })),
                true,
                &random_uuid(),
            )
            .await,
            "22023",
        );
        assert_err_matches(
            plan(
                &db,
                &manager,
                edit_job(
                    &own,
                    &after_version_str,
                    json!({ field: 51, "gross_total_amount": 400 }),
                ),
                true,
                &random_uuid(),
            )
            .await,
            "42501",
        );

        let direct_request = random_uuid();
        direct(
            &db,
            &manager,
            &own,
            after_version,
            &json!({ field: 0 }),
            &direct_request,
        )
        .await?;
        assert_json_eq(&split(&db, &own).await?, &json!([333.33, 333.33, 0, 0]));
        println!(
            "PASS Open offer snapshots and JSON plans enforce confidential ownership, exact cents, audit and native CAS"
        );

        native(
            &db,
            &admin,
            &format!(
                "public.set_account_api_access({},array['planning.read','planning.write'])",
                q(&manager)
            ),
        )
        .await?;
        let issued = read(
            &db,
            &admin,
            &format!(
                "public.issue_account_api_token({},'Fictional scoped planner',array['planning.read','planning.write'],1)",
                q(&manager)
            ),
        )
        .await?;
        let secret = issued["credential"]
            .as_str()
            .and_then(|c| c.split('_').nth(2))
            .ok_or_else(|| QaError::new("issued.credential missing secret segment"))?;
        let hash = sha256_hex(secret.as_bytes());
        let token_id = issued["token"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("issued.token.id missing"))?;

        let machine_read = dispatch_token(&db, token_id, &hash, read_job(&own), false, &random_uuid())
            .await?["results"][0]
            .clone();
        assert_json_eq(&machine_read["values"][field], &json!(0));
        assert!(
            machine_read["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == field))
        );
        let machine_rev = machine_read["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("machine_read.revision missing"))?;
        let machine_edit = edit_job(&own, machine_rev, json!({ field: 55.55 }));
        let machine_request = random_uuid();
        assert_eq!(
            dispatch_token(
                &db,
                token_id,
                &hash,
                machine_edit.clone(),
                true,
                &machine_request
            )
            .await?["applied"],
            true
        );
        assert_json_eq(
            &split(&db, &own).await?,
            &json!([333.33, 222.23, 111.10, 55.55]),
        );

        db.sql(
            "delete from public.role_permissions where role='management' and permission='courses.pricing.manage'",
        )
        .await?;
        assert_eq!(
            dispatch_token(&db, token_id, &hash, machine_edit, true, &machine_request).await?,
            json!({ "error": "42501" })
        );
        assert_err_matches(
            plan(&db, &manager, operation, true, &request).await,
            "42501",
        );
        assert_err_matches(
            direct(
                &db,
                &manager,
                &own,
                after_version,
                &json!({ field: 0 }),
                &direct_request,
            )
            .await,
            "42501",
        );
        db.sql(
            "insert into public.role_permissions(role,permission) values('management','courses.pricing.manage')",
        )
        .await?;
        println!(
            "PASS Scoped account tokens can update their authorized daily value and recheck live authority on receipt replay"
        );

        let offer = read(&db, &lecturer, &format!("public.job_detail({})", q(&own))).await?;
        assert_json_eq(&offer["total_amount"], &json!(222.23));
        assert!(offer.as_object().is_some_and(|obj| !obj.contains_key(field)));
        let claim = read(
            &db,
            &lecturer,
            &format!(
                "public.claim_job({},{},{})",
                q(&own),
                q(&random_uuid()),
                sql_arg(&offer["terms_version"]),
            ),
        )
        .await?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim.claim_id missing"))?;
        let ledger_sql = format!(
            "select to_jsonb(entry) from private.claim_revenue_ledger entry where claim_id={}",
            q(claim_id),
        );
        let before = db.sql_json(&ledger_sql).await?;

        let locked = plan(&db, &admin, read_job(&own), false, &random_uuid()).await?["results"][0]
            .clone();
        assert!(
            locked["values"]
                .as_object()
                .is_some_and(|obj| !obj.contains_key(field))
        );
        assert!(
            !locked["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == field))
        );
        let locked_rev = locked["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("locked.revision missing"))?;
        let locked_rev_num: i64 = locked_rev
            .parse()
            .map_err(|err| QaError::new(format!("locked.revision not integer: {err}")))?;
        assert_err_matches(
            plan(
                &db,
                &admin,
                edit_job(&own, locked_rev, json!({ field: 55.56 })),
                true,
                &random_uuid(),
            )
            .await,
            "22023",
        );
        assert_err_matches(
            direct(
                &db,
                &manager,
                &own,
                locked_rev_num,
                &json!({ field: 55.56 }),
                &random_uuid(),
            )
            .await,
            "22023",
        );
        assert_eq!(db.sql_json(&ledger_sql).await?, before);
        println!(
            "PASS Already accepted assignments redact the editable daily field and preserve exact accepted ledger bytes"
        );

        // Even an owner who still has scoped daily permission cannot replay the
        // receipt for a request that also changed a protected customer amount.
        let elevated = plan(&db, &admin, read_job(&other), false, &random_uuid()).await?
            ["results"][0]
            .clone();
        let elevated_rev = elevated["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("elevated.revision missing"))?;
        let protected_edit = edit_job(
            &other,
            elevated_rev,
            json!({ field: 50.13, "gross_total_amount": 350 }),
        );
        let protected_request = random_uuid();
        assert_eq!(
            plan(&db, &admin, protected_edit.clone(), true, &protected_request).await?["applied"],
            true
        );

        let spare_admin = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email_confirmed_at) values ({},now());
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'management');
    delete from public.user_roles where user_id={} and role='admin';",
            q(&spare_admin),
            q(&spare_admin),
            q(&admin),
            q(&admin),
        ))
        .await?;
        assert_json_eq(
            &snapshot(&db, &admin, &other).await?["fields"][field],
            &json!(50.13),
        );
        assert_err_matches(
            plan(&db, &admin, protected_edit, true, &protected_request).await,
            "42501",
        );
        assert_json_eq(
            &split(&db, &other).await?,
            &json!([350, 249.74, 100.26, 50.13]),
        );
        println!(
            "PASS An owner cannot replay a mixed gross and daily change after losing the required gross capability"
        );
        Ok(())
    })
    .await
    .expect("db_daily_platform_plan failed");
}
