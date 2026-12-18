//! Ported from `scripts/accounting-api-check.mjs`.
//! Canonical real Auth/REST/Storage acceptance for accounting. Fictional
//! invoice PDFs pass format/content validation; current permissions gate bytes and snapshots.

use std::collections::HashSet;
use std::time::Duration;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, multipart_body, test_actor_headers, with_api_fixture};
use crate::qa::contracts::{ContractValidator, documented_rpc};
use crate::qa::db::q;
use crate::qa::util::{accounting_test_pdf, random_uuid, sha256_hex};

fn resolve_origin() -> Result<String, QaError> {
    let raw = std::env::var("PORTAL_APP_ORIGIN")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("E2E_BASE_URL").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "http://127.0.0.1:5173".to_owned());
    let parsed = url::Url::parse(&raw)
        .map_err(|err| QaError::new(format!("Invalid origin URL {raw}: {err}")))?;
    Ok(parsed.origin().ascii_serialization())
}

fn build_http_client() -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder().no_proxy();
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

#[allow(clippy::too_many_arguments)]
async fn upload_accounting_pdf(
    http: &reqwest::Client,
    base_url: &str,
    origin: &str,
    who: &TestActor,
    kind: &str,
    pdf: &[u8],
) -> Result<Value, QaError> {
    let boundary = format!("----luminovia-accounting-{}", random_uuid());
    let client_id = random_uuid();
    let body_bytes = multipart_body(
        &boundary,
        &[
            ("scope", "personal"),
            ("kind", kind),
            ("client_id", &client_id),
        ],
        &[("file", "Fictional accounting.pdf", "application/pdf", pdf)],
    );
    let mut headers = test_actor_headers(who, origin)?;
    let content_type = format!("multipart/form-data; boundary={boundary}");
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&content_type)
            .map_err(|err| QaError::new(format!("Invalid multipart header: {err}")))?,
    );
    let resp = http
        .post(format!("{base_url}/functions/v1/files"))
        .headers(headers)
        .timeout(Duration::from_secs(90))
        .body(body_bytes)
        .send()
        .await?;
    let status = resp.status().as_u16();
    let resp_bytes = resp.bytes().await?;
    if status != 200 {
        // Keep raw response bodies and private document identifiers out of CI logs.
        let body: Option<Value> = serde_json::from_slice(&resp_bytes).ok();
        let err_str = body
            .as_ref()
            .and_then(|v| v.get("error"))
            .and_then(Value::as_str);
        let reason = match err_str {
            Some("scanner_unavailable" | "upload_failed" | "deletion_unavailable") => {
                err_str.unwrap_or("unrecognized gateway response")
            }
            _ => "unrecognized gateway response",
        };
        assert_eq!(status, 200, "Accounting PDF upload: {reason}");
    }
    let body: Value = serde_json::from_slice(&resp_bytes)?;
    assert_eq!(body["document"]["status"], "clean");
    Ok(body["document"].clone())
}

