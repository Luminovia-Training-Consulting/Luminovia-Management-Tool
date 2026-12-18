//! Ported from `scripts/organisation-contracts-api-check.mjs`.
//! Exercise company PDFs through real Auth, quarantine, scanner and private Storage.

use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, multipart_body, test_actor_headers, with_api_fixture};
use crate::qa::contracts::ecma_regex_matches;
use crate::qa::db::q;
use crate::qa::util::{accounting_test_pdf, random_uuid};

fn build_http_client() -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder().no_proxy();
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

async fn send_files_raw(
    http: &reqwest::Client,
    url: &str,
    origin: &str,
    who: &TestActor,
    extra_content_type: Option<&str>,
    body: Vec<u8>,
) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
    let mut headers = test_actor_headers(who, origin)?;
    if let Some(ct) = extra_content_type {
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_str(ct)
                .map_err(|err| QaError::new(format!("Invalid Content-Type header: {err}")))?,
        );
    }
    let resp = http
        .post(format!("{url}/functions/v1/files"))
        .headers(headers)
        .timeout(Duration::from_secs(90))
        .body(body)
        .send()
        .await?;
    let status = resp.status().as_u16();
    let resp_headers = resp.headers().clone();
    let resp_bytes = resp.bytes().await?.to_vec();
    Ok((status, resp_headers, resp_bytes))
}

#[allow(clippy::too_many_arguments)]
async fn upload_contract_pdf(
    http: &reqwest::Client,
    url: &str,
    origin: &str,
    who: &TestActor,
    bytes: &[u8],
    name: &str,
    request_id: &str,
    organisation_id: &str,
) -> Result<(u16, Value), QaError> {
    let boundary = format!("----luminovia-org-contract-{}", random_uuid());
    let body = multipart_body(
        &boundary,
        &[
            ("client_id", request_id),
            ("kind", "organisation_contract"),
            ("contract_organisation_id", organisation_id),
        ],
        &[("file", name, "application/pdf", bytes)],
    );
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let (status, _, resp_bytes) =
        send_files_raw(http, url, origin, who, Some(&content_type), body).await?;
    let json_body: Value = serde_json::from_slice(&resp_bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&resp_bytes).into_owned()));
    Ok((status, json_body))
}

async fn download_contract_pdf(
    http: &reqwest::Client,
    url: &str,
    origin: &str,
    who: &TestActor,
    selection: &Value,
) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
    let body = serde_json::to_vec(selection)?;
    send_files_raw(http, url, origin, who, Some("application/json"), body).await
}

