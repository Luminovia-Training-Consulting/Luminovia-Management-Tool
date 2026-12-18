//! Ported from `scripts/dashboard-personal-api-check.mjs`.
//! Real Auth/REST personal dashboard, checklist and account boundaries.

use std::sync::Arc;

use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiResponse, SupabaseClient, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

async fn head_exact_count(
    client: &SupabaseClient,
    table: &str,
    select_col: &str,
    eq_col: &str,
    eq_val: &str,
) -> Result<u64, QaError> {
    let qs = form_urlencoded::Serializer::new(String::new())
        .append_pair("select", select_col)
        .append_pair(eq_col, &format!("eq.{eq_val}"))
        .finish();
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("prefer"),
        HeaderValue::from_static("count=exact"),
    );
    let (status, resp_headers, body) = client
        .request_raw(
            Method::HEAD,
            &format!("/rest/v1/{table}?{qs}"),
            headers,
            None,
        )
        .await?;
    if !(200..300).contains(&status) {
        return Err(QaError::http(
            status,
            None,
            format!("HEAD {table} count failed with HTTP {status}"),
        ));
    }
    assert!(body.is_empty(), "HEAD count request must return empty body");
    let content_range = resp_headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| QaError::new("HEAD count response missing Content-Range header"))?;
    let total_str = content_range
        .split('/')
        .nth(1)
        .ok_or_else(|| QaError::new(format!("Unexpected Content-Range: {content_range}")))?;
    total_str
        .parse::<u64>()
        .map_err(|err| QaError::new(format!("Invalid Content-Range total {total_str:?}: {err}")))
}