async fn download_accounting_pdf(
    http: &reqwest::Client,
    base_url: &str,
    origin: &str,
    who: &TestActor,
    doc: &Value,
    retained_headers: Option<&HeaderMap>,
) -> Result<(u16, Vec<u8>), QaError> {
    let mut headers = match retained_headers {
        Some(h) => h.clone(),
        None => test_actor_headers(who, origin)?,
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let payload = json!({
        "action": "download",
        "id": doc["id"],
        "version_id": doc["current_version_id"],
    });
    let resp = http
        .post(format!("{base_url}/functions/v1/files"))
        .headers(headers)
        .timeout(Duration::from_secs(30))
        .json(&payload)
        .send()
        .await?;
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await?.to_vec();
    Ok((status, bytes))
}

async fn retained_rpc_call(
    http: &reqwest::Client,
    base_url: &str,
    retained_headers: &HeaderMap,
    name: &str,
    args: &Value,
) -> Result<(u16, Vec<u8>), QaError> {
    let mut headers = retained_headers.clone();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let resp = http
        .post(format!("{base_url}/rest/v1/rpc/{name}"))
        .headers(headers)
        .timeout(Duration::from_secs(30))
        .json(args)
        .send()
        .await?;
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await?.to_vec();
    Ok((status, bytes))
}

async fn deny_retained_rpc(
    http: &reqwest::Client,
    base_url: &str,
    retained_headers: &HeaderMap,
    name: &str,
    args: &Value,
) -> Result<(), QaError> {
    let (status, bytes) = retained_rpc_call(http, base_url, retained_headers, name, args).await?;
    assert_eq!(status, 403, "Retained token denied for {name}");
    let body: Value = serde_json::from_slice(&bytes)?;
    ContractValidator::portal().validate_rpc_response(name, 403, &body)?;
    assert_eq!(
        body["code"], "42501",
        "Current authority required for {name}"
    );
    Ok(())
}

#[tokio::test]
async fn api_accounting() {
    if !qa::require_portal_test_mode("api_accounting") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("accounting-teacher", "lecturer").await?;
        let peer = fixture.actor("accounting-peer", "lecturer").await?;
        let owner = fixture.actor("accounting-owner", "admin").await?;
        let manager = fixture.actor("accounting-manager", "management").await?;
        let customer = fixture.actor("accounting-customer", "client").await?;
        let outsider = fixture.actor("accounting-outsider", "client").await?;

        let users = [
            &teacher.id,
            &peer.id,
            &owner.id,
            &manager.id,
            &customer.id,
            &outsider.id,
        ]
        .into_iter()
        .map(|id| q(id))
        .collect::<Vec<_>>()
        .join(",");

        let org = random_uuid();
        let foreign_org = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();

        {
            let service = fixture.service.clone();
            let fixture_ref = fixture.clone();
            let teacher_id = teacher.id.clone();
            let owner_id = owner.id.clone();
            let users = users.clone();
            let org = org.clone();
            let foreign_org = foreign_org.clone();
            let claim = claim.clone();
            let session = session.clone();
            let job = job.clone();

            fixture.defer(async move {
                let docs = checked(
                    service
                        .from("documents")
                        .select("id")
                        .in_list("owner_id", &[&teacher_id, &owner_id])
                        .execute()
                        .await?,
                    "Find accounting fixture documents",
                )?;
                let doc_ids: Vec<String> = docs
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d.get("id").and_then(Value::as_str).map(str::to_owned))
                    .collect();
                if !doc_ids.is_empty() {
                    let doc_id_refs: Vec<&str> = doc_ids.iter().map(String::as_str).collect();
                    let versions = checked(
                        service
                            .from("document_versions")
                            .select("object_path")
                            .in_list("document_id", &doc_id_refs)
                            .execute()
                            .await?,
                        "Find accounting fixture document versions",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| {
                            v.get("object_path")
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                        })
                        .collect();
                    if !paths.is_empty() {
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        for bucket in ["portal-clean", "portal-quarantine"] {
                            checked(
                                service.storage_remove(bucket, &path_refs).await?,
                                "Remove accounting fixture storage objects",
                            )?;
                        }
                    }
                }
                // Guarded canonical disposable fixture only: remove exact immutable UUIDs
                // transactionally without changing trigger definitions or product grants.
                fixture_ref
                    .sql(&format!(
                        "begin;set local session_replication_role=replica;\n\
   delete from private.company_course_webhook_deliveries where subscription_id in (\n\
     select subscription.id from private.company_course_webhooks subscription\n\
     join private.company_integration_keys key on key.id=subscription.integration_id\n\
     where key.organisation_id in ({org_q},{foreign_q})\n\
   );\n\
   delete from private.company_course_webhooks where integration_id in (\n\
     select id from private.company_integration_keys where organisation_id in ({org_q},{foreign_q})\n\
   );\n\
   delete from private.company_integration_keys where organisation_id in ({org_q},{foreign_q});\n\
   delete from private.accounting_operations where actor_id in({users});delete from private.accounting_exports where actor_id in({users});\n\
   delete from private.accounting_customer_refunds where invoice_id in(select id from private.accounting_customer_invoices where registered_by in({users}));\n\
   delete from private.accounting_customer_credit_applications where invoice_id in(select id from private.accounting_customer_invoices where registered_by in({users}));\n\
   delete from private.accounting_customer_credit_notes where invoice_id in(select id from private.accounting_customer_invoices where registered_by in({users}));\n\
   delete from private.accounting_customer_payments where invoice_id in(select id from private.accounting_customer_invoices where registered_by in({users}));\n\
   delete from private.accounting_customer_items where invoice_id in(select id from private.accounting_customer_invoices where registered_by in({users}));\n\
   delete from private.accounting_customer_invoices where registered_by in({users});\n\
   delete from public.payment_records where invoice_id in(select id from public.invoices where user_id in({users}));delete from public.invoice_items where invoice_id in(select id from public.invoices where user_id in({users}));delete from public.invoices where user_id in({users});\n\
   delete from public.assignment_sessions where claim_id={claim_q};delete from public.job_sessions where id={session_q};delete from private.claim_revenue_ledger where claim_id={claim_q};delete from public.job_claims where id={claim_q};delete from public.jobs where id={job_q};\n\
   delete from public.client_organisation_memberships where user_id in({users});delete from public.organisations where id in({org_q},{foreign_q});\n\
   delete from public.document_versions where document_id in(select id from public.documents where owner_id in({users}));delete from public.documents where owner_id in({users});delete from public.notifications where user_id in({users});commit;",
                        org_q = q(&org),
                        foreign_q = q(&foreign_org),
                        claim_q = q(&claim),
                        session_q = q(&session),
                        job_q = q(&job),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id,name) values({org_q},'Fictional accounting API customer'),({foreign_q},'Fictional isolated API customer');insert into public.client_organisation_memberships(user_id,organisation_id) values({cust_q},{org_q}),({out_q},{foreign_q});\n  insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({job_q},'Fictional accounting API course','Fictional accounting API customer','online','filled',100.01,100.01,'AUD','fixed_total','Fictional immutable agreement');\n  insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values({claim_q},{job_q},{teach_q},{idem_q},100.01,100.01,'AUD','fixed_total','Fictional immutable agreement',1);\n  insert into public.job_sessions(id,job_id,starts_at,ends_at) values({session_q},{job_q},'2001-01-01T09:00:00Z','2001-01-01T11:00:00Z');\n  insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({session_q},{claim_q},{teach_q},'2001-01-01T09:00:00Z','2001-01-01T11:00:00Z');\n  insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency) values({claim_q},{job_q},{org_q},{teach_q},200.03,200.03,50,100.02,100.01,100.01,'AUD');",
                org_q = q(&org),
                foreign_q = q(&foreign_org),
                cust_q = q(&customer.id),
                out_q = q(&outsider.id),
                job_q = q(&job),
                claim_q = q(&claim),
                teach_q = q(&teacher.id),
                idem_q = q(&random_uuid()),
                session_q = q(&session),
            ))
            .await?;

        let origin = resolve_origin()?;
        let http = build_http_client()?;
        let bytes = accounting_test_pdf(None);

        let lecturer_doc =
            upload_accounting_pdf(&http, &fixture.url, &origin, &teacher, "invoice", &bytes)
                .await?;
        let lecturer_invoice = checked(
            teacher
                .client
                .rpc(
                    "submit_invoice",
                    json!({
                        "p_number": "=FICTIONAL-API",
                        "p_claim_ids": [claim],
                        "p_document_version_id": lecturer_doc["current_version_id"],
                        "p_issued_on": "2001-01-01",
                        "p_due_on": "2001-02-01",
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "submit_invoice",
        )?;
        let lecturer_invoice_id = lecturer_invoice
            .as_str()
            .ok_or_else(|| QaError::new("submit_invoice must return invoice UUID string"))?
            .to_owned();

        let args = json!({
            "p_source": "own",
            "p_invoice_ids": [lecturer_invoice_id],
            "p_request_id": random_uuid(),
        });
        let first = documented_rpc(
            &teacher.client,
            "create_accounting_export",
            args.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(first["invoices"][0]["recorded_total"], "100.01");
        assert_eq!(first["invoices"][0]["currency"], "AUD");
        assert_eq!(first["invoices"][0]["tax"]["vat_amount"], Value::Null);
        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("create_accounting_export", args.clone())
                    .await?,
                "idempotent create_accounting_export",
            )?,
            first
        );
        assert_eq!(
            documented_rpc(
                &teacher.client,
                "accounting_export",
                json!({ "p_id": first["id"] }),
                200,
                None,
            )
            .await?,
            first
        );
        assert_eq!(
            peer.client
                .rpc("accounting_export", json!({ "p_id": first["id"] }))
                .await?
                .error_code(),
            Some("42501")
        );

        let customer_doc =
            upload_accounting_pdf(&http, &fixture.url, &origin, &owner, "material", &bytes)
                .await?;
        let personal_doc =
            upload_accounting_pdf(&http, &fixture.url, &origin, &owner, "material", &bytes)
                .await?;

        let payload = json!({
            "claim_ids": [claim],
            "number": "FICTIONAL-CUSTOMER-API",
            "issued_on": "2001-01-01",
            "due_on": "2001-02-01",
            "currency": "AUD",
            "total_amount": "200.03",
            "document_version_id": customer_doc["current_version_id"],
            "difference_reason": "",
        });
        let registration_args = json!({
            "p_payload": payload,
            "p_request_id": random_uuid(),
        });

        let evidence_sql = format!(
            "select jsonb_build_object(\n\
      'customer_invoices',(select jsonb_agg(to_jsonb(i)order by i.id)from private.accounting_customer_invoices i where registered_by in({users})),\n\
      'customer_items',(select jsonb_agg(to_jsonb(x)order by x.claim_id)from private.accounting_customer_items x join private.accounting_customer_invoices i on i.id=x.invoice_id where i.registered_by in({users})),\n\
      'customer_payments',(select jsonb_agg(to_jsonb(p)order by p.id)from private.accounting_customer_payments p join private.accounting_customer_invoices i on i.id=p.invoice_id where i.registered_by in({users})),\n\
      'exports',(select jsonb_agg(to_jsonb(e)order by e.id)from private.accounting_exports e where actor_id in({users})),\n\
      'operations',(select jsonb_agg(to_jsonb(o)order by o.actor_id,o.request_id)from private.accounting_operations o where actor_id in({users})),\n\
      'documents',(select jsonb_agg(to_jsonb(d)order by d.id)from public.documents d where owner_id in({users})),\n\
      'versions',(select jsonb_agg(to_jsonb(v)order by v.id)from public.document_versions v join public.documents d on d.id=v.document_id where d.owner_id in({users})),\n\
      'claim',(select to_jsonb(c)from public.job_claims c where id={claim_q}),\n\
      'revenue',(select to_jsonb(l)from private.claim_revenue_ledger l where claim_id={claim_q}),\n\
      'lecturer_invoice',(select to_jsonb(i)from public.invoices i where id={inv_q}),\n\
      'audit',(select jsonb_agg(to_jsonb(a)order by a.id)from public.audit_events a where actor_id in({users})and action like 'accounting.%'))",
            claim_q = q(&claim),
            inv_q = q(&lecturer_invoice_id),
        );

        let before_denied = fixture.sql(&evidence_sql).await?;
        let customer_claims = documented_rpc(
            &owner.client,
            "accounting_customer_claims",
            json!({}),
            200,
            None,
        )
        .await?;
        assert!(
            customer_claims
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| row["claim_id"] == claim))
        );
        assert_eq!(
            manager
                .client
                .rpc_empty("accounting_customer_claims")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc("accounting_invoices", json!({ "p_source": "lecturer_all" }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc("register_customer_invoice", registration_args.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc(
                    "create_accounting_export",
                    json!({
                        "p_source": "lecturer_all",
                        "p_invoice_ids": [lecturer_invoice_id],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(fixture.sql(&evidence_sql).await?, before_denied);

        let expires_at = format_utc_millis(now_ms() + 3_600_000)?;
        let key = checked(
            owner
                .client
                .rpc(
                    "issue_company_integration_key",
                    json!({
                        "p_organisation_id": org,
                        "p_label": "Fictional accounting event key",
                        "p_expires_at": expires_at,
                        "p_rotate_id": Value::Null,
                        "p_expected_version": Value::Null,
                    }),
                )
                .await?,
            "Issue fictional webhook integration key",
        )?;
        let foreign_key = checked(
            owner
                .client
                .rpc(
                    "issue_company_integration_key",
                    json!({
                        "p_organisation_id": foreign_org,
                        "p_label": "Fictional accounting event key",
                        "p_expires_at": expires_at,
                        "p_rotate_id": Value::Null,
                        "p_expected_version": Value::Null,
                    }),
                )
                .await?,
            "Issue fictional webhook integration key",
        )?;

        let webhook = json!({
            "p_organisation": org,
            "p_integration": key["id"],
            "p_destination": "fictional-accounting-events",
        });

        documented_rpc(
            &manager.client,
            "company_accounting_webhook_subscribe",
            webhook.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &customer.client,
            "company_accounting_webhook_subscribe",
            webhook.clone(),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            json!({
                "p_organisation": org,
                "p_integration": foreign_key["id"],
                "p_destination": "fictional-accounting-events",
            }),
            403,
            Some("42501"),
        )
        .await?;
        documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            json!({
                "p_organisation": org,
                "p_integration": key["id"],
                "p_destination": "not an alias",
            }),
            400,
            Some("22023"),
        )
        .await?;
        let subscription = documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            webhook.clone(),
            200,
            None,
        )
        .await?;
        documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            webhook.clone(),
            409,
            Some("23505"),
        )
        .await?;
        let foreign_subscription = documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            json!({
                "p_organisation": foreign_org,
                "p_integration": foreign_key["id"],
                "p_destination": "fictional-accounting-events",
            }),
            200,
            None,
        )
        .await?;
        let course_subscription = documented_rpc(
            &owner.client,
            "company_course_webhook_subscribe",
            json!({
                "p_organisation": org,
                "p_integration": key["id"],
                "p_destination": "fictional-course-events",
                "p_premium_events": false,
            }),
            200,
            None,
        )
        .await?;

        let (personal_status, personal_bytes) =
            download_accounting_pdf(&http, &fixture.url, &origin, &owner, &personal_doc, None)
                .await?;
        assert_eq!(personal_status, 200);
        assert_eq!(personal_bytes, bytes);

        let (mgr_dl_status, _) =
            download_accounting_pdf(&http, &fixture.url, &origin, &manager, &customer_doc, None)
                .await?;
        assert_eq!(mgr_dl_status, 403);
        assert_eq!(
            manager
                .client
                .rpc(
                    "register_customer_invoice",
                    json!({
                        "p_payload": payload,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let registered = documented_rpc(
            &owner.client,
            "register_customer_invoice",
            registration_args.clone(),
            200,
            None,
        )
        .await?;
        let invoice = registered["id"]
            .as_str()
            .ok_or_else(|| QaError::new("register_customer_invoice must return id"))?
            .to_owned();

        let (mgr_dl_after, _) =
            download_accounting_pdf(&http, &fixture.url, &origin, &manager, &customer_doc, None)
                .await?;
        assert_eq!(mgr_dl_after, 403);

        let (cust_dl_status, cust_dl_bytes) =
            download_accounting_pdf(&http, &fixture.url, &origin, &customer, &customer_doc, None)
                .await?;
        assert_eq!(cust_dl_status, 200);
        assert_eq!(sha256_hex(&cust_dl_bytes), sha256_hex(&bytes));

        let payment_args = json!({
            "p_invoice_id": invoice,
            "p_amount": "33.34",
            "p_paid_at": "2001-01-02T12:00:00Z",
            "p_reference": "Fictional recorded payment",
            "p_request_id": random_uuid(),
        });
        let paid = documented_rpc(
            &owner.client,
            "record_customer_invoice_payment",
            payment_args.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            checked(
                owner
                    .client
                    .rpc("record_customer_invoice_payment", payment_args.clone())
                    .await?,
                "idempotent record_customer_invoice_payment",
            )?,
            paid
        );

        let exported = documented_rpc(
            &customer.client,
            "create_accounting_export",
            json!({
                "p_source": "customer",
                "p_invoice_ids": [invoice],
                "p_request_id": random_uuid(),
            }),
            200,
            None,
        )
        .await?;
        assert_eq!(exported["invoices"][0]["paid_total"], "33.34");
        assert_eq!(exported["invoices"][0]["outstanding_total"], "166.69");
        assert_eq!(exported["invoices"][0]["accepted_charge_total"], Value::Null);
        assert_eq!(
            exported["invoices"][0]["assignments"][0]["claim_id"],
            Value::Null
        );

        let reversal_args = json!({
            "p_invoice_id": invoice,
            "p_payment_id": paid["id"],
            "p_reason": "Fictional duplicate receipt",
            "p_request_id": random_uuid(),
        });
        let reversal = documented_rpc(
            &owner.client,
            "reverse_customer_invoice_payment",
            reversal_args.clone(),
            200,
            None,
        )
        .await?;
        assert_ne!(reversal["id"], paid["id"]);
        assert_eq!(
            documented_rpc(
                &owner.client,
                "reverse_customer_invoice_payment",
                reversal_args.clone(),
                200,
                None,
            )
            .await?,
            reversal
        );

        let customer_page = documented_rpc(
            &customer.client,
            "accounting_invoices",
            json!({ "p_source": "customer" }),
            200,
            None,
        )
        .await?;
        let reversed_invoice = customer_page["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"] == invoice))
            .ok_or_else(|| QaError::new("Expected reversed invoice in customer accounting page"))?;
        assert_eq!(reversed_invoice["paid_total"], "0.00");
        assert_eq!(reversed_invoice["status"], "registered");
        let reversal_entry = reversed_invoice["payments"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["id"] == reversal["id"]))
            .ok_or_else(|| QaError::new("Expected reversal entry in invoice payments"))?;
        assert_eq!(reversal_entry["reverses_id"], paid["id"]);
        assert_eq!(
            documented_rpc(
                &customer.client,
                "accounting_export",
                json!({ "p_id": exported["id"] }),
                200,
                None,
            )
            .await?,
            exported
        );

        let mut credit_bytes = bytes.clone();
        credit_bytes.extend_from_slice(b"% Fictional distinct credit note\n");
        let credit_doc = upload_accounting_pdf(
            &http,
            &fixture.url,
            &origin,
            &owner,
            "material",
            &credit_bytes,
        )
        .await?;
        let credit_payload = json!({
            "reference": "Fictional-API-CREDIT",
            "issued_on": "2001-01-02",
            "currency": "AUD",
            "amount": "70.03",
            "reason": "Fictional credit for a reviewed charge",
            "document_version_id": credit_doc["current_version_id"],
            "issued_and_reviewed": true,
        });
        let credit_args = json!({
            "p_invoice_id": invoice,
            "p_payload": credit_payload,
            "p_request_id": random_uuid(),
        });
        documented_rpc(
            &manager.client,
            "register_customer_credit_note",
            credit_args.clone(),
            403,
            Some("42501"),
        )
        .await?;
        let mut eur_credit_payload = credit_payload.clone();
        eur_credit_payload["currency"] = json!("EUR");
        documented_rpc(
            &owner.client,
            "register_customer_credit_note",
            json!({
                "p_invoice_id": invoice,
                "p_payload": eur_credit_payload,
                "p_request_id": credit_args["p_request_id"],
            }),
            400,
            Some("22023"),
        )
        .await?;
        let credit = documented_rpc(
            &owner.client,
            "register_customer_credit_note",
            credit_args,
            200,
            None,
        )
        .await?;

        let application_args = json!({
            "p_invoice_id": invoice,
            "p_credit_note_id": credit["id"],
            "p_reason": "Fictional credit applied to original invoice",
            "p_request_id": random_uuid(),
        });
        let application = documented_rpc(
            &owner.client,
            "apply_customer_invoice_credit_note",
            application_args.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &owner.client,
                "apply_customer_invoice_credit_note",
                application_args.clone(),
                200,
                None,
            )
            .await?,
            application
        );
        documented_rpc(
            &owner.client,
            "apply_customer_invoice_credit_note",
            json!({
                "p_invoice_id": invoice,
                "p_credit_note_id": credit["id"],
                "p_reason": "Fictional credit applied to original invoice",
                "p_request_id": random_uuid(),
            }),
            409,
            Some("PT409"),
        )
        .await?;

        let receipt = documented_rpc(
            &owner.client,
            "record_customer_invoice_payment",
            json!({
                "p_invoice_id": invoice,
                "p_amount": "160.00",
                "p_paid_at": "2001-01-02T12:00:00Z",
                "p_reference": "Fictional new receipt",
                "p_request_id": random_uuid(),
            }),
            200,
            None,
        )
        .await?;

        let now_epoch_ms = now_ms();
        let now_iso = format_utc_millis(now_epoch_ms)?;
        let refund_args = json!({
            "p_invoice_id": invoice,
            "p_amount": "30.00",
            "p_refunded_at": now_iso,
            "p_reference": "=Fictional reviewed transfer",
            "p_request_id": random_uuid(),
        });
        documented_rpc(
            &customer.client,
            "record_customer_invoice_refund",
            refund_args.clone(),
            403,
            Some("42501"),
        )
        .await?;
        let mut over_refund_args = refund_args.clone();
        over_refund_args["p_amount"] = json!("30.01");
        documented_rpc(
            &owner.client,
            "record_customer_invoice_refund",
            over_refund_args,
            409,
            Some("PT409"),
        )
        .await?;
        let refund = documented_rpc(
            &owner.client,
            "record_customer_invoice_refund",
            refund_args.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(
            documented_rpc(
                &owner.client,
                "record_customer_invoice_refund",
                refund_args,
                200,
                None,
            )
            .await?,
            refund
        );

        let customer_settlement = documented_rpc(
            &customer.client,
            "accounting_customer_settlement",
            json!({ "p_invoice_id": invoice }),
            200,
            None,
        )
        .await?;
        assert_eq!(customer_settlement["net_total"], "130.00");
        assert_eq!(customer_settlement["refunded_total"], "30.00");
        assert_eq!(customer_settlement["refunds"], Value::Null);
        assert_eq!(customer_settlement["credit_applications"], Value::Null);

        documented_rpc(
            &outsider.client,
            "accounting_customer_settlement",
            json!({ "p_invoice_id": invoice }),
            403,
            Some("42501"),
        )
        .await?;

        let reverse_credit = json!({
            "p_invoice_id": invoice,
            "p_application_id": application["id"],
            "p_reason": "Fictional correction of the credit application",
            "p_request_id": random_uuid(),
        });
        documented_rpc(
            &owner.client,
            "reverse_customer_invoice_credit_note",
            reverse_credit.clone(),
            409,
            Some("PT409"),
        )
        .await?;
        documented_rpc(
            &owner.client,
            "reverse_customer_invoice_payment",
            json!({
                "p_invoice_id": invoice,
                "p_payment_id": receipt["id"],
                "p_reason": "Fictional duplicate receipt",
                "p_request_id": random_uuid(),
            }),
            409,
            Some("PT409"),
        )
        .await?;
        let refund_reversal = documented_rpc(
            &owner.client,
            "reverse_customer_invoice_refund",
            json!({
                "p_invoice_id": invoice,
                "p_refund_id": refund["id"],
                "p_reason": "Fictional correction of the refund record",
                "p_request_id": random_uuid(),
            }),
            200,
            None,
        )
        .await?;
        let credit_reversal = documented_rpc(
            &owner.client,
            "reverse_customer_invoice_credit_note",
            reverse_credit,
            200,
            None,
        )
        .await?;

        let date_offset = |days: i64| -> Result<String, QaError> {
            Ok(format_utc_millis(now_epoch_ms + days * 86_400_000)?[..10].to_owned())
        };
        let from_date = date_offset(-1)?;
        let to_date = date_offset(1)?;
        let journal_date_range = json!({ "p_from": from_date, "p_to": to_date });
        let journal = documented_rpc(
            &owner.client,
            "accounting_settlement_journal",
            journal_date_range.clone(),
            200,
            None,
        )
        .await?;
        let journal_items = journal["items"]
            .as_array()
            .ok_or_else(|| QaError::new("accounting_settlement_journal items must be array"))?;
        for (entry, original, amount) in [
            (&application, Value::Null, "70.03"),
            (&credit_reversal, application["id"].clone(), "70.03"),
            (&refund, Value::Null, "30.00"),
            (&refund_reversal, refund["id"].clone(), "30.00"),
        ] {
            let row = journal_items
                .iter()
                .find(|item| item["id"] == entry["id"])
                .expect("Expected an exact settlement journal entry");
            assert_eq!(row["reverses_id"], original);
            assert_eq!(row["amount"], amount);
            assert_eq!(row["currency"], "AUD");
        }
        let net_journal = documented_rpc(
            &manager.client,
            "accounting_settlement_journal",
            journal_date_range.clone(),
            200,
            None,
        )
        .await?;
        assert_eq!(journal["scopes"], json!(["customer", "lecturer"]));
        assert_eq!(net_journal["scopes"], json!(["lecturer"]));
        assert!(
            net_journal["items"]
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item["kind"] == "lecturer_repayment"))
        );

        for who in [&customer, &outsider, &teacher] {
            documented_rpc(
                &who.client,
                "accounting_settlement_journal",
                journal_date_range.clone(),
                403,
                Some("42501"),
            )
            .await?;
        }
        documented_rpc(
            &owner.client,
            "accounting_settlement_journal",
            json!({
                "p_from": "2001-01-01",
                "p_to": to_date,
            }),
            400,
            Some("22023"),
        )
        .await?;
        documented_rpc(
            &owner.client,
            "accounting_settlement_journal",
            json!({
                "p_from": "not-a-date",
                "p_to": to_date,
            }),
            400,
            Some("22007"),
        )
        .await?;
        documented_rpc(
            &owner.client,
            "accounting_settlement_journal",
            json!({
                "p_from": from_date,
            }),
            404,
            Some("PGRST202"),
        )
        .await?;

        let legacy_snapshot = documented_rpc(
            &customer.client,
            "accounting_export",
            json!({ "p_id": exported["id"] }),
            200,
            None,
        )
        .await?;
        assert_eq!(legacy_snapshot, exported);

        let sub_id = subscription["id"]
            .as_str()
            .ok_or_else(|| QaError::new("subscription missing id"))?;
        let foreign_sub_id = foreign_subscription["id"]
            .as_str()
            .ok_or_else(|| QaError::new("foreign subscription missing id"))?;
        let course_sub_id = course_subscription["id"]
            .as_str()
            .ok_or_else(|| QaError::new("course subscription missing id"))?;

        let queued_raw = fixture
            .sql(&format!(
                "select coalesce(jsonb_agg(\n\
    jsonb_build_object('subscription',subscription_id,'id',event_id,'type',event_type,'invoice',invoice_id)\n\
    order by event_type,event_id),'[]') from private.company_course_webhook_deliveries\n\
    where subscription_id in ({},{},{})",
                q(sub_id),
                q(foreign_sub_id),
                q(course_sub_id),
            ))
            .await?;
        let queued: Vec<Value> = serde_json::from_str(&queued_raw)?;
        let queued_types: Vec<&str> = queued
            .iter()
            .filter_map(|row| row["type"].as_str())
            .collect();
        assert_eq!(
            queued_types,
            vec![
                "credit_note.applied",
                "credit_note.reversed",
                "invoice.registered",
                "payment.recorded",
                "payment.recorded",
                "payment.reversed",
                "refund.recorded",
                "refund.reversed",
            ]
        );
        let unique_event_ids: HashSet<&str> =
            queued.iter().filter_map(|row| row["id"].as_str()).collect();
        assert_eq!(unique_event_ids.len(), queued.len());
        assert!(
            queued
                .iter()
                .all(|row| row["subscription"] == subscription["id"] && row["invoice"] == invoice)
        );

        for suffix in ["a", "b", "c"] {
            documented_rpc(
                &owner.client,
                "company_course_webhook_subscribe",
                json!({
                    "p_organisation": org,
                    "p_integration": key["id"],
                    "p_destination": format!("fictional-course-{suffix}"),
                    "p_premium_events": false,
                }),
                200,
                None,
            )
            .await?;
        }
        documented_rpc(
            &owner.client,
            "company_accounting_webhook_subscribe",
            json!({
                "p_organisation": org,
                "p_integration": key["id"],
                "p_destination": "fictional-over-budget",
            }),
            429,
            Some("PT429"),
        )
        .await?;

        assert_eq!(
            outsider
                .client
                .rpc(
                    "create_accounting_export",
                    json!({
                        "p_source": "customer",
                        "p_invoice_ids": [invoice],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let removed_at = format_utc_millis(now_ms())?;
        checked(
            fixture
                .service
                .from("client_organisation_memberships")
                .update(json!({ "removed_at": removed_at }))
                .eq("user_id", &customer.id)
                .execute()
                .await?,
            "Remove customer membership",
        )?;
        assert_eq!(
            customer
                .client
                .rpc("accounting_export", json!({ "p_id": exported["id"] }))
                .await?
                .error_code(),
            Some("42501")
        );
        let (cust_dl_after_removal, _) =
            download_accounting_pdf(&http, &fixture.url, &origin, &customer, &customer_doc, None)
                .await?;
        assert_eq!(cust_dl_after_removal, 403);

        let gross_export_args = json!({
            "p_source": "customer",
            "p_invoice_ids": [invoice],
            "p_request_id": random_uuid(),
        });
        let gross_export = checked(
            owner
                .client
                .rpc("create_accounting_export", gross_export_args.clone())
                .await?,
            "Create gross customer accounting export",
        )?;
        assert_eq!(gross_export["invoices"][0]["accepted_charge_total"], "200.03");
        assert_eq!(gross_export["invoices"][0]["assignments"][0]["claim_id"], claim);
        let gross_export_id = gross_export["id"]
            .as_str()
            .ok_or_else(|| QaError::new("gross export missing id"))?;
        assert_eq!(
            fixture
                .sql(&format!(
                    "select requires_gross from private.accounting_exports where id={}",
                    q(gross_export_id)
                ))
                .await?,
            "t"
        );

        // Retain the exact previously authorised native password-authenticated bearer. Neither a
        // refresh nor fabricated JWT claims participate in the post-downgrade calls.
        let retained_owner_headers = test_actor_headers(&owner, &origin)?;
        let (gross_before_status, gross_before_bytes) = retained_rpc_call(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "accounting_export",
            &json!({ "p_id": gross_export["id"] }),
        )
        .await?;
        assert_eq!(gross_before_status, 200);
        let gross_before_json: Value = serde_json::from_slice(&gross_before_bytes)?;
        assert_eq!(gross_before_json, gross_export);

        let (pdf_before_status, pdf_before_bytes) = download_accounting_pdf(
            &http,
            &fixture.url,
            &origin,
            &owner,
            &customer_doc,
            Some(&retained_owner_headers),
        )
        .await?;
        assert_eq!(pdf_before_status, 200);
        assert_eq!(pdf_before_bytes, bytes);

        // The public role API denies peer reassignment. The owned fixture models
        // a trusted role update while HTTP keeps exactly the same token.
        fixture
            .sql(&format!(
                "begin;\n\
    select 1 from public.profiles where id={owner_q} for update;\n\
    delete from public.user_roles where user_id={owner_q} and role='admin';\n\
    insert into public.user_roles(user_id,role) values({owner_q},'management');\n\
    commit;",
                owner_q = q(&owner.id),
            ))
            .await?;
        let before_revoked = fixture.sql(&evidence_sql).await?;

        deny_retained_rpc(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "accounting_export",
            &json!({ "p_id": gross_export["id"] }),
        )
        .await?;
        deny_retained_rpc(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "create_accounting_export",
            &gross_export_args,
        )
        .await?;
        deny_retained_rpc(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "register_customer_invoice",
            &registration_args,
        )
        .await?;
        deny_retained_rpc(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "record_customer_invoice_payment",
            &payment_args,
        )
        .await?;

        let (downgraded_journal_status, downgraded_journal_bytes) = retained_rpc_call(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "accounting_settlement_journal",
            &journal_date_range,
        )
        .await?;
        assert_eq!(downgraded_journal_status, 200);
        let downgraded: Value = serde_json::from_slice(&downgraded_journal_bytes)?;
        assert_eq!(downgraded["scopes"], json!(["lecturer"]));
        assert!(
            downgraded["items"]
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item["kind"] == "lecturer_repayment"))
        );

        let (downgraded_webhook_status, downgraded_webhook_bytes) = retained_rpc_call(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "company_accounting_webhook_subscribe",
            &webhook,
        )
        .await?;
        assert_eq!(downgraded_webhook_status, 403);
        let downgraded_webhook_json: Value = serde_json::from_slice(&downgraded_webhook_bytes)?;
        assert_eq!(downgraded_webhook_json["code"], "42501");

        let (pdf_after_status, _) = download_accounting_pdf(
            &http,
            &fixture.url,
            &origin,
            &owner,
            &customer_doc,
            Some(&retained_owner_headers),
        )
        .await?;
        assert_eq!(
            pdf_after_status, 403,
            "The original uploader's retained password-authenticated token cannot read its dedicated customer PDF after gross-role loss"
        );

        let customer_doc_id = customer_doc["id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer_doc missing id"))?;
        let customer_version_id = customer_doc["current_version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer_doc missing current_version_id"))?;
        for (table, id) in [
            ("documents", customer_doc_id),
            ("document_versions", customer_version_id),
        ] {
            let resp = http
                .request(
                    Method::GET,
                    format!("{}/rest/v1/{table}?select=id&id=eq.{id}", fixture.url),
                )
                .headers(retained_owner_headers.clone())
                .timeout(Duration::from_secs(30))
                .send()
                .await?;
            assert_eq!(resp.status().as_u16(), 200);
            let rows: Value = resp.json().await?;
            assert_eq!(
                rows,
                json!([]),
                "The dedicated customer document/version metadata must also be redacted"
            );
        }

        assert_eq!(
            fixture.sql(&evidence_sql).await?,
            before_revoked,
            "Denied retained-token reads and receipt replays must not change accounting evidence"
        );

        let (remaining_status, remaining_bytes) = retained_rpc_call(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "accounting_access",
            &json!({}),
        )
        .await?;
        assert_eq!(remaining_status, 200);
        let access: Value = serde_json::from_slice(&remaining_bytes)?;
        ContractValidator::portal().validate_rpc_response("accounting_access", 200, &access)?;
        assert_eq!(access["can_manage_customer_invoices"], false);
        assert_eq!(access["can_export_all_lecturers"], true);

        let (net_read_status, net_read_bytes) = retained_rpc_call(
            &http,
            &fixture.url,
            &retained_owner_headers,
            "accounting_invoices",
            &json!({ "p_source": "lecturer_all" }),
        )
        .await?;
        assert_eq!(net_read_status, 200);
        let net_read_json: Value = serde_json::from_slice(&net_read_bytes)?;
        assert!(
            net_read_json["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["id"] == lecturer_invoice_id)),
            "The same retained token keeps unrelated net-finance read access"
        );

        let (personal_after_status, personal_after_bytes) = download_accounting_pdf(
            &http,
            &fixture.url,
            &origin,
            &owner,
            &personal_doc,
            Some(&retained_owner_headers),
        )
        .await?;
        assert_eq!(personal_after_status, 200);
        assert_eq!(
            personal_after_bytes, bytes,
            "The same retained token still authorizes the actor's ordinary personal PDF"
        );

        println!(
            "PASS actual Auth/REST, current-role read/write denial without side effects, format-validated PDF bytes, original-currency snapshots/retry/foreign isolation, current membership and retained-token gross-role revocation with preserved net-finance/personal access."
        );
        Ok(())
    })
    .await
    .expect("api_accounting failed");
}
