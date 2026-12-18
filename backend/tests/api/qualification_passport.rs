//! Ported from `scripts/qualification-passport-api-check.mjs`.
//! Actual Auth/REST/Edge passport contract in the canonical disposable project.
//! Only fictional selected topics are created; no certificate bytes are shared.

use std::sync::Arc;

use reqwest::Method;
use reqwest::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::format_utc_millis;
use crate::qa::api::{ApiFixture, TestActor, checked, test_actor_headers, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

fn resolve_origin(fixture: &ApiFixture) -> String {
    if let Ok(raw) = std::env::var("E2E_BASE_URL")
        && let Ok(parsed) = url::Url::parse(&raw)
    {
        return parsed.origin().ascii_serialization();
    }
    fixture.recovery_endpoints.app_origin.clone()
}

#[tokio::test]
async fn api_qualification_passport() {
    if !qa::require_portal_test_mode("api_qualification_passport") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("passport-teacher", "lecturer").await?;
        let peer = fixture.actor("passport-peer", "lecturer").await?;
        let admin = fixture.actor("passport-admin", "admin").await?;
        let learner = fixture.actor("passport-learner", "participant").await?;

        checked(
            fixture
                .service
                .from("user_roles")
                .insert(json!({ "user_id": learner.id, "role": "client" }))
                .execute()
                .await?,
            "assign client role to learner",
        )?;

        let topic = random_uuid();
        {
            let fixture_ref = Arc::clone(&fixture);
            let teacher_id = teacher.id.clone();
            let topic = topic.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "delete
                 from public.lecturer_topics
                 where user_id = {};
                delete
                from public.topics
                where id = {}",
                        q(&teacher_id),
                        q(&topic)
                    ))
                    .await?;
                Ok(())
            });
        }

        checked(
            fixture
                .service
                .from("topics")
                .insert(json!({
                    "id": topic,
                    "label_de": "Fictional Pass Fachgebiet",
                    "label_en": "Fictional passport topic",
                    "kind": "topic",
                }))
                .execute()
                .await?,
            "insert passport topic",
        )?;
        checked(
            teacher
                .client
                .from("lecturer_topics")
                .insert(json!({ "user_id": teacher.id, "topic_id": topic }))
                .execute()
                .await?,
            "insert teacher lecturer_topics",
        )?;

        let stamp = format_utc_millis((jiff::Timestamp::now().as_nanosecond() / 1_000_000) as i64)?;
        let own = checked(
            teacher
                .client
                .rpc(
                    "own_qualification_passport",
                    json!({
                        "p_locale": "de",
                        "p_as_of": stamp,
                    }),
                )
                .await?,
            "own_qualification_passport de",
        )?;
        let own_quals = own["data"]["qualifications"]
            .as_array()
            .ok_or_else(|| QaError::new("own.data.qualifications must be array"))?;
        assert_eq!(own_quals.len(), 1);
        assert_eq!(own_quals[0]["status"], "unverified");

        fixture.password_only(&admin.client).await?;

        let passport_args = json!({ "p_locale": "en", "p_as_of": stamp });
        let peer_passport = checked(
            peer.client
                .rpc("own_qualification_passport", passport_args.clone())
                .await?,
            "peer own_qualification_passport",
        )?;
        assert_eq!(peer_passport["data"]["qualifications"], json!([]));

        for who in [&admin, &learner] {
            let denied = who
                .client
                .rpc("own_qualification_passport", passport_args.clone())
                .await?;
            assert!(denied.data.is_none());
            assert_eq!(denied.error_code(), Some("42501"));
        }

        let origin = resolve_origin(&fixture);
        let document = |who: &TestActor, body: Value| {
            let who = who.clone();
            let origin = origin.clone();
            async move {
                let mut headers = test_actor_headers(&who, &origin)?;
                headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
                let payload = serde_json::to_vec(&body)?;
                who.client
                    .request_raw(
                        Method::POST,
                        "/functions/v1/course-documents",
                        headers,
                        Some(payload),
                    )
                    .await
            }
        };

        for locale in ["de", "en"] {
            let (status, resp_headers, resp_bytes) = document(
                &teacher,
                json!({
                    "kind": "qualification_passport",
                    "locale": locale,
                }),
            )
            .await?;
            assert_eq!(status, 200);
            assert!(
                resp_headers
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.contains("application/pdf"))
            );
            assert!(
                resp_headers
                    .get(CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.contains("no-store"))
            );
            assert!(resp_bytes.starts_with(b"%PDF-"));
        }

        assert_eq!(
            document(
                &admin,
                json!({
                    "kind": "qualification_passport",
                    "locale": "en",
                    "user_id": teacher.id,
                }),
            )
            .await?
            .0,
            400
        );
        for who in [&admin, &learner] {
            assert_eq!(
                document(
                    who,
                    json!({
                        "kind": "qualification_passport",
                        "locale": "en",
                    }),
                )
                .await?
                .0,
                403
            );
        }

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &teacher.id)
                .execute()
                .await?,
            "suspend teacher",
        )?;
        assert_eq!(
            document(
                &teacher,
                json!({
                    "kind": "qualification_passport",
                    "locale": "de",
                }),
            )
            .await?
            .0,
            401
        );

        println!(
            "PASS Own Auth/REST/actual PDF in DE/EN, password-only authentication peer isolation, strict subject-free request, no-store and suspension"
        );
        Ok(())
    })
    .await
    .expect("api_qualification_passport failed");
}
