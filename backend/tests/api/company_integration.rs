//! Ported from `scripts/company-integration-api-check.mjs`.
//! Native HTTP check for isolated company keys and their separate credential boundary.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, TestActor, checked, with_api_fixture};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::q;
use crate::qa::util::random_uuid;

const INDEX_PATH: &str = "/functions/v1/company-integration";
const ENROL_PATH: &str = "/functions/v1/company-integration/enrolments";
const REPORT_PATH: &str = "/functions/v1/company-integration/participation";

struct RawHttpResponse {
    status: u16,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

fn build_http_client() -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30));
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

#[allow(clippy::too_many_arguments)]
async fn send_raw(
    http: &reqwest::Client,
    base_url: &str,
    method: Method,
    path_and_query: &str,
    credential: Option<&str>,
    origin: Option<&str>,
    content_type: Option<&str>,
    body: Option<&str>,
) -> Result<RawHttpResponse, QaError> {
    let endpoint = format!("{}{path_and_query}", base_url.trim_end_matches('/'));
    let mut headers = HeaderMap::new();
    if let Some(cred) = credential {
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {cred}"))
                .map_err(|e| QaError::new(format!("Invalid bearer credential: {e}")))?,
        );
    }
    if let Some(orig) = origin {
        headers.insert(
            ORIGIN,
            HeaderValue::from_str(orig)
                .map_err(|e| QaError::new(format!("Invalid Origin header: {e}")))?,
        );
    }
    if let Some(ct) = content_type {
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_str(ct)
                .map_err(|e| QaError::new(format!("Invalid Content-Type header: {e}")))?,
        );
    }
    let mut req = http.request(method, endpoint).headers(headers);
    if let Some(payload) = body {
        req = req.body(payload.to_owned());
    }
    let resp = req.send().await?;
    let status = resp.status().as_u16();
    let resp_headers = resp.headers().clone();
    let bytes = resp.bytes().await?.to_vec();
    Ok(RawHttpResponse {
        status,
        headers: resp_headers,
        bytes,
    })
}

fn check_response(
    contract_path: &str,
    contract_method: &str,
    response: &RawHttpResponse,
    expected_status: u16,
    expected_code: Option<&str>,
) -> Result<Value, QaError> {
    assert_eq!(
        response.status, expected_status,
        "{contract_method} {contract_path}"
    );
    assert_eq!(
        response
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let body: Value = serde_json::from_slice(&response.bytes)?;
    ContractValidator::portal().validate_path_response(
        contract_path,
        contract_method,
        expected_status,
        &body,
    )?;
    if let Some(code) = expected_code {
        assert_eq!(body, json!({ "error": code }));
    }
    Ok(body)
}

fn header_str<'a>(resp: &'a RawHttpResponse, name: &str) -> Option<&'a str> {
    resp.headers.get(name).and_then(|v| v.to_str().ok())
}

fn expiry_iso_1h() -> Result<String, QaError> {
    qa::academy::format_utc_millis(qa::academy::now_ms() + 3_600_000)
}

async fn issue_key(
    client: &SupabaseClient,
    organisation_id: &str,
    previous: Option<&Value>,
) -> Result<qa::api::ApiResponse<Value>, QaError> {
    client
        .rpc(
            "issue_company_integration_key",
            json!({
                "p_organisation_id": organisation_id,
                "p_label": "Fictional server-only key",
                "p_expires_at": expiry_iso_1h()?,
                "p_rotate_id": previous.map(|v| v["id"].clone()).unwrap_or(Value::Null),
                "p_expected_version": previous.map(|v| v["version"].clone()).unwrap_or(Value::Null),
            }),
        )
        .await
}

async fn issue_scoped_key(
    client: &SupabaseClient,
    organisation_id: &str,
    scope: &str,
    previous: Option<&Value>,
) -> Result<qa::api::ApiResponse<Value>, QaError> {
    client
        .rpc(
            "issue_scoped_company_integration_key",
            json!({
                "p_organisation_id": organisation_id,
                "p_label": "Fictional LMS integration",
                "p_expires_at": expiry_iso_1h()?,
                "p_rotate_id": previous.map(|v| v["id"].clone()).unwrap_or(Value::Null),
                "p_expected_version": previous.map(|v| v["version"].clone()).unwrap_or(Value::Null),
                "p_scope": scope,
            }),
        )
        .await
}

