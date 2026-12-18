//! Ported from `scripts/client-request-brief-db-tests.mjs`.
//! Real request-brief authorization/history with a separately configured
//! fictional role-pricing policy.

use jiff::Timestamp;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const VALIDATED_RPCS: &[&str] = &[
    "create_client_request_with_brief",
    "client_request_brief",
    "client_request_history",
    "save_client_request_brief",
];

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    let result = db
        .actor_json(
            who,
            &format!("select to_jsonb(public.{name}({}))", args.join(",")),
        )
        .await?;
    if VALIDATED_RPCS.contains(&name) {
        ContractValidator::portal().validate_rpc_response(name, 200, &result)?;
    }
    Ok(result)
}

fn assert_22023_then(err: &QaError, detail: &str) {
    let matched = err
        .message
        .find("22023")
        .is_some_and(|idx| err.message[idx..].contains(detail));
    assert!(matched, "expected 22023.*{detail}, got: {err}");
}

#[tokio::test]
async fn db_client_request_brief() {
    if !qa::require_portal_test_mode("db_client_request_brief") {
        return;
    }

    with_default_test_database("client_request_brief", |db| async move {
        let client = random_uuid();
        let peer = random_uuid();
        let foreign = random_uuid();
        let learner = random_uuid();
        let admin = random_uuid();
        let org = random_uuid();
        let other = random_uuid();
        let users = [&client, &peer, &foreign, &learner, &admin];
        let users_sql = users
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_sql};
             insert into public.user_roles(user_id,role)values({},'client'),({},'client'),({},'client'),({},'participant'),({},'admin');
             insert into public.organisations(id,name)values({},'Fictional request academy'),({},'Foreign academy');
             insert into public.client_organisation_memberships(user_id,organisation_id)values({},{}),({},{}),({},{});",
            q(&client),
            q(&peer),
            q(&foreign),
            q(&learner),
            q(&admin),
            q(&org),
            q(&other),
            q(&client),
            q(&org),
            q(&peer),
            q(&org),
            q(&foreign),
            q(&other),
        ))
        .await?;

        let now_ms = (Timestamp::now().as_nanosecond() / 1_000_000) as i64;
        let starts_ms = now_ms + 7 * 86_400_000;
        let ends_ms = starts_ms + 3_600_000;
        let starts_at = Timestamp::from_millisecond(starts_ms)
            .map_err(|e| QaError::new(e.to_string()))?
            .to_string();
        let ends_at = Timestamp::from_millisecond(ends_ms)
            .map_err(|e| QaError::new(e.to_string()))?
            .to_string();

        let payload = json!({
            "title": "Fictional course brief",
            "description": "Safe authored description",
            "delivery_type": "online",
            "location": "https://example.invalid/teaching",
            "time_zone": "Europe/Berlin",
            "sessions": [
                {
                    "starts_at": starts_at,
                    "ends_at": ends_at,
                }
            ],
            "topic_ids": [],
            "gross_amount": 800,
            "gross_total_amount": 800,
            "currency": "EUR",
            "rate_unit": "fixed_total",
        });
        let brief = json!({
            "teaching_units": 1,
            "unit_minutes": 45,
            "instructions": "Prepare a fictional lab",
            "required_documents": ["Course outline", "Accessible handout"],
            "documents": [],
        });

        let create = |who: &str, body: &Value, key: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let org = org.clone();
            let payload_str = payload.to_string();
            let body_str = body.to_string();
            let key = key.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "create_client_request_with_brief",
                    &[q(&org), q(&payload_str), q(&key), q(&body_str)],
                )
                .await
            }
        };

        let creation_key = random_uuid();
        let request: String;
        let mut version: i64;
        let mut count: usize = 0;

        let read = |who: &str, req_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let req_id = req_id.to_owned();
            async move { rpc(&db, &who, "client_request_brief", &[q(&req_id)]).await }
        };
        let save = |req_id: &str, body: &Value, expected: i64, who: &str| {
            let db = db.clone();
            let req_id = req_id.to_owned();
            let body_str = body.to_string();
            let who = who.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "save_client_request_brief",
                    &[q(&req_id), q(&body_str), expected.to_string()],
                )
                .await
            }
        };

        // Group 1
        {
            let mut bad_units = brief.clone();
            bad_units["teaching_units"] = json!(2);
            let err = create(&client, &bad_units, &random_uuid())
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let mut frac_units = brief.clone();
            frac_units["teaching_units"] = json!(1.5);
            let err = create(&client, &frac_units, &random_uuid())
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let mut bad_minutes = brief.clone();
            bad_minutes["unit_minutes"] = json!(30);
            let err = create(&client, &bad_minutes, &random_uuid())
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            assert_eq!(
                db.sql("select count(*) from private.client_course_requests")
                    .await?,
                "0"
            );

            let key = creation_key.clone();
            let portal = ContractValidator::portal();
            let validate_payload = |request_payload: &Value| {
                portal
                    .validate_rpc_request(
                        "create_client_request_with_brief",
                        &json!({
                            "p_organisation_id": org,
                            "p_client_id": key,
                            "p_payload": request_payload,
                            "p_brief": brief,
                        }),
                    )
                    .is_ok()
            };
            let without_billing = json!({
                "title": payload["title"],
                "delivery_type": payload["delivery_type"],
                "sessions": payload["sessions"],
            });
            let mut without_billing_own_true = without_billing.clone();
            without_billing_own_true["own_lecturers_only"] = json!(true);
            let mut without_billing_own_false = without_billing.clone();
            without_billing_own_false["own_lecturers_only"] = json!(false);
            let mut zero_gross = payload.clone();
            zero_gross["gross_total_amount"] = json!(0);

            assert!(validate_payload(&payload));
            assert!(validate_payload(&without_billing_own_true));
            assert!(!validate_payload(&without_billing));
            assert!(!validate_payload(&without_billing_own_false));
            assert!(!validate_payload(&zero_gross));

            let created = create(&client, &brief, &key).await?;
            request = created
                .as_str()
                .ok_or_else(|| QaError::new("expected request uuid string"))?
                .to_owned();
            assert_eq!(create(&client, &brief, &key).await?, created);

            let mut changed_brief = brief.clone();
            changed_brief["instructions"] = json!("Changed retry");
            let err = create(&client, &changed_brief, &key)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let visible = db
                .actor_json(
                    &client,
                    &format!(
                        "select jsonb_agg(to_jsonb(request)) from public.client_requests({}) request",
                        q(&org)
                    ),
                )
                .await?;
            portal.validate_rpc_response("client_requests", 200, &visible)?;
            let visible_ids: Vec<String> = visible
                .as_array()
                .ok_or_else(|| QaError::new("client_requests must return array"))?
                .iter()
                .map(|r| r["id"].as_str().unwrap_or("").to_owned())
                .collect();
            assert_eq!(visible_ids, vec![request.clone()]);
            assert_eq!(read(&client, &request).await?["brief"]["teaching_units"], 1);
            assert_eq!(
                db.sql(&format!(
                    "select payload->>'gross_total_amount' from private.client_course_requests where id={}",
                    q(&request)
                ))
                .await?,
                "800"
            );
            println!(
                "PASS Atomic teaching-unit validation and independent unchanged original-currency commercial snapshot"
            );
            count += 1;
        }

        // Group 2
        {
            assert_eq!(read(&peer, &request).await?["version"], 1);
            for user in [&foreign, &learner] {
                let err = read(user, &request).await.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = save(&request, &brief, 1, user)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = rpc(&db, user, "client_request_history", &[q(&request)])
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(read(&admin, &request).await?["version"], 1);
            println!(
                "PASS Exact organisation/current-role access; no learner or administrator-without-permission bypass"
            );
            count += 1;
        }

        // Group 3
        {
            let mut rev1 = brief.clone();
            rev1["instructions"] = json!("First concurrent revision");
            let mut rev2 = brief.clone();
            rev2["instructions"] = json!("Second concurrent revision");
            let (s1, s2) = tokio::join!(
                save(&request, &rev1, 1, &client),
                save(&request, &rev2, 1, &peer),
            );
            match (s1, s2) {
                (Ok(_), Err(err)) | (Err(err), Ok(_)) => {
                    assert!(err.matches("40001"), "expected 40001, got {err}");
                }
                (Ok(_), Ok(_)) => {
                    return Err(QaError::new("expected only 1 concurrent save to succeed"));
                }
                (Err(e1), Err(e2)) => {
                    return Err(QaError::new(format!(
                        "expected 1 save to succeed, got errors: {e1}; {e2}"
                    )));
                }
            }
            version = 2;
            let history = rpc(&db, &client, "client_request_history", &[q(&request)]).await?;
            let history_arr = history
                .as_array()
                .ok_or_else(|| QaError::new("history must be array"))?;
            assert_eq!(history_arr.len(), 3);
            assert_eq!(
                history_arr.last().and_then(|r| r["event"].as_str()),
                Some("submitted")
            );
            assert_eq!(
                history_arr[1]["snapshot"]["brief"]["instructions"],
                brief["instructions"]
            );
            let committed = read(&client, &request).await?;
            assert_eq!(create(&client, &brief, &creation_key).await?, request);
            assert_eq!(read(&client, &request).await?, committed);
            let history_after =
                rpc(&db, &client, "client_request_history", &[q(&request)]).await?;
            assert_eq!(
                history_after.as_array().map_or(0, Vec::len),
                history_arr.len()
            );
            println!(
                "PASS Real concurrent compare-and-swap permits one revision and retains both older snapshots"
            );
            count += 1;
        }

        let doc = random_uuid();
        let original = random_uuid();
        let newer = random_uuid();
        let contract = random_uuid();
        let contract_version = random_uuid();
        let foreign_doc = random_uuid();
        let foreign_version = random_uuid();
        let pending_doc = random_uuid();
        let pending_version = random_uuid();

        let docs_values = [
            (&doc, &client, "material"),
            (&contract, &client, "contract"),
            (&foreign_doc, &foreign, "material"),
            (&pending_doc, &client, "material"),
        ]
        .into_iter()
        .map(|(id, owner, kind)| {
            format!(
                "({},{},{},'personal',{},'Fictional.pdf','application/pdf',10,'clean',{})",
                q(id),
                q(owner),
                q(owner),
                q(kind),
                q(&random_uuid()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
        let sha_a = "a".repeat(64);
        let vers_values = [
            (&original, &doc, &client, "clean"),
            (&contract_version, &contract, &client, "clean"),
            (&foreign_version, &foreign_doc, &foreign, "clean"),
            (&pending_version, &pending_doc, &client, "quarantined"),
        ]
        .into_iter()
        .map(|(id, d, owner, status)| {
            let obj = format!("fictional/{id}.pdf");
            format!(
                "({},{},{},{},1,{},'Fictional.pdf','application/pdf',10,{},{})",
                q(id),
                q(d),
                q(owner),
                q(&random_uuid()),
                q(&obj),
                q(status),
                q(&sha_a),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values {docs_values};
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values {vers_values};
             update public.documents set current_version_id={} where id={};",
            q(&original),
            q(&doc),
        ))
        .await?;

        // Group 4
        {
            for id in [&contract_version, &foreign_version, &pending_version] {
                let mut body = brief.clone();
                body["documents"] = json!([{ "version_id": id, "category": "material" }]);
                let err = save(&request, &body, version, &client)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let mut bad_cat = brief.clone();
            bad_cat["documents"] = json!([{ "version_id": original, "category": "contract" }]);
            let err = save(&request, &bad_cat, version, &client)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let mut good_share = brief.clone();
            good_share["documents"] = json!([{ "version_id": original, "category": "report" }]);
            version = save(&request, &good_share, version, &client)
                .await?
                .as_i64()
                .ok_or_else(|| QaError::new("expected integer version"))?;
            let view = read(&peer, &request).await?;
            assert_eq!(view["documents"][0]["version_id"], original);
            assert_eq!(view["documents"][0]["category"], "report");
            assert!(!serde_json::to_string(&view)?.contains("object_path"));
            assert_eq!(
                db.actor(
                    &peer,
                    &format!("select count(*) from public.documents where id={}", q(&doc))
                )
                .await?,
                "0"
            );
            println!(
                "PASS Explicit exact scanned own-material sharing rejects contracts, foreign files and quarantine; private RLS remains unchanged"
            );
            count += 1;
        }

        // Group 5
        {
            let sha_b = "b".repeat(64);
            db.sql(&format!(
                "insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({},{},{},{},2,'fictional/newer.pdf','Newer.pdf','application/pdf',10,'clean',{});
                 update public.documents set current_version_id={} where id={};",
                q(&newer),
                q(&doc),
                q(&client),
                q(&random_uuid()),
                q(&sha_b),
                q(&newer),
                q(&doc),
            ))
            .await?;

            let access = rpc(
                &db,
                &peer,
                "client_request_document_access",
                &[q(&request), q(&original)],
            )
            .await?;
            assert_eq!(access["sha256"], sha_a);

            let err = rpc(
                &db,
                &peer,
                "client_request_document_access",
                &[q(&request), q(&newer)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc(
                &db,
                &foreign,
                "client_request_document_access",
                &[q(&request), q(&original)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let mut cleared = brief.clone();
            cleared["documents"] = json!([]);
            version = save(&request, &cleared, version, &client)
                .await?
                .as_i64()
                .ok_or_else(|| QaError::new("expected integer version"))?;
            let err = rpc(
                &db,
                &peer,
                "client_request_document_access",
                &[q(&request), q(&original)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            println!(
                "PASS Replacement does not change shared bytes/version; removing the exact share denies further access"
            );
            count += 1;
        }

        // Group 6
        {
            let err = db
                .actor(
                    &client,
                    &format!(
                        "update private.client_request_revisions set event='forged' where request_id={}",
                        q(&request)
                    ),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            for i in 0..26 {
                let mut rev = brief.clone();
                rev["instructions"] = json!(format!("Revision {i}"));
                version = save(&request, &rev, version, &client)
                    .await?
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected integer version"))?;
            }
            let first = rpc(&db, &client, "client_request_history", &[q(&request)]).await?;
            let first_arr = first
                .as_array()
                .ok_or_else(|| QaError::new("first history must be array"))?;
            assert_eq!(first_arr.len(), 25);
            let last_id = first_arr
                .last()
                .and_then(|r| r["id"].as_i64())
                .ok_or_else(|| QaError::new("missing last id"))?;
            let second = rpc(
                &db,
                &client,
                "client_request_history",
                &[q(&request), last_id.to_string()],
            )
            .await?;
            let second_arr = second
                .as_array()
                .ok_or_else(|| QaError::new("second history must be array"))?;
            assert!(!second_arr.is_empty());
            assert!(
                second_arr
                    .iter()
                    .all(|row| row["id"].as_i64().is_some_and(|id| id < last_id))
            );
            assert!(!serde_json::to_string(&first)?.contains("object_path"));
            println!(
                "PASS History is append-only through authenticated APIs with stable non-overlapping cursor pages"
            );
            count += 1;
        }

        // Group 7
        let job;
        {
            rpc(
                &db,
                &admin,
                "configure_compensation_policy",
                &["17".to_owned(), "31".to_owned(), "0".to_owned()],
            )
            .await?;
            let publication = [
                q(&request),
                "50".to_owned(),
                q("Fictional accepted terms"),
                "false".to_owned(),
            ];
            let err = rpc(&db, &client, "publish_client_request", &publication)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let job_val = rpc(&db, &admin, "publish_client_request", &publication).await?;
            assert_eq!(
                rpc(&db, &admin, "publish_client_request", &publication).await?,
                job_val
            );
            job = job_val
                .as_str()
                .ok_or_else(|| QaError::new("job must be uuid string"))?
                .to_owned();

            let conflict_pub = [
                publication[0].clone(),
                "25".to_owned(),
                publication[2].clone(),
                publication[3].clone(),
            ];
            let err = rpc(&db, &admin, "publish_client_request", &conflict_pub)
                .await
                .expect_err("expected 22023");
            assert_22023_then(&err, "Publication idempotency conflict");

            assert_eq!(
                db.sql(&format!(
                    "select platform_percent_override from private.job_commission_offers where job_id={}",
                    q(&job)
                ))
                .await?,
                "50.00"
            );
            assert_eq!(read(&client, &request).await?["editable"], false);

            let err = save(&request, &brief, version, &client)
                .await
                .expect_err("expected 55000");
            assert!(err.matches("55000"), "{err}");

            let hist = rpc(&db, &client, "client_request_history", &[q(&request)]).await?;
            assert_eq!(hist[0]["event"], "published");
            println!(
                "PASS Published requests are atomically read-only and publication is in revision history"
            );
            count += 1;
        }

        // Group 8
        {
            let mut empty_brief = brief.clone();
            empty_brief["instructions"] = json!("\t ");
            empty_brief["required_documents"] = json!([]);
            let mut authored_brief = empty_brief.clone();
            authored_brief["instructions"] = json!("Prepare a fictional lab");
            let mut content_payload = payload.clone();
            content_payload["description"] = json!("\n ");
            content_payload["title"] = json!("Unfinished fictional course");

            let create_teaching_request = |body: &Value| {
                let db = db.clone();
                let client = client.clone();
                let org = org.clone();
                let content_str = content_payload.to_string();
                let body_str = body.to_string();
                async move {
                    rpc(
                        &db,
                        &client,
                        "create_client_request_with_brief",
                        &[q(&org), q(&content_str), q(&random_uuid()), q(&body_str)],
                    )
                    .await
                }
            };

            let err = create_teaching_request(&empty_brief)
                .await
                .expect_err("expected 22023");
            assert_22023_then(&err, "company_offer_content_required");

            let draft = create_teaching_request(&authored_brief)
                .await?
                .as_str()
                .ok_or_else(|| QaError::new("draft must be string"))?
                .to_owned();
            let publication = [
                q(&draft),
                "50".to_owned(),
                q("Fictional accepted terms"),
                "false".to_owned(),
            ];
            let revise = |body: &Value| {
                let db = db.clone();
                let client = client.clone();
                let draft = draft.clone();
                let body_str = body.to_string();
                async move {
                    let current = rpc(&db, &client, "client_request_brief", &[q(&draft)]).await?;
                    assert_eq!(current["editable"], true);
                    let cur_ver = current["version"]
                        .as_i64()
                        .ok_or_else(|| QaError::new("current.version missing"))?;
                    rpc(
                        &db,
                        &client,
                        "save_client_request_brief",
                        &[q(&draft), q(&body_str), cur_ver.to_string()],
                    )
                    .await
                }
            };

            revise(&empty_brief).await?;
            let err = rpc(&db, &admin, "publish_client_request", &publication)
                .await
                .expect_err("expected 22023");
            assert_22023_then(&err, "company_offer_content_required");

            revise(&authored_brief).await?;
            let published_job = rpc(&db, &admin, "publish_client_request", &publication).await?;
            let pub_str = published_job
                .as_str()
                .ok_or_else(|| QaError::new("published job must be string"))?;
            assert!(
                pub_str.len() == 36
                    && pub_str
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')),
                "expected lowercase UUID, got {pub_str}"
            );
            println!(
                "PASS Company requests need a description or materials at submission and publication"
            );
            count += 1;
        }

        // Group 9
        {
            db.sql(&format!(
                "update public.job_sessions set starts_at=now()-interval '2 days 1 hour',ends_at=now()-interval '2 days' where job_id={}",
                q(&job)
            ))
            .await?;
            let repeated = rpc(
                &db,
                &client,
                "repeat_client_request",
                &[
                    q(&request),
                    q(&payload["sessions"].to_string()),
                    q(&random_uuid()),
                ],
            )
            .await?;
            let repeated_id = repeated
                .as_str()
                .ok_or_else(|| QaError::new("repeated must be string"))?;
            let view = read(&client, repeated_id).await?;
            assert_eq!(view["brief"]["teaching_units"], 1);
            assert_eq!(
                view["brief"]["required_documents"]
                    .as_array()
                    .map_or(0, Vec::len),
                2
            );
            assert_eq!(
                view["brief"]["documents"].as_array().map_or(0, Vec::len),
                0
            );

            let short_end = Timestamp::from_millisecond(starts_ms + 15 * 60_000)
                .map_err(|e| QaError::new(e.to_string()))?
                .to_string();
            let short = json!([{
                "starts_at": starts_at,
                "ends_at": short_end,
            }]);
            let err = rpc(
                &db,
                &client,
                "repeat_client_request",
                &[q(&request), q(&short.to_string()), q(&random_uuid())],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            println!("PASS Repeat booking copies requirements/time only; new shorter sessions are rejected");
            count += 1;
        }

        // Group 10
        {
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={}",
                q(&peer)
            ))
            .await?;
            let err = read(&peer, &request).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&client)
            ))
            .await?;
            let err = read(&client, &request).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(&db, &client, "client_request_history", &[q(&request)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            println!(
                "PASS Removed membership and inactive identity immediately revoke brief, history and download rights"
            );
            count += 1;
        }

        println!("{count} real client-request brief PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_client_request_brief failed");
}
