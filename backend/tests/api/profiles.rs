//! Ported from `scripts/profiles-api-check.mjs`.
//! Real Auth/HTTP checks for shared profile fields, own labels and eligible course reviews.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::timeout;

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_profiles() {
    if !qa::require_portal_test_mode("api_profiles") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let business_created = Arc::new(AtomicBool::new(false));

        let teacher = fixture.actor("Teacher", "lecturer").await?;
        let peer = fixture.actor("Peer", "lecturer").await?;
        let student = fixture.actor("Student", "participant").await?;
        let outsider = fixture.actor("Outsider", "participant").await?;
        let company = fixture.actor("Company", "client").await?;
        let admin = fixture.actor("Administrator", "admin").await?;
        let users = vec![
            teacher.id.clone(),
            peer.id.clone(),
            student.id.clone(),
            outsider.id.clone(),
            company.id.clone(),
            admin.id.clone(),
        ];

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let business_created = Arc::clone(&business_created);
            let org = org.clone();
            let template = template.clone();
            let run = run.clone();
            let job = job.clone();
            let claim = claim.clone();
            let users = users.clone();
            fixture.defer(async move {
                let service = &fixture_cleanup.service;
                if business_created.load(Ordering::SeqCst) {
                    checked(
                        service
                            .from("course_reviews")
                            .delete()
                            .eq("course_run_id", &run)
                            .execute()
                            .await?,
                        "Clean scoped reviews",
                    )?;
                    checked(
                        service
                            .from("course_enrolments")
                            .delete()
                            .eq("course_run_id", &run)
                            .execute()
                            .await?,
                        "Clean scoped attendance",
                    )?;
                    checked(
                        service
                            .from("assignment_sessions")
                            .delete()
                            .eq("claim_id", &claim)
                            .execute()
                            .await?,
                        "Clean scoped assignments",
                    )?;
                    checked(
                        service
                            .from("job_claims")
                            .delete()
                            .eq("id", &claim)
                            .execute()
                            .await?,
                        "Clean scoped claim",
                    )?;
                    checked(
                        service
                            .from("job_sessions")
                            .delete()
                            .eq("job_id", &job)
                            .execute()
                            .await?,
                        "Clean scoped job intervals",
                    )?;
                    checked(
                        service
                            .from("jobs")
                            .delete()
                            .eq("id", &job)
                            .execute()
                            .await?,
                        "Clean scoped job",
                    )?;
                    checked(
                        service
                            .from("course_sessions")
                            .delete()
                            .eq("course_run_id", &run)
                            .execute()
                            .await?,
                        "Clean scoped course sessions",
                    )?;
                    checked(
                        service
                            .from("course_runs")
                            .delete()
                            .eq("id", &run)
                            .execute()
                            .await?,
                        "Clean scoped run",
                    )?;
                    checked(
                        service
                            .from("course_templates")
                            .delete()
                            .eq("id", &template)
                            .execute()
                            .await?,
                        "Clean scoped template",
                    )?;
                    checked(
                        service
                            .from("client_organisation_memberships")
                            .delete()
                            .eq("organisation_id", &org)
                            .execute()
                            .await?,
                        "Clean scoped course customer membership",
                    )?;
                    fixture_cleanup
                        .sql(&format!(
                            "delete from private.company_premium_audit where organisation_id={}",
                            q(&org)
                        ))
                        .await?;
                    checked(
                        service
                            .from("organisations")
                            .delete()
                            .eq("id", &org)
                            .execute()
                            .await?,
                        "Clean scoped organisation",
                    )?;
                }
                let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
                checked(
                    service
                        .from("audit_events")
                        .delete()
                        .in_list("actor_id", &user_refs)
                        .execute()
                        .await?,
                    "Clean scoped profile audit",
                )?;
                Ok(())
            });
        }

        fixture.password_only(&admin.client).await?;
        checked(
            teacher
                .client
                .rpc(
                    "save_profile_details",
                    json!({
                        "p_payload": {
                            "country": "Australia",
                            "languages": ["Deutsch", "English"],
                            "labels": ["Python", "Mentoring"],
                            "teaching_experience": "Fictional teaching experience",
                        },
                    }),
                )
                .await?,
            "Save own authored profile details",
        )?;

        let listing = checked(
            peer.client
                .rpc(
                    "people_directory",
                    json!({
                        "p_search": "Teacher",
                        "p_label": "Python",
                    }),
                )
                .await?,
            "Search real directory",
        )?;
        let listing_arr = listing
            .as_array()
            .ok_or_else(|| QaError::new("people_directory must return an array"))?;
        assert_eq!(listing_arr.len(), 1);
        assert_eq!(listing_arr[0]["id"], teacher.id);
        let first_person = listing_arr[0]
            .as_object()
            .ok_or_else(|| QaError::new("directory entry must be object"))?;
        assert!(!first_person.contains_key("phone"));
        assert!(!first_person.contains_key("email"));
        assert!(!first_person.contains_key("readiness"));

        assert_eq!(
            outsider
                .client
                .rpc_empty("people_directory")
                .await?
                .error_code(),
            Some("42501"),
            "Participant-only accounts have no operational directory access"
        );
        assert!(
            peer.client
                .from("profile_details")
                .update(json!({ "labels": ["Administrator"] }))
                .eq("user_id", &teacher.id)
                .execute()
                .await?
                .error
                .is_some()
        );

        business_created.store(true, Ordering::SeqCst);
        checked(
            fixture
                .service
                .from("organisations")
                .insert(json!({
                    "id": org,
                    "name": format!("Fictional profile academy {}", fixture.suffix),
                }))
                .execute()
                .await?,
            "Seed scoped org",
        )?;
        checked(
            fixture
                .service
                .from("client_organisation_memberships")
                .insert(json!({
                    "user_id": company.id,
                    "organisation_id": org,
                }))
                .execute()
                .await?,
            "Give the separate customer contact scoped access",
        )?;
        fixture
            .enable_premium_and_link_participant(&admin, &company, &student, &org)
            .await?;

        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({
                    "id": template,
                    "title": format!("Fictional past course {}", fixture.suffix),
                }))
                .execute()
                .await?,
            "Seed scoped template",
        )?;
        checked(
            fixture
                .service
                .from("course_runs")
                .insert(json!({
                    "id": run,
                    "template_id": template,
                    "organisation_id": org,
                    "published": false,
                }))
                .execute()
                .await?,
            "Seed scoped past run",
        )?;

        let now = now_ms();
        let starts = format_utc_millis(now - 2 * 86_400_000)?;
        let ends = format_utc_millis(now - 86_400_000)?;
        checked(
            fixture
                .service
                .from("course_sessions")
                .insert(json!({
                    "course_run_id": run,
                    "starts_at": starts,
                    "ends_at": ends,
                }))
                .execute()
                .await?,
            "Seed actual historical session",
        )?;
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "course_run_id": run,
                    "title": "Fictional completed assignment",
                    "customer_name": "Fictional academy",
                    "delivery_type": "online",
                    "time_zone": "Europe/Berlin",
                    "status": "filled",
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional original net terms",
                }))
                .execute()
                .await?,
            "Seed scoped original agreement",
        )?;
        checked(
            fixture
                .service
                .from("job_sessions")
                .insert(json!({
                    "job_id": job,
                    "starts_at": starts,
                    "ends_at": ends,
                }))
                .execute()
                .await?,
            "Seed scoped teaching interval",
        )?;
        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": claim,
                    "job_id": job,
                    "lecturer_id": teacher.id,
                    "idempotency_key": random_uuid(),
                    "status": "confirmed",
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional original net terms",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "Seed immutable historic claim",
        )?;
        checked(
            fixture
                .service
                .from("assignment_sessions")
                .insert(json!({
                    "claim_id": claim,
                    "lecturer_id": teacher.id,
                    "starts_at": starts,
                    "ends_at": ends,
                }))
                .execute()
                .await?,
            "Seed actual accepted teaching block",
        )?;
        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": student.id,
                        "p_status": "completed",
                    }),
                )
                .await?,
            "Attest actual fictional completed attendance",
        )?;

        let workspace = checked(
            student
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
            "Own enrolled course workspace",
        )?;
        assert_eq!(workspace["id"], run);
        assert_eq!(workspace["access"]["learner"], true);

        assert_eq!(
            outsider
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?
                .error_code(),
            Some("42501"),
            "Unassociated participants cannot open another course workspace"
        );
        assert_eq!(
            student
                .client
                .from("course_runs")
                .select("id")
                .eq("id", &run)
                .execute()
                .await?
                .error_code(),
            Some("42501"),
            "A scoped learner cannot enumerate the operational course table"
        );

        let tasks = checked(
            student.client.rpc_empty("reviewable_courses").await?,
            "Actual review eligibility",
        )?;
        let tasks_arr = tasks
            .as_array()
            .ok_or_else(|| QaError::new("reviewable_courses must return array"))?;
        assert_eq!(tasks_arr.len(), 1);
        assert_eq!(tasks_arr[0]["lecturer_id"], teacher.id);

        let text = "Fictional feedback <script>stays text</script>";
        let review = checked(
            student
                .client
                .rpc(
                    "submit_course_review",
                    json!({
                        "p_course_run_id": run,
                        "p_lecturer_id": teacher.id,
                        "p_rating": 4,
                        "p_comment": text,
                        "p_version": 0,
                    }),
                )
                .await?,
            "Submit real bounded review",
        )?;
        let review_id = review
            .as_str()
            .ok_or_else(|| QaError::new("submit_course_review must return UUID string"))?
            .to_owned();

        assert_eq!(
            checked(
                peer.client
                    .rpc("profile_courses", json!({ "p_user_id": teacher.id }))
                    .await?,
                "A directory colleague cannot read another lecturer's course history",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                peer.client
                    .rpc("lecturer_reviews", json!({ "p_user_id": teacher.id }))
                    .await?,
                "A directory colleague cannot read another lecturer's course reviews",
            )?,
            json!([])
        );

        let ratings = checked(
            teacher
                .client
                .rpc("lecturer_reviews", json!({ "p_user_id": teacher.id }))
                .await?,
            "Read anonymous feedback on own teaching",
        )?;
        let ratings_arr = ratings
            .as_array()
            .ok_or_else(|| QaError::new("lecturer_reviews must return array"))?;
        assert_eq!(ratings_arr.len(), 1);
        assert_eq!(ratings_arr[0]["comment"], text);
        assert_eq!(ratings_arr[0]["reviewer_id"], Value::Null);
        assert_eq!(ratings_arr[0]["reviewer_label"], "participant");

        assert_eq!(
            checked(
                peer.client
                    .from("course_reviews")
                    .select("*")
                    .eq("id", &review_id)
                    .execute()
                    .await?,
                "Direct reviewer table denial",
            )?,
            json!([])
        );
        assert!(
            outsider
                .client
                .rpc(
                    "submit_course_review",
                    json!({
                        "p_course_run_id": run,
                        "p_lecturer_id": teacher.id,
                        "p_rating": 5,
                        "p_comment": "Forged",
                    }),
                )
                .await?
                .error
                .is_some()
        );

        // Known application conflicts must return once through the pinned REST
        // transport and preserve the accepted review.
        let stale_edit = timeout(
            Duration::from_secs(5),
            student.client.rpc(
                "submit_course_review",
                json!({
                    "p_course_run_id": run,
                    "p_lecturer_id": teacher.id,
                    "p_rating": 1,
                    "p_comment": "Stale",
                    "p_version": 0,
                }),
            ),
        )
        .await
        .map_err(|_| QaError::new("staleEdit timed out"))??;
        assert_eq!(stale_edit.status, 409);
        assert_eq!(stale_edit.error_code(), Some("PT409"));

        let stale_delete = timeout(
            Duration::from_secs(5),
            student.client.rpc(
                "delete_course_review",
                json!({
                    "p_review_id": review_id,
                    "p_version": 0,
                }),
            ),
        )
        .await
        .map_err(|_| QaError::new("staleDelete timed out"))??;
        assert_eq!(stale_delete.status, 409);
        assert_eq!(stale_delete.error_code(), Some("PT409"));

        let unchanged = checked(
            student.client.rpc_empty("reviewable_courses").await?,
            "Read unchanged reviewable_courses",
        )?;
        assert_eq!(unchanged[0]["review"]["comment"], text);
        assert_eq!(unchanged[0]["review"]["version"], 1);

        checked(
            admin
                .client
                .rpc(
                    "moderate_course_review",
                    json!({
                        "p_review_id": review_id,
                        "p_hidden": true,
                        "p_reason": "Fictional policy review",
                    }),
                )
                .await?,
            "password-only authentication hide",
        )?;
        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("lecturer_reviews", json!({ "p_user_id": teacher.id }))
                    .await?,
                "Hidden review privacy",
            )?,
            json!([])
        );
        checked(
            admin
                .client
                .rpc(
                    "moderate_course_review",
                    json!({
                        "p_review_id": review_id,
                        "p_hidden": false,
                        "p_reason": "Fictional review restored",
                    }),
                )
                .await?,
            "password-only authentication restore",
        )?;

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": student.id,
                        "p_status": "removed",
                    }),
                )
                .await?,
            "Revoke course membership",
        )?;
        assert_eq!(
            student
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?
                .error_code(),
            Some("42501"),
            "Course access is denied after enrolment is removed"
        );
        assert_eq!(
            checked(
                student.client.rpc_empty("reviewable_courses").await?,
                "No reviewable courses after enrolment removal",
            )?,
            json!([])
        );
        assert_eq!(
            student
                .client
                .rpc(
                    "submit_course_review",
                    json!({
                        "p_course_run_id": run,
                        "p_lecturer_id": teacher.id,
                        "p_rating": 5,
                        "p_comment": "Revoked participant",
                        "p_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let company_directory = checked(
            company.client.rpc_empty("people_directory").await?,
            "Separate company contact retains its staff directory",
        )?;
        let company_dir_arr = company_directory
            .as_array()
            .ok_or_else(|| QaError::new("company people_directory must return array"))?;
        assert_eq!(company_dir_arr.len(), 1);
        assert_eq!(company_dir_arr[0]["id"], teacher.id);
        assert!(company_dir_arr[0].get("readiness").is_none());

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": company.id,
                        "p_organisation_id": org,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Revoke scoped customer profile access",
        )?;
        assert_eq!(
            checked(
                company.client.rpc_empty("people_directory").await?,
                "Directory denied after company membership revocation",
            )?,
            json!([])
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &student.id)
                .execute()
                .await?,
            "Suspend scoped participant",
        )?;
        assert!(
            student
                .client
                .rpc(
                    "save_profile_details",
                    json!({
                        "p_payload": { "labels": ["forged"] },
                    }),
                )
                .await?
                .error
                .is_some()
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST profile labels and safe directory, real completed-course enrolment, restricted history, anonymous author-versioned reviews, password-only authentication moderation, cross-participant and existing-session revocation/suspension."
        );
        Ok(())
    })
    .await
    .expect("api_profiles failed");
}
