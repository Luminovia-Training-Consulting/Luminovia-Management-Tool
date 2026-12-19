//! Ported from `scripts/enquiries-api-check.mjs`.
//! Actual in-process Axum HTTP boundary→Auth/REST/SQL intake and management conversion.

use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid, sha256_hex};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::website_enquiry_http::{self, Configuration, ReceiveError, ReceiveResult};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

struct EnquiryServerGuard {
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl EnquiryServerGuard {
    async fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(mut task) = self.task.take()
            && tokio::time::timeout(Duration::from_secs(5), &mut task)
                .await
                .is_err()
        {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for EnquiryServerGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

#[tokio::test]
async fn api_enquiries() {
    if !require_portal_test_mode("api_enquiries") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("enquiry-manager", "management").await?;
        let peer = fixture.actor("enquiry-peer", "lecturer").await?;
        let client = fixture.actor("enquiry-client", "client").await?;

        let mut token_bytes = [0_u8; 48];
        getrandom::fill(&mut token_bytes)
            .map_err(|e| QaError::new(format!("CSPRNG error: {e}")))?;
        let token = URL_SAFE_NO_PAD.encode(token_bytes);
        let sender_submission = random_uuid();
        let sender_hash = sha256_hex(token.as_bytes());

        let payload = json!({
            "submission_id": sender_submission,
            "company_name": format!("Fictional Enquiry Company {}", fixture.suffix),
            "contact_name": "Fictional Contact",
            "email": "enquiry@example.invalid",
            "phone": "",
            "topic": format!("Fictional training {}", fixture.suffix),
            "message": "Fictional requirements without actual customer records.",
            "preferred_dates": "A future fictional month",
            "duration": "Two days",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "locale": "en",
            "privacy_notice_version": "fictional-v1",
            "consent": true,
            "website": "",
        });

        let organization_state: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let run_state: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let template_state: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let enquiry_state: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let org_ref = Arc::clone(&organization_state);
            let run_ref = Arc::clone(&run_state);
            let tpl_ref = Arc::clone(&template_state);
            let enq_ref = Arc::clone(&enquiry_state);
            let hash = sender_hash.clone();
            let sub = sender_submission.clone();

            fixture.defer(async move {
                let mut organisation = { org_ref.lock().expect("org mutex").clone() };
                let mut run = { run_ref.lock().expect("run mutex").clone() };
                let mut template = { tpl_ref.lock().expect("template mutex").clone() };
                let mut enquiry = { enq_ref.lock().expect("enquiry mutex").clone() };

                let retained_raw = cleanup_fixture
                    .sql(&format!(
                        "select coalesce((select jsonb_build_object('id', id, 'organisation_id', organisation_id, 'course_run_id', course_run_id) from private.website_enquiries where sender_hash = {} and submission_id = {}), '{{}}'::jsonb)",
                        q(&hash),
                        q(&sub),
                    ))
                    .await?;
                let retained: Value = serde_json::from_str(retained_raw.trim())?;
                if enquiry.is_none() {
                    enquiry = retained["id"].as_str().map(str::to_owned);
                }
                if organisation.is_none() {
                    organisation = retained["organisation_id"].as_str().map(str::to_owned);
                }
                if run.is_none() {
                    run = retained["course_run_id"].as_str().map(str::to_owned);
                }
                if let Some(ref r) = run
                    && template.is_none()
                {
                    let tpl_raw = cleanup_fixture
                        .sql(&format!(
                            "select template_id\n                     from public.course_runs\n                     where id = {}",
                            q(r),
                        ))
                        .await?;
                    let trimmed = tpl_raw.trim();
                    if !trimmed.is_empty() {
                        template = Some(trimmed.to_owned());
                    }
                }
                if let Some(ref e) = enquiry {
                    cleanup_fixture
                        .sql(&format!(
                            "delete\n                     from public.notifications\n                     where resource_id = {eq};\n                    delete\n                    from private.website_enquiry_requests\n                    where enquiry_id = {eq};\n                    delete\n                    from private.website_enquiry_events\n                    where enquiry_id = {eq};\n                    delete\n                    from private.website_enquiries\n                    where id = {eq};",
                            eq = q(e),
                        ))
                        .await?;
                }
                if let Some(ref r) = run {
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_sessions")
                            .delete()
                            .eq("course_run_id", r)
                            .execute()
                            .await?,
                        "Clean enquiry course_sessions",
                    )?;
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_runs")
                            .delete()
                            .eq("id", r)
                            .execute()
                            .await?,
                        "Clean enquiry course_runs",
                    )?;
                }
                if let Some(ref t) = template {
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_templates")
                            .delete()
                            .eq("id", t)
                            .execute()
                            .await?,
                        "Clean enquiry course_templates",
                    )?;
                }
                if let Some(ref o) = organisation {
                    checked(
                        cleanup_fixture
                            .service
                            .from("organisation_contacts")
                            .delete()
                            .eq("organisation_id", o)
                            .execute()
                            .await?,
                        "Clean enquiry organisation_contacts",
                    )?;
                    checked(
                        cleanup_fixture
                            .service
                            .from("organisation_private_details")
                            .delete()
                            .eq("organisation_id", o)
                            .execute()
                            .await?,
                    "Clean enquiry organisation_private_details",
                    )?;
                    checked(
                        cleanup_fixture
                            .service
                            .from("organisations")
                            .delete()
                            .eq("id", o)
                            .execute()
                            .await?,
                        "Clean enquiry organisations",
                    )?;
                }
                Ok(())
            });
        }

        // with_api_fixture has already validated the canonical endpoint, or the native
        // scratch adapter's exact project/origin and actual database ownership label.
        // Mount the real Rust intake router in-process on loopback and forward its
        // validated envelope to the fixture's service_role RPC.
        let config = Configuration {
            enabled: true,
            integration_token: token.clone(),
            website_origin: "https://website.example.invalid".to_owned(),
            privacy_notice_version: "fictional-v1".to_owned(),
        };
        let service = fixture.service.clone();
        let receive = move |sender: String, submission_id: String, payload: Value| {
            let service = service.clone();
            async move {
                let args = json!({
                    "p_sender_hash": sender,
                    "p_submission_id": submission_id,
                    "p_payload": payload,
                });
                match service.rpc("receive_website_enquiry", args).await {
                    Ok(resp) => match resp.error {
                        None => match resp.data {
                            Some(Value::String(id)) => ReceiveResult {
                                data: Some(id),
                                error: None,
                            },
                            _ => ReceiveResult {
                                data: None,
                                error: Some(ReceiveError {
                                    code: Some("08006".to_owned()),
                                    message: Some("integration_unavailable".to_owned()),
                                }),
                            },
                        },
                        Some(err) => ReceiveResult {
                            data: None,
                            error: Some(ReceiveError {
                                code: err.code,
                                message: Some(err.message),
                            }),
                        },
                    },
                    Err(_) => ReceiveResult {
                        data: None,
                        error: Some(ReceiveError {
                            code: Some("08006".to_owned()),
                            message: Some("integration_unavailable".to_owned()),
                        }),
                    },
                }
            }
        };

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let app = website_enquiry_http::routes(config, receive);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        let server_guard = Arc::new(tokio::sync::Mutex::new(Some(EnquiryServerGuard {
            shutdown: Some(shutdown_tx),
            task: Some(task),
        })));
        {
            let guard_ref = Arc::clone(&server_guard);
            fixture.defer(async move {
                let mut guard = guard_ref.lock().await;
                if let Some(mut handle) = guard.take() {
                    handle.stop().await;
                }
                Ok(())
            });
        }

        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .build()?;
        let endpoint = format!("http://127.0.0.1:{port}{}", website_enquiry_http::ROUTE);

        let send = |body: Value, credential: String| {
            let http = http.clone();
            let endpoint = endpoint.clone();
            async move {
                http.post(&endpoint)
                    .header("Content-Type", "application/json")
                    .header("X-Luminovia-Integration-Token", credential)
                    .json(&body)
                    .send()
                    .await
                    .map_err(QaError::from)
            }
        };

        assert_eq!(send(payload.clone(), String::new()).await?.status().as_u16(), 401);

        let (r1, r2) = tokio::join!(
            send(payload.clone(), token.clone()),
            send(payload.clone(), token.clone()),
        );
        for response in [r1?, r2?] {
            assert_eq!(response.status().as_u16(), 202);
            assert!(response.headers().get("access-control-allow-origin").is_none());
            let body: Value = response.json().await?;
            assert_eq!(
                body,
                json!({
                    "received": true,
                    "receipt": sender_submission,
                })
            );
        }

        let mut conflict_payload = payload.clone();
        if let Some(obj) = conflict_payload.as_object_mut() {
            obj.insert("message".to_owned(), json!("Changed duplicate"));
        }
        assert_eq!(
            send(conflict_payload, token.clone()).await?.status().as_u16(),
            409
        );

        let mut bad_consent_payload = payload.clone();
        if let Some(obj) = bad_consent_payload.as_object_mut() {
            obj.insert("submission_id".to_owned(), json!(random_uuid()));
            obj.insert("consent".to_owned(), json!(false));
        }
        assert_eq!(
            send(bad_consent_payload, token.clone()).await?.status().as_u16(),
            400
        );

        let inbox = checked(
            manager
                .client
                .rpc("enquiry_inbox", json!({ "p_search": fixture.suffix }))
                .await?,
            "Read enquiry inbox",
        )?;
        let inbox_items = inbox["items"]
            .as_array()
            .ok_or_else(|| QaError::new("enquiry_inbox.items must be array"))?;
        assert_eq!(inbox_items.len(), 1);
        let enquiry_id = required_str(&inbox_items[0]["id"], "enquiry id")?.to_owned();
        *enquiry_state.lock().expect("enquiry mutex") = Some(enquiry_id.clone());

        for person in [&peer, &client] {
            assert!(
                person
                    .client
                    .rpc("enquiry_detail", json!({ "p_enquiry_id": enquiry_id }))
                    .await?
                    .error
                    .is_some()
            );
        }
        assert!(
            peer.client
                .rpc(
                    "receive_website_enquiry",
                    json!({
                        "p_sender_hash": "a".repeat(64),
                        "p_submission_id": random_uuid(),
                        "p_payload": payload,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Public actor cannot bypass integration through RPC"
        );

        let manage = |action: &str, body: Value, version: i64, request: &str| {
            let client = manager.client.clone();
            let args = json!({
                "p_enquiry_id": enquiry_id,
                "p_action": action,
                "p_payload": body,
                "p_expected_version": version,
                "p_request_id": request,
            });
            async move { client.rpc("manage_enquiry", args).await }
        };
        let get_detail = || {
            let client = manager.client.clone();
            let id = enquiry_id.clone();
            async move {
                checked(
                    client
                        .rpc("enquiry_detail", json!({ "p_enquiry_id": id }))
                        .await?,
                    "Read enquiry detail",
                )
            }
        };

        let customer_key = random_uuid();
        checked(
            manage("create_customer", json!({}), 1, &customer_key).await?,
            "Create enquiry customer",
        )?;
        checked(
            manage("create_customer", json!({}), 1, &customer_key).await?,
            "Retry create enquiry customer",
        )?;
        let org_id = required_str(&get_detail().await?["organisation_id"], "organisation_id")?
            .to_owned();
        *organization_state.lock().expect("org mutex") = Some(org_id.clone());

        let draft = json!({
            "title": "Reviewed website course",
            "description": "Publishable training outline",
        });
        let now = now_ms();
        let starts = format_utc_millis(now + 90 * 86_400_000)?;
        let ends = format_utc_millis(now + 90 * 86_400_000 + 3_600_000)?;
        checked(
            manage(
                "convert",
                json!({
                    "template_id": "",
                    "time_zone": "Europe/Berlin",
                    "delivery_type": "online",
                    "venue": "",
                    "draft": draft,
                    "sessions": [{ "starts_at": starts, "ends_at": ends }],
                }),
                2,
                &random_uuid(),
            )
            .await?,
            "Convert enquiry to draft course",
        )?;

        let converted = get_detail().await?;
        let run_id = required_str(&converted["course_run_id"], "course_run_id")?.to_owned();
        *run_state.lock().expect("run mutex") = Some(run_id.clone());
        assert_eq!(converted["status"], "converted");

        let run_row = checked(
            fixture
                .service
                .from("course_runs")
                .select("template_id,published")
                .eq("id", &run_id)
                .single()
                .execute()
                .await?,
            "Read converted course_run",
        )?;
        let template_id = required_str(&run_row["template_id"], "template_id")?.to_owned();
        *template_state.lock().expect("template mutex") = Some(template_id.clone());
        assert_eq!(run_row["published"], false);

        assert_eq!(
            checked(
                fixture
                    .service
                    .from("course_templates")
                    .select("title,description,owner_organisation_id")
                    .eq("id", &template_id)
                    .single()
                    .execute()
                    .await?,
                "Read converted course_template",
            )?,
            json!({
                "title": "Reviewed website course",
                "description": "Publishable training outline",
                "owner_organisation_id": org_id,
            })
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .from("course_sessions")
                    .select("id")
                    .eq("course_run_id", &run_id)
                    .execute()
                    .await?,
                "Read converted course_sessions",
            )?
            .as_array()
            .map_or(0, Vec::len),
            1
        );
        assert_eq!(converted["payload"]["message"], payload["message"]);

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &manager.id)
                .execute()
                .await?,
            "Revoke manager role",
        )?;
        assert!(
            manager
                .client
                .rpc("enquiry_detail", json!({ "p_enquiry_id": enquiry_id }))
                .await?
                .error
                .is_some()
        );

        let disabled = fixture
            .anon_client()?
            .request_json(
                reqwest::Method::POST,
                "/functions/v1/website-enquiries",
                None,
                None,
                Some(payload),
            )
            .await?;
        assert_eq!(
            disabled.status, 503,
            "Unconfigured deployed worker fails closed"
        );

        println!(
            "PASS exact enquiry worker adapter over real loopback HTTP/REST: validated/idempotent receipt, invalid/auth denial, real password-only authentication triage/customer/conversion, private reads and current revocation; normal worker disabled"
        );
        Ok(())
    })
    .await
    .expect("api_enquiries failed");
}