#[tokio::test]
async fn api_dashboard_personal() {
    if !qa::require_portal_test_mode("api_dashboard_personal") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("dashboard-personal-owner", "lecturer").await?;
        let peer = fixture.actor("dashboard-personal-peer", "lecturer").await?;
        let admin = fixture.actor("dashboard-personal-admin", "admin").await?;

        let job = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();
        let org = random_uuid();
        let contact = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let doc = random_uuid();
        let version = random_uuid();
        let resource = random_uuid();

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let owner_id = owner.id.clone();
            let peer_id = peer.id.clone();
            let admin_id = admin.id.clone();
            let claim_c = claim.clone();
            let job_c = job.clone();
            let run_c = run.clone();
            let template_c = template.clone();
            let org_c = org.clone();
            let doc_c = doc.clone();
            fixture.defer(async move {
                fixture_cleanup
                    .sql(&format!(
                        "delete
                   from private.teaching_preparation
                   where claim_id = {claim_q};
      delete from public.notifications where user_id in({owner_q},{peer_q},{admin_q});
      delete from public.assignment_sessions where claim_id={claim_q};
      delete from public.job_claims where id={claim_q};
      delete from public.jobs where id={job_q};
      delete from private.course_resources where run_id={run_q};
      delete from public.course_runs where id={run_q};
      delete from public.course_templates where id={template_q};
      delete from public.organisation_contacts where organisation_id={org_q};
      delete from private.company_premium_audit where organisation_id={org_q};
      delete from public.organisations where id={org_q};
      update public.documents set current_version_id=null where id={doc_q};
      delete from public.document_versions where document_id={doc_q};
      delete from public.documents where id={doc_q};",
                        claim_q = q(&claim_c),
                        owner_q = q(&owner_id),
                        peer_q = q(&peer_id),
                        admin_q = q(&admin_id),
                        job_q = q(&job_c),
                        run_q = q(&run_c),
                        template_q = q(&template_c),
                        org_q = q(&org_c),
                        doc_q = q(&doc_c),
                    ))
                    .await?;
                Ok(())
            });
        }

        let contract_doc = random_uuid();
        let contract_version = random_uuid();
        let receipt_label = format!("Fictional dashboard receipt {contract_doc}");
        let topic_label = format!("Fictional dashboard expertise {contract_doc}");
        let checksum = "b".repeat(64);
        let pending_ids: Vec<String> = (0..4).map(|_| random_uuid()).collect();

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let owner_id = owner.id.clone();
            let peer_id = peer.id.clone();
            let contract_version_c = contract_version.clone();
            let contract_doc_c = contract_doc.clone();
            let topic_like = format!("{topic_label}%");
            fixture.defer(async move {
                fixture_cleanup
                    .sql(&format!(
                        "
          delete from public.contract_acceptances where user_id = {owner_q};
          delete from public.contracts where user_id in ({owner_q}, {peer_q});
          delete from public.document_versions where id = {ver_q};
          delete from public.documents where id = {doc_q};
          delete from public.lecturer_topics where user_id = {owner_q};
          delete from public.topics where label_de like {topic_q};
        ",
                        owner_q = q(&owner_id),
                        peer_q = q(&peer_id),
                        ver_q = q(&contract_version_c),
                        doc_q = q(&contract_doc_c),
                        topic_q = q(&topic_like),
                    ))
                    .await?;
                Ok(())
            });
        }

        let contract_table = "public.contracts(id,user_id,status,effective_from,expires_at,version,title,document_version_id,document_sha256,created_at)";
        let pending_values = pending_ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                format!(
                    "({},{},'active',now()-interval '10 days',null,{},{},{},{},now()-interval '1 day')",
                    q(id),
                    q(&owner.id),
                    index + 1,
                    q(&format!("{receipt_label} {}", index + 1)),
                    q(&contract_version),
                    q(&checksum),
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        fixture
            .sql(&format!(
                "
        insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values({doc_q},{owner_q},{owner_q},'personal','contract','Fictional agreement.pdf','application/pdf',10,'clean',{cid1_q});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values({ver_q},{doc_q},{owner_q},{cid2_q},1,{obj_q},'Fictional agreement.pdf','application/pdf',10,'clean',{chk_q});
        insert into {contract_table}
        select gen_random_uuid(),{owner_q},'expired',now()-interval '10 days',now()-interval '1 day',
          n+10,{label_q} || ' expired',{ver_q},{chk_q},now()
        from generate_series(1,1001) n;
        insert into {contract_table} values
          {pending_values},
          (gen_random_uuid(),{owner_q},'active',now()+interval '1 day',null,5,{future_q},{ver_q},{chk_q},now()),
          (gen_random_uuid(),{owner_q},'active',now()-interval '10 days',now()-interval '1 day',6,{elapsed_q},{ver_q},{chk_q},now()),
          (gen_random_uuid(),{owner_q},'active',now()-interval '10 days',null,7,{legacy_q},null,null,now());
        with topics as (
          insert into public.topics(label_de,label_en,kind)
          select {topic_q} || ' ' || n,{topic_q} || ' ' || n,'topic' from generate_series(1,1057) n
          returning id
        )
        insert into public.lecturer_topics(user_id,topic_id)
        select {owner_q},id from topics;
    ",
                doc_q = q(&contract_doc),
                owner_q = q(&owner.id),
                cid1_q = q(&random_uuid()),
                ver_q = q(&contract_version),
                cid2_q = q(&random_uuid()),
                obj_q = q(&format!("fictional/{contract_version}")),
                chk_q = q(&checksum),
                label_q = q(&receipt_label),
                future_q = q(&format!("{receipt_label} future")),
                elapsed_q = q(&format!("{receipt_label} elapsed")),
                legacy_q = q(&format!("{receipt_label} legacy")),
                topic_q = q(&topic_label),
            ))
            .await?;

        let old_contracts = checked(
            owner
                .client
                .rpc("contract_records", json!({ "p_all": false }))
                .await?,
            "contract_records",
        )?;
        let old_contracts_arr = old_contracts
            .as_array()
            .ok_or_else(|| QaError::new("contract_records array"))?;
        assert_eq!(
            old_contracts_arr.len(),
            1000,
            "Unfiltered history reaches the REST cap"
        );
        assert!(
            old_contracts_arr.iter().all(|row| {
                row.get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| !pending_ids.iter().any(|p| p == id))
            }),
            "The old client would miss every pending contract"
        );

        let before = jiff::Timestamp::now().to_string();
        let preview = |viewer: &TestActor, owner_id: &str| {
            let client = viewer.client.clone();
            let qs = form_urlencoded::Serializer::new(String::new())
                .append_pair("select", "id,title,expires_at,contract_acceptances()")
                .append_pair("user_id", &format!("eq.{owner_id}"))
                .append_pair("status", "eq.active")
                .append_pair("document_version_id", "not.is.null")
                .append_pair("document_sha256", "not.is.null")
                .append_pair("effective_from", &format!("lte.{before}"))
                .append_pair("or", &format!("(expires_at.is.null,expires_at.gt.{before})"))
                .append_pair("contract_acceptances.user_id", &format!("eq.{owner_id}"))
                .append_pair("contract_acceptances", "is.null")
                .append_pair("order", "created_at.desc,version.desc,id.desc")
                .append_pair("limit", "3")
                .finish();
            async move {
                client
                    .request_json(Method::GET, &format!("/rest/v1/contracts?{qs}"), None, None, None)
                    .await
            }
        };

        let pending = checked(
            preview(&owner, &owner.id).await?,
            "Read bounded private dashboard receipts",
        )?;
        let pending_arr = pending
            .as_array()
            .ok_or_else(|| QaError::new("pending contracts array"))?;
        let pending_result_ids: Vec<&str> = pending_arr
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(
            pending_result_ids,
            vec![
                pending_ids[3].as_str(),
                pending_ids[2].as_str(),
                pending_ids[1].as_str()
            ]
        );
        assert!(pending_arr.iter().all(|row| {
            let Some(obj) = row.as_object() else {
                return false;
            };
            let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
            keys.sort_unstable();
            keys.join(",") == "expires_at,id,title"
        }));
        assert_eq!(
            checked(preview(&peer, &owner.id).await?, "peer preview")?,
            json!([])
        );

        checked(
            owner
                .client
                .rpc(
                    "acknowledge_contract",
                    json!({
                        "p_contract_id": pending_ids[3],
                        "p_sha256": checksum,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "acknowledge_contract",
        )?;
        let after_ack = checked(
            preview(&owner, &owner.id).await?,
            "preview after acknowledge",
        )?;
        let after_ack_ids: Vec<&str> = after_ack
            .as_array()
            .ok_or_else(|| QaError::new("after_ack array"))?
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(
            after_ack_ids,
            vec![
                pending_ids[2].as_str(),
                pending_ids[1].as_str(),
                pending_ids[0].as_str()
            ]
        );

        let old_expertise = checked(
            owner
                .client
                .from("lecturer_topics")
                .select("*")
                .eq("user_id", &owner.id)
                .execute()
                .await?,
            "read lecturer_topics",
        )?;
        assert_eq!(
            old_expertise
                .as_array()
                .ok_or_else(|| QaError::new("lecturer_topics array"))?
                .len(),
            1000
        );
        let count = head_exact_count(&owner.client, "lecturer_topics", "topic_id", "user_id", &owner.id).await?;
        assert_eq!(count, 1057);
        println!(
            "PASS: dashboard contract filters precede the REST limit (1000 rows / {} bytes to {} rows / {} bytes); exact headline expertise count (1057) transfers no row body.",
            serde_json::to_string(&old_contracts)?.len(),
            pending_arr.len(),
            serde_json::to_string(&pending)?.len()
        );

        let default_layout = checked(
            owner.client.rpc_empty("dashboard_preferences").await?,
            "read default dashboard_preferences",
        )?;
        assert_eq!(default_layout["version"], 0);
        let mut reversed_order = default_layout["widget_order"]
            .as_array()
            .ok_or_else(|| QaError::new("widget_order array"))?
            .clone();
        reversed_order.reverse();
        let payload = json!({
            "widget_order": reversed_order,
            "hidden_widgets": ["files"],
        });

        let (res1, res2) = tokio::join!(
            owner.client.rpc(
                "save_dashboard_preferences",
                json!({ "p_payload": payload, "p_expected_version": 0 }),
            ),
            owner.client.rpc(
                "save_dashboard_preferences",
                json!({ "p_payload": payload, "p_expected_version": 0 }),
            ),
        );
        let results: [ApiResponse<Value>; 2] = [res1?, res2?];
        assert_eq!(results.iter().filter(|r| r.error.is_none()).count(), 1);
        let conflict = results
            .iter()
            .find(|r| r.error.is_some())
            .ok_or_else(|| QaError::new("expected PT409 conflict"))?;
        assert_eq!(conflict.error_code(), Some("PT409"));

        let mut expected_prefs = payload.clone();
        expected_prefs["version"] = json!(1);
        assert_eq!(
            checked(
                owner.client.rpc_empty("dashboard_preferences").await?,
                "read updated dashboard_preferences",
            )?,
            expected_prefs
        );
        for who in [&peer, &admin] {
            assert_eq!(
                checked(
                    who.client.rpc_empty("dashboard_preferences").await?,
                    "read peer/admin dashboard_preferences",
                )?["hidden_widgets"],
                json!([])
            );
        }

        let mut forged_payload = payload.clone();
        forged_payload["user_id"] = json!(peer.id);
        let forged = owner
            .client
            .rpc(
                "save_dashboard_preferences",
                json!({ "p_payload": forged_payload, "p_expected_version": 1 }),
            )
            .await?;
        assert_eq!(forged.error_code(), Some("22023"));

        let day = "((now() at time zone 'Europe/Berlin')::date::timestamp at time zone 'Europe/Berlin')";
        // Set immutable course provenance on the initial offer, before its claim.
        fixture
            .sql(&format!(
                "insert into public.organisations(id,name)values({org_q},'Fictional daily course organisation');insert into public.organisation_contacts(id,organisation_id,name,email,phone,notes)values({contact_q},{org_q},'Explicit daily contact','daily@example.invalid','+49 40 123','Private note must remain hidden');insert into public.course_templates(id,title)values({template_q},'Fictional daily course');insert into public.course_runs(id,template_id,organisation_id)values({run_q},{template_q},{org_q});",
                org_q = q(&org),
                contact_q = q(&contact),
                template_q = q(&template),
                run_q = q(&run),
            ))
            .await?;
        fixture
            .sql(&format!(
                "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,amount,currency,rate_unit,total_amount,terms) values({job_q},{run_q},'Fictional API teaching day','Fictional API academy','online','filled','https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional API terms');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({claim_q},{job_q},{owner_q},{idem_q},100,'EUR','fixed_total',100,'Fictional API terms',1);
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({sess_q},{claim_q},{owner_q},{day}+interval '9 hours',{day}+interval '10 hours');",
                job_q = q(&job),
                run_q = q(&run),
                claim_q = q(&claim),
                owner_q = q(&owner.id),
                idem_q = q(&random_uuid()),
                sess_q = q(&session),
            ))
            .await?;
        // Projection fixtures carry reviewed-version metadata only; the separate course
        // gateway suite owns actual quarantine/scanner/exact-byte download acceptance.
        fixture
            .sql(&format!(
                "insert into private.course_workspace_settings(run_id,contact_id)values({run_q},{contact_q});insert into private.course_preparation_items(run_id,label,done)values({run_q},'Shared checklist complete',true),({run_q},'Shared checklist pending',false);insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({doc_q},{peer_q},{peer_q},'personal','material','Agreed V1.pdf','application/pdf',10,'clean',{cid1_q});insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({ver_q},{doc_q},{peer_q},{cid2_q},1,{obj_q},'Agreed V1.pdf','application/pdf',10,'clean',{sha_q});update public.documents set current_version_id={ver_q} where id={doc_q};insert into private.course_resources(id,run_id,version_id,audience,category,created_by)values({res_q},{run_q},{ver_q},'staff','material',{peer_q});",
                run_q = q(&run),
                contact_q = q(&contact),
                doc_q = q(&doc),
                peer_q = q(&peer.id),
                cid1_q = q(&random_uuid()),
                ver_q = q(&version),
                cid2_q = q(&random_uuid()),
                obj_q = q(&format!("fictional/{version}")),
                sha_q = q(&"a".repeat(64)),
                res_q = q(&resource),
            ))
            .await?;

        let without_premium = checked(
            owner.client.rpc_empty("teaching_day").await?,
            "teaching_day without premium",
        )?;
        assert_eq!(
            without_premium["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("sessions array"))?
                .len(),
            1
        );
        assert_eq!(without_premium["sessions"][0]["id"], session);
        assert_eq!(
            without_premium["sessions"][0]["course_resources"],
            json!([{
                "id": resource,
                "name": "Agreed V1.pdf",
                "sha256": "a".repeat(64),
                "category": "material",
                "version_id": version,
            }])
        );

        checked(
            admin
                .client
                .rpc(
                    "set_company_premium",
                    json!({
                        "p_organisation_id": org,
                        "p_enabled": true,
                        "p_expected_version": 0,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Enable materials for the exact fictional company",
        )?;

        let today = checked(
            owner.client.rpc_empty("teaching_day").await?,
            "teaching_day with premium",
        )?;
        assert_eq!(
            today["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("today sessions array"))?
                .len(),
            1
        );
        assert_eq!(today["sessions"][0]["course_run_id"], run);
        assert_eq!(
            today["sessions"][0]["course_contact"],
            json!({
                "name": "Explicit daily contact",
                "email": "daily@example.invalid",
                "phone": "+49 40 123",
            })
        );
        assert_eq!(
            today["sessions"][0]["shared_preparation"],
            json!({ "done": 1, "total": 2 })
        );
        assert_eq!(today["sessions"][0]["course_resources"][0]["version_id"], version);
        assert!(!today.to_string().contains("Private note"));
        assert!(
            !today["sessions"][0]["course_resources"]
                .to_string()
                .contains("object_path")
        );
        assert_eq!(today["sessions"][0]["id"], session);
        assert_eq!(today["sessions"][0]["title"], "Fictional API teaching day");

        for who in [&peer, &admin] {
            assert_eq!(
                checked(
                    who.client.rpc_empty("teaching_day").await?,
                    "peer/admin teaching_day",
                )?["sessions"]
                    .as_array()
                    .ok_or_else(|| QaError::new("peer sessions array"))?
                    .len(),
                0
            );
        }

        let args = json!({
            "p_claim_id": claim,
            "p_item": "materials_ready",
            "p_done": true,
            "p_expected_version": 0,
        });
        let readiness = checked(
            owner
                .client
                .rpc("save_teaching_preparation", args.clone())
                .await?,
            "save_teaching_preparation",
        )?;
        assert_eq!(readiness["materials_ready"], true);
        assert_eq!(readiness["version"], 1);
        for who in [&peer, &admin] {
            assert_eq!(
                who.client
                    .rpc("save_teaching_preparation", args.clone())
                    .await?
                    .error_code(),
                Some("42501")
            );
        }
        assert_eq!(
            owner
                .client
                .rpc("save_teaching_preparation", args.clone())
                .await?
                .error_code(),
            Some("40001")
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "time_zone": "Australia/Brisbane" }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "update owner time_zone",
        )?;
        assert_eq!(
            checked(
                owner.client.rpc_empty("teaching_day").await?,
                "teaching_day updated time_zone",
            )?["time_zone"],
            "Australia/Brisbane"
        );

        fixture
            .sql(&format!(
                "update public.assignment_sessions set released_at=now() where id={sess_q};update public.job_claims set status='cancelled' where id={claim_q};",
                sess_q = q(&session),
                claim_q = q(&claim),
            ))
            .await?;
        assert_eq!(
            checked(
                owner.client.rpc_empty("teaching_day").await?,
                "teaching_day after cancel",
            )?["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("cancelled sessions array"))?
                .len(),
            0
        );
        assert_eq!(
            owner
                .client
                .rpc(
                    "save_teaching_preparation",
                    json!({
                        "p_claim_id": claim,
                        "p_item": "materials_ready",
                        "p_done": true,
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "deactivate owner profile",
        )?;
        assert_eq!(
            owner
                .client
                .rpc_empty("dashboard_preferences")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            owner.client.rpc_empty("teaching_day").await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            preview(&owner, &owner.id).await?.error_code(),
            Some("42501")
        );

        println!(
            "PASS: actual Auth/REST private dashboard saved order, concurrent CAS, forged identity denial, own teaching day/readiness, peer/admin isolation, current profile zone, cancellation and inactive-token denial."
        );
        Ok(())
    })
    .await
    .expect("api_dashboard_personal failed");
}