async fn issue_permanent_key(
    account: &TestActor,
    organisation: &str,
) -> Result<qa::api::ApiResponse<Value>, QaError> {
    account
        .client
        .rpc(
            "issue_company_integration_key",
            json!({
                "p_organisation_id": organisation,
                "p_label": "Fictional permanent API key",
                "p_expires_at": Value::Null,
                "p_rotate_id": Value::Null,
                "p_expected_version": Value::Null,
            }),
        )
        .await
}

fn cred_str(key: &Value) -> Result<&str, QaError> {
    key["credential"]
        .as_str()
        .ok_or_else(|| QaError::new("key missing credential string"))
}

#[tokio::test]
async fn api_company_integration() {
    if !qa::require_portal_test_mode("api_company_integration") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let http = build_http_client()?;
        let admin = fixture.actor("integration-admin", "admin").await?;
        let company = fixture.actor("integration-company", "client").await?;
        let management = fixture
            .actor("integration-management", "management")
            .await?;
        let blocked = fixture.actor("integration-lecturer", "lecturer").await?;
        let learner = fixture.actor("integration-learner", "participant").await?;

        let company_a = random_uuid();
        let company_b = random_uuid();
        let template = random_uuid();
        let course_a = random_uuid();
        let course_b = random_uuid();

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let company_id = company.id.clone();
            let learner_id = learner.id.clone();
            let company_a = company_a.clone();
            let company_b = company_b.clone();
            let template = template.clone();
            let course_a = course_a.clone();
            let course_b = course_b.clone();
            fixture.defer(async move {
                fixture_cleanup
                    .sql(&format!(
                        "
    delete from public.client_organisation_memberships where user_id={} and organisation_id={};
    delete from public.course_enrolments where course_run_id='{course_a}' and user_id='{learner_id}';
    delete from public.course_runs where id in ('{course_a}','{course_b}');
    delete from public.course_templates where id='{template}';
    delete from public.organisations where id in ('{company_a}','{company_b}');
  ",
                        q(&company_id),
                        q(&company_a),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "
    insert into public.organisations(id,name) values
      ('{company_a}','Fictional integration A'),('{company_b}','Fictional integration B');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});
    insert into public.course_templates(id,title) values('{template}','Fictional course listing');
    insert into public.course_runs(id,template_id,organisation_id,published) values
      ('{course_a}','{template}','{company_a}',true),
      ('{course_b}','{template}','{company_b}',true);
  ",
                q(&company.id),
                q(&company_a),
            ))
            .await?;

        assert_eq!(
            issue_key(&blocked.client, &company_a, None)
                .await?
                .error_code(),
            Some("42501")
        );
        let initial = checked(
            issue_key(&admin.client, &company_a, None).await?,
            "Issue fictional organisation key",
        )?;

        let default_index_path = format!("{INDEX_PATH}?limit=1");
        let index_ok = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&initial)?),
            None,
            None,
            None,
        )
        .await?;
        assert_eq!(
            check_response(INDEX_PATH, "get", &index_ok, 200, None)?,
            json!({
                "items": [
                    {
                        "id": course_a,
                        "title": "Fictional course listing",
                        "time_zone": "Europe/Berlin",
                    },
                ],
                "next_cursor": null,
            })
        );

        let browser_origin = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&initial)?),
            Some("http://127.0.0.1:5273"),
            None,
            None,
        )
        .await?;
        check_response(
            INDEX_PATH,
            "get",
            &browser_origin,
            403,
            Some("browser_origin_denied"),
        )?;

        let no_cred = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            None,
            None,
            None,
            None,
        )
        .await?;
        check_response(INDEX_PATH, "get", &no_cred, 401, Some("invalid_credential"))?;

        let invalid_method = send_raw(
            &http,
            &fixture.url,
            Method::POST,
            &default_index_path,
            Some(cred_str(&initial)?),
            None,
            None,
            None,
        )
        .await?;
        assert_eq!(header_str(&invalid_method, "allow"), Some("GET"));
        check_response(
            INDEX_PATH,
            "get",
            &invalid_method,
            405,
            Some("method_not_allowed"),
        )?;

        for query in [
            "limit=0",
            "limit=51",
            "limit=1&limit=2",
            "after=invalid",
            "sort=asc",
        ] {
            let bad_query = send_raw(
                &http,
                &fixture.url,
                Method::GET,
                &format!("{INDEX_PATH}?{query}"),
                Some(cred_str(&initial)?),
                None,
                None,
                None,
            )
            .await?;
            check_response(INDEX_PATH, "get", &bad_query, 400, Some("invalid_query"))?;
        }

        // Position the fictional key at the documented budget boundary. Both
        // requests under test still traverse the real handler and atomic DB counter.
        let initial_id = initial["id"]
            .as_str()
            .ok_or_else(|| QaError::new("initial.id must be string"))?;
        fixture
            .sql(&format!(
                "update private.company_integration_keys
    set window_started_at=clock_timestamp(),window_requests=59 where id={}",
                q(initial_id)
            ))
            .await?;

        let at_limit = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&initial)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(INDEX_PATH, "get", &at_limit, 200, None)?;

        let limited = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&initial)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(INDEX_PATH, "get", &limited, 429, Some("rate_limited"))?;
        assert_eq!(header_str(&limited, "retry-after"), Some("60"));

        let rotated = checked(
            issue_key(&admin.client, &company_a, Some(&initial)).await?,
            "Rotate fictional organisation key",
        )?;
        let old_after_rotate = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&initial)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(
            INDEX_PATH,
            "get",
            &old_after_rotate,
            401,
            Some("invalid_credential"),
        )?;
        let rotated_ok = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&rotated)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(INDEX_PATH, "get", &rotated_ok, 200, None)?;

        let participant = fixture
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner.id)
            ))
            .await?;
        assert_eq!(
            issue_scoped_key(&blocked.client, &company_a, "reports.read", None)
                .await?
                .error_code(),
            Some("42501")
        );
        let writer = checked(
            issue_scoped_key(&admin.client, &company_a, "enrolments.write", None).await?,
            "Issue enrolment key",
        )?;
        let reader = checked(
            issue_scoped_key(&admin.client, &company_a, "reports.read", None).await?,
            "Issue report key",
        )?;
        assert_eq!(
            issue_scoped_key(&admin.client, &company_a, "enrolments.write", Some(&reader))
                .await?
                .error_code(),
            Some("PT409")
        );

        let managed_keys = checked(
            admin
                .client
                .rpc(
                    "company_integration_keys",
                    json!({ "p_organisation_id": company_a }),
                )
                .await?,
            "List scoped keys without credentials",
        )?;
        let managed_arr = managed_keys
            .as_array()
            .ok_or_else(|| QaError::new("company_integration_keys must return array"))?;
        let mut scopes: Vec<&str> = managed_arr
            .iter()
            .filter_map(|key| key["scope"].as_str())
            .collect();
        scopes.sort_unstable();
        assert_eq!(scopes, vec!["courses.read", "enrolments.write", "reports.read"]);
        assert!(managed_arr.iter().all(|key| {
            key.as_object()
                .is_some_and(|obj| !obj.contains_key("credential"))
        }));

        let enrol = |key: &Value, course: &str| {
            let http = http.clone();
            let base_url = fixture.url.clone();
            let cred = key["credential"].as_str().unwrap_or_default().to_owned();
            let payload = json!({
                "course_id": course,
                "participant_id": participant,
            })
            .to_string();
            async move {
                send_raw(
                    &http,
                    &base_url,
                    Method::POST,
                    ENROL_PATH,
                    Some(&cred),
                    None,
                    Some("application/json"),
                    Some(&payload),
                )
                .await
            }
        };
        let report = |key: &Value, course: &str| {
            let http = http.clone();
            let base_url = fixture.url.clone();
            let cred = key["credential"].as_str().unwrap_or_default().to_owned();
            let path = format!("{REPORT_PATH}?course_id={course}");
            async move {
                send_raw(
                    &http,
                    &base_url,
                    Method::GET,
                    &path,
                    Some(&cred),
                    None,
                    None,
                    None,
                )
                .await
            }
        };

        let wrong_enrol_method = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            ENROL_PATH,
            Some(cred_str(&writer)?),
            None,
            None,
            None,
        )
        .await?;
        assert_eq!(header_str(&wrong_enrol_method, "allow"), Some("POST"));
        check_response(
            ENROL_PATH,
            "post",
            &wrong_enrol_method,
            405,
            Some("method_not_allowed"),
        )?;

        let extra_role_body = json!({
            "course_id": course_a,
            "participant_id": participant,
            "role": "admin",
        })
        .to_string();
        for body in ["{", "[]", extra_role_body.as_str()] {
            let bad_enrol = send_raw(
                &http,
                &fixture.url,
                Method::POST,
                ENROL_PATH,
                Some(cred_str(&writer)?),
                None,
                Some("application/json"),
                Some(body),
            )
            .await?;
            check_response(ENROL_PATH, "post", &bad_enrol, 400, Some("invalid_request"))?;
        }

        let dup_course_report = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &format!("{REPORT_PATH}?course_id={course_a}&course_id={course_b}"),
            Some(cred_str(&reader)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(
            REPORT_PATH,
            "get",
            &dup_course_report,
            400,
            Some("invalid_request"),
        )?;

        assert_eq!(
            send_raw(
                &http,
                &fixture.url,
                Method::GET,
                &default_index_path,
                Some(cred_str(&reader)?),
                None,
                None,
                None,
            )
            .await?
            .status,
            401
        );
        assert_eq!(report(&writer, &course_a).await?.status, 401);
        assert_eq!(enrol(&rotated, &course_a).await?.status, 401);

        let foreign_report = report(&reader, &course_b).await?;
        check_response(REPORT_PATH, "get", &foreign_report, 404, Some("not_found"))?;
        assert_eq!(
            report(&reader, &course_a).await?.status,
            404,
            "Premium defaults to OFF"
        );

        fixture
            .sql(&format!(
                "insert into private.company_premium_settings(organisation_id,enabled)
    values ({},true) on conflict(organisation_id) do update set enabled=true;",
                q(&company_a)
            ))
            .await?;
        assert_eq!(
            enrol(&writer, &course_a).await?.status,
            404,
            "A participant role alone is insufficient"
        );

        fixture
            .sql(&format!(
                "
    with accepted as (
      insert into private.company_participant_link_requests(
        organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
      ) values ({org_q},{admin_q},gen_random_uuid(),{part_q},{learner_q},'accepted',now()+interval '1 day')
      returning id
    )
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
    select {org_q},{learner_q},'active',id,{admin_q},now() from accepted;",
                org_q = q(&company_a),
                admin_q = q(&admin.id),
                part_q = q(&participant),
                learner_q = q(&learner.id),
            ))
            .await?;
        assert_eq!(enrol(&writer, &course_b).await?.status, 404);

        let (enrol_1, enrol_2) =
            tokio::join!(enrol(&writer, &course_a), enrol(&writer, &course_a));
        for response in [enrol_1?, enrol_2?] {
            assert_eq!(
                check_response(ENROL_PATH, "post", &response, 200, None)?,
                json!({
                    "course_id": course_a,
                    "participant_id": participant,
                    "status": "enrolled",
                })
            );
        }

        let writer_id = writer["id"]
            .as_str()
            .ok_or_else(|| QaError::new("writer.id must be string"))?;
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.audit_events where resource_id={}
    and details->>'integration_key_id'={}",
                    q(&course_a),
                    q(writer_id)
                ))
                .await?,
            "1"
        );

        let counts = report(&reader, &course_a).await?;
        assert_eq!(
            check_response(REPORT_PATH, "get", &counts, 200, None)?,
            json!({
                "course_id": course_a,
                "session_count": 0,
                "enrolled_count": 1,
                "completed_count": 0,
            })
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": course_a,
                        "p_user_id": learner.id,
                        "p_status": "removed",
                    }),
                )
                .await?,
            "Remove the enrolment using the portal workflow",
        )?;

        let conflict_enrol = enrol(&writer, &course_a).await?;
        check_response(
            ENROL_PATH,
            "post",
            &conflict_enrol,
            409,
            Some("enrolment_unavailable"),
        )?;

        let after_remove_report = report(&reader, &course_a).await?;
        let after_remove_json: Value = serde_json::from_slice(&after_remove_report.bytes)?;
        assert_eq!(after_remove_json["enrolled_count"], 0);

        fixture
            .sql(&format!(
                "update private.company_premium_settings set enabled=false where organisation_id={};",
                q(&company_a)
            ))
            .await?;
        assert_eq!(report(&reader, &course_a).await?.status, 404);
        assert_eq!(
            send_raw(
                &http,
                &fixture.url,
                Method::GET,
                &default_index_path,
                Some(cred_str(&rotated)?),
                None,
                None,
                None,
            )
            .await?
            .status,
            200,
            "Public catalogue scope remains independent"
        );

        checked(
            admin
                .client
                .rpc(
                    "revoke_company_integration_key",
                    json!({
                        "p_id": rotated["id"],
                        "p_expected_version": rotated["version"],
                    }),
                )
                .await?,
            "Revoke fictional organisation key",
        )?;
        assert_eq!(
            send_raw(
                &http,
                &fixture.url,
                Method::GET,
                &default_index_path,
                Some(cred_str(&rotated)?),
                None,
                None,
                None,
            )
            .await?
            .status,
            401
        );

        assert_eq!(
            issue_permanent_key(&company, &company_b)
                .await?
                .error_code(),
            Some("42501")
        );
        let own_key = checked(
            issue_permanent_key(&company, &company_a).await?,
            "Issue own permanent key",
        )?;
        let managed_key = checked(
            issue_permanent_key(&management, &company_b).await?,
            "Issue managed permanent key",
        )?;
        let own_keys = checked(
            company
                .client
                .rpc(
                    "company_integration_keys",
                    json!({ "p_organisation_id": company_a }),
                )
                .await?,
            "Read own company key metadata",
        )?;
        let own_key_meta = own_keys
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"] == own_key["id"]));
        assert_eq!(
            own_key_meta.map(|item| &item["expires_at"]),
            Some(&Value::Null)
        );
        assert_eq!(
            company
                .client
                .rpc(
                    "revoke_company_integration_key",
                    json!({
                        "p_id": managed_key["id"],
                        "p_expected_version": managed_key["version"],
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let own_index = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&own_key)?),
            None,
            None,
            None,
        )
        .await?;
        let own_items = check_response(INDEX_PATH, "get", &own_index, 200, None)?;
        let own_ids: Vec<&str> = own_items["items"]
            .as_array()
            .ok_or_else(|| QaError::new("own_items.items must be array"))?
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(own_ids, vec![course_a.as_str()]);

        let managed_index = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&managed_key)?),
            None,
            None,
            None,
        )
        .await?;
        let managed_items = check_response(INDEX_PATH, "get", &managed_index, 200, None)?;
        let managed_ids: Vec<&str> = managed_items["items"]
            .as_array()
            .ok_or_else(|| QaError::new("managed_items.items must be array"))?
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(managed_ids, vec![course_b.as_str()]);

        fixture
            .sql(&format!(
                "update public.client_organisation_memberships set removed_at=clock_timestamp()
    where organisation_id={} and user_id={};",
                q(&company_a),
                q(&company.id)
            ))
            .await?;
        let after_member_removal = send_raw(
            &http,
            &fixture.url,
            Method::GET,
            &default_index_path,
            Some(cred_str(&own_key)?),
            None,
            None,
            None,
        )
        .await?;
        check_response(
            INDEX_PATH,
            "get",
            &after_member_removal,
            401,
            Some("invalid_credential"),
        )?;

        println!(
            "PASS real Edge/REST scoped catalogue, enrolment and aggregate report, role denial, Premium OFF, foreign scope, concurrent exact retry, human removal and key rotation/revocation"
        );
        Ok(())
    })
    .await
    .expect("api_company_integration failed");
}