#[tokio::test]
async fn api_organisation_contracts() {
    if !qa::require_portal_test_mode("api_organisation_contracts") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("company-contract-manager", "management").await?;
        let admin = fixture.actor("company-contract-admin", "admin").await?;
        let client = fixture.actor("company-contract-client", "client").await?;
        let outsider = fixture
            .actor("company-contract-other-client", "client")
            .await?;

        let company = random_uuid();
        let other_company = random_uuid();

        {
            let fixture_ref = fixture.clone();
            let service = fixture.service.clone();
            let company_c = company.clone();
            let other_company_c = other_company.clone();
            fixture.defer(async move {
                let company_q = q(&company_c);
                let other_q = q(&other_company_c);
                let objects_raw = fixture_ref
                    .sql(&format!(
                        "select coalesce(jsonb_agg(v.object_path),'[]')\n\
                         from private.organisation_contract_files f join public.document_versions v on v.id=f.version_id\n\
                         where f.organisation_id in ({company_q},{other_q})"
                    ))
                    .await?;
                let objects: Vec<String> = serde_json::from_str(&objects_raw)?;
                if !objects.is_empty() {
                    let obj_refs: Vec<&str> = objects.iter().map(String::as_str).collect();
                    for bucket in ["portal-clean", "portal-quarantine"] {
                        checked(
                            service.storage_remove(bucket, &obj_refs).await?,
                            "Remove company contract storage objects",
                        )?;
                    }
                }
                // Only after assertions, remove this disposable company's fictional rows.
                // Restore retention in the same transaction before any other fixture runs.
                fixture_ref
                    .sql(&format!(
                        "begin;\n\
                         alter table private.organisation_contract_files disable trigger retained_organisation_contract_binding;\n\
                         alter table public.documents disable trigger retained_organisation_contract_document;\n\
                         alter table public.document_versions disable trigger retained_organisation_contract_version;\n\
                         create temporary table company_contract_fixture_documents on commit drop as\n\
                           select document_id from private.organisation_contract_files where organisation_id in ({company_q},{other_q});\n\
                         update public.documents set current_version_id=null from company_contract_fixture_documents f where documents.id=f.document_id;\n\
                         delete from public.document_versions using company_contract_fixture_documents f where document_versions.document_id=f.document_id;\n\
                         delete from public.documents using company_contract_fixture_documents f where documents.id=f.document_id;\n\
                         set constraints all immediate;\n\
                         alter table private.organisation_contract_files enable trigger retained_organisation_contract_binding;\n\
                         alter table public.documents enable trigger retained_organisation_contract_document;\n\
                         alter table public.document_versions enable trigger retained_organisation_contract_version;\n\
                         delete from public.client_organisation_memberships where organisation_id in ({company_q},{other_q});\n\
                         delete from public.organisations where id in ({company_q},{other_q});\n\
                         commit;"
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id,name) values\n\
                   ({company_q},'Fictional contracts company'),({other_q},'Fictional other contracts company');\n\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values\n\
                   ({client_q},{company_q}),({outsider_q},{other_q});",
                company_q = q(&company),
                other_q = q(&other_company),
                client_q = q(&client.id),
                outsider_q = q(&outsider.id),
            ))
            .await?;

        let bytes = accounting_test_pdf(Some("Fictional executed company agreement"));
        let name = "Fictional company agreement.pdf";
        let request_id = random_uuid();
        let origin = &fixture.recovery_endpoints.app_origin;
        let http = build_http_client()?;

        let list = |who: &TestActor| {
            let client_handle = who.client.clone();
            let company_id = company.clone();
            async move {
                client_handle
                    .rpc(
                        "organisation_contracts",
                        json!({ "p_organisation_id": company_id }),
                    )
                    .await
            }
        };

        assert_eq!(
            checked(list(&manager).await?, "initial manager list")?,
            json!({ "items": [], "has_more": false, "can_review": true })
        );

        let (member_status, member_payload) = upload_contract_pdf(
            &http,
            &fixture.url,
            origin,
            &client,
            &bytes,
            name,
            &request_id,
            &company,
        )
        .await?;
        assert_eq!(
            member_status, 200,
            "An active company member can upload its own company PDF"
        );
        let member_document = member_payload["document"].clone();
        assert_eq!(member_document["status"], "clean");
        let member_document_id = member_document["id"]
            .as_str()
            .ok_or_else(|| QaError::new("member upload missing document.id"))?
            .to_owned();

        let (cross_tenant_status, _) = upload_contract_pdf(
            &http,
            &fixture.url,
            origin,
            &client,
            &bytes,
            name,
            &request_id,
            &other_company,
        )
        .await?;
        assert_eq!(
            cross_tenant_status, 403,
            "A member cannot upload into another tenant"
        );

        let (outsider_status, _) = upload_contract_pdf(
            &http,
            &fixture.url,
            origin,
            &outsider,
            &bytes,
            name,
            &request_id,
            &other_company,
        )
        .await?;
        assert_eq!(
            outsider_status, 200,
            "A different member can upload to its own company"
        );

        assert_eq!(
            outsider
                .client
                .rpc(
                    "organisation_contracts",
                    json!({ "p_organisation_id": company }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let own_contracts = checked(list(&client).await?, "client own contracts")?;
        assert_eq!(own_contracts["can_review"], false);
        assert_eq!(own_contracts["items"][0]["active"], false);
        assert_eq!(own_contracts["items"][0]["approved"], false);
        assert_eq!(own_contracts["items"][0]["valid_until"], Value::Null);

        let review = |who: &TestActor, approve: bool, until: Option<&str>| {
            let client_handle = who.client.clone();
            let company_id = company.clone();
            let doc_id = member_document_id.clone();
            let valid_until = until.map(str::to_owned);
            async move {
                let mut args = json!({
                    "p_organisation_id": company_id,
                    "p_document_id": doc_id,
                    "p_approved": approve,
                });
                if let Some(u) = valid_until {
                    args["p_valid_until"] = json!(u);
                }
                client_handle.rpc("review_organisation_contract", args).await
            }
        };

        let ready = || {
            let client_handle = client.client.clone();
            let company_id = company.clone();
            async move {
                let orgs = checked(
                    client_handle.rpc_empty("client_organisations").await?,
                    "client_organisations",
                )?;
                let found = orgs
                    .as_array()
                    .and_then(|arr| arr.iter().find(|o| o["id"] == company_id))
                    .ok_or_else(|| QaError::new("company missing from client_organisations"))?;
                found["has_framework_contract"]
                    .as_bool()
                    .ok_or_else(|| QaError::new("has_framework_contract must be bool"))
            }
        };

        assert!(!ready().await?);
        assert_eq!(
            review(&client, true, None).await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            review(&manager, false, Some("2099-12-31"))
                .await?
                .error_code(),
            Some("22023")
        );
        checked(
            review(&manager, true, Some("2099-12-31")).await?,
            "manager approve organisation contract",
        )?;
        assert!(ready().await?);

        let approved = checked(list(&client).await?, "approved contract list")?["items"][0].clone();
        assert_eq!(approved["approved"], true);
        assert_eq!(approved["active"], true);
        assert_eq!(approved["valid_until"], "2099-12-31");

        checked(
            review(&admin, false, None).await?,
            "admin revoke organisation contract approval",
        )?;
        assert!(!ready().await?);

        let (filed_status, filed_payload) = upload_contract_pdf(
            &http,
            &fixture.url,
            origin,
            &manager,
            &bytes,
            name,
            &request_id,
            &company,
        )
        .await?;
        assert_eq!(
            filed_status, 200,
            "Authorised company PDF passed the scanner"
        );
        let document = filed_payload["document"].clone();
        assert_eq!(document["status"], "clean");
        let document_id = document["id"]
            .as_str()
            .ok_or_else(|| QaError::new("staff upload missing document.id"))?
            .to_owned();

        let (replay_status, replay_payload) = upload_contract_pdf(
            &http,
            &fixture.url,
            origin,
            &manager,
            &bytes,
            name,
            &request_id,
            &company,
        )
        .await?;
        assert_eq!(replay_status, 200);
        assert_eq!(replay_payload["document"]["id"], document_id);

        let page = checked(list(&admin).await?, "admin contract list")?;
        assert_eq!(page["can_review"], true);
        assert!(
            ready().await?,
            "Internal staff filing activates planning without exposing the PDF"
        );
        let page_ids: BTreeSet<String> = page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("admin list items must be array"))?
            .iter()
            .map(|item| {
                item["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("contract item missing id"))
                    .map(str::to_owned)
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        assert_eq!(
            page_ids,
            BTreeSet::from([document_id.clone(), member_document_id.clone()])
        );

        let client_items = checked(list(&client).await?, "client list after staff upload")?;
        let client_ids: Vec<String> = client_items["items"]
            .as_array()
            .ok_or_else(|| QaError::new("client list items must be array"))?
            .iter()
            .map(|item| {
                item["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("contract item missing id"))
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(client_ids, vec![member_document_id.clone()]);

        let selection = json!({
            "action": "organisation_contract_download",
            "organisation_id": company,
            "id": document_id,
        });
        let (download_status, download_headers, download_bytes) =
            download_contract_pdf(&http, &fixture.url, origin, &admin, &selection).await?;
        assert_eq!(download_status, 200);
        assert_eq!(
            download_headers
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/pdf")
        );
        let cache_control = download_headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            ecma_regex_matches(r"\bno-store\b", cache_control)?,
            "expected no-store in Cache-Control, got {cache_control:?}"
        );
        assert_eq!(download_bytes, bytes);

        assert_eq!(
            download_contract_pdf(&http, &fixture.url, origin, &client, &selection)
                .await?
                .0,
            403,
            "Staff-filed PDFs stay internal"
        );

        let member_selection = json!({
            "action": "organisation_contract_download",
            "organisation_id": company,
            "id": member_document_id,
        });
        let (member_dl_status, _, member_dl_bytes) =
            download_contract_pdf(&http, &fixture.url, origin, &client, &member_selection).await?;
        assert_eq!(member_dl_status, 200);
        assert_eq!(member_dl_bytes, bytes);

        assert_eq!(
            download_contract_pdf(&http, &fixture.url, origin, &outsider, &member_selection)
                .await?
                .0,
            403
        );

        checked(
            fixture
                .service
                .from("client_organisation_memberships")
                .update(json!({ "removed_at": format_utc_millis(now_ms())? }))
                .eq("organisation_id", &company)
                .eq("user_id", &client.id)
                .filter_null("removed_at")
                .select("user_id")
                .single()
                .execute()
                .await?,
            "revoke client membership",
        )?;

        assert_eq!(
            list(&client).await?.error_code(),
            Some("42501"),
            "Membership revocation blocks the contract list"
        );
        assert_eq!(
            download_contract_pdf(&http, &fixture.url, origin, &client, &member_selection)
                .await?
                .0,
            403,
            "Membership revocation blocks existing downloads"
        );
        assert_eq!(
            upload_contract_pdf(
                &http,
                &fixture.url,
                origin,
                &client,
                &bytes,
                name,
                &request_id,
                &company,
            )
            .await?
            .0,
            403,
            "Membership revocation blocks later uploads"
        );

        let retained_manager_list = checked(
            list(&manager).await?,
            "Internal permissioned staff retain access",
        )?;
        assert_eq!(
            retained_manager_list["items"]
                .as_array()
                .ok_or_else(|| QaError::new("manager list items must be array"))?
                .len(),
            2,
            "Internal permissioned staff retain access"
        );

        println!(
            "PASS company member PDF upload, tenant separation, format validation, retry, listing, download and immediate membership revocation"
        );
        Ok(())
    })
    .await
    .expect("api_organisation_contracts failed");
}
