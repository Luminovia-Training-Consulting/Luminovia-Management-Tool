//! Ported from `scripts/operations-api-check.mjs`.
//! Real Auth/HTTP checks for private customer data, reusable courses and actual course runs.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{ApiFixture, ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

fn require_participant_denial(response: &ApiResponse<Value>) {
    assert_eq!(response.status, 403);
    assert_eq!(response.error_code(), Some("42501"));
    assert!(response.data.is_none());
}

fn push_id(list: &Mutex<Vec<String>>, id: String) {
    list.lock().expect("fixture id list mutex").push(id);
}

fn take_ids(list: &Mutex<Vec<String>>) -> Vec<String> {
    std::mem::take(&mut *list.lock().expect("fixture id list mutex"))
}

fn extract_ids(rows: &Value) -> Vec<String> {
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

async fn cleanup_operation_fixtures(
    fixture: &ApiFixture,
    jobs: &[String],
    runs: &[String],
    templates: &[String],
    orgs: &[String],
    company_id: &str,
    participant_id: &str,
) -> Result<(), QaError> {
    let service = &fixture.service;
    if !jobs.is_empty() {
        let job_refs: Vec<&str> = jobs.iter().map(String::as_str).collect();
        let claims = checked(
            service
                .from("job_claims")
                .select("id")
                .in_list("job_id", &job_refs)
                .execute()
                .await?,
            "Find temporary claims",
        )?;
        let ids = extract_ids(&claims);
        if !ids.is_empty() {
            let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            checked(
                service
                    .from("assignment_sessions")
                    .delete()
                    .in_list("claim_id", &id_refs)
                    .execute()
                    .await?,
                "Delete only QA allocations",
            )?;
            checked(
                service
                    .from("claim_events")
                    .delete()
                    .in_list("claim_id", &id_refs)
                    .execute()
                    .await?,
                "Delete only QA claim events",
            )?;
            checked(
                service
                    .from("notifications")
                    .delete()
                    .in_list("resource_id", &id_refs)
                    .execute()
                    .await?,
                "Delete only QA notifications",
            )?;
            checked(
                service
                    .from("job_claims")
                    .delete()
                    .in_list("id", &id_refs)
                    .execute()
                    .await?,
                "Delete only QA claims",
            )?;
        }
        let rooms = checked(
            service
                .from("chat_rooms")
                .select("id")
                .in_list("job_id", &job_refs)
                .execute()
                .await?,
            "Find temporary course rooms",
        )?;
        let room_ids = extract_ids(&rooms);
        if !room_ids.is_empty() {
            let room_refs: Vec<&str> = room_ids.iter().map(String::as_str).collect();
            checked(
                service
                    .from("chat_members")
                    .delete()
                    .in_list("room_id", &room_refs)
                    .execute()
                    .await?,
                "Delete QA memberships",
            )?;
            checked(
                service
                    .from("chat_rooms")
                    .delete()
                    .in_list("id", &room_refs)
                    .execute()
                    .await?,
                "Delete QA rooms",
            )?;
        }
        checked(
            service
                .from("job_sessions")
                .delete()
                .in_list("job_id", &job_refs)
                .execute()
                .await?,
            "Delete QA job sessions",
        )?;
        checked(
            service
                .from("jobs")
                .delete()
                .in_list("id", &job_refs)
                .execute()
                .await?,
            "Delete QA jobs",
        )?;
    }
    if !runs.is_empty() {
        let run_refs: Vec<&str> = runs.iter().map(String::as_str).collect();
        let extra_rooms = checked(
            service
                .from("chat_rooms")
                .select("id")
                .in_list("course_run_id", &run_refs)
                .execute()
                .await?,
            "Find scoped participant rooms",
        )?;
        let extra_room_ids = extract_ids(&extra_rooms);
        if !extra_room_ids.is_empty() {
            let room_refs: Vec<&str> = extra_room_ids.iter().map(String::as_str).collect();
            checked(
                service
                    .from("chat_members")
                    .delete()
                    .in_list("room_id", &room_refs)
                    .execute()
                    .await?,
                "Delete only scoped participant memberships",
            )?;
            checked(
                service
                    .from("chat_rooms")
                    .delete()
                    .in_list("id", &room_refs)
                    .execute()
                    .await?,
                "Delete scoped participant rooms",
            )?;
        }
        checked(
            service
                .from("course_enrolments")
                .delete()
                .eq("user_id", participant_id)
                .in_list("course_run_id", &run_refs)
                .execute()
                .await?,
            "Delete exact fictional participant enrolment history",
        )?;
        checked(
            service
                .from("course_sessions")
                .delete()
                .in_list("course_run_id", &run_refs)
                .execute()
                .await?,
            "Delete QA course sessions",
        )?;
        checked(
            service
                .from("course_runs")
                .delete()
                .in_list("id", &run_refs)
                .execute()
                .await?,
            "Delete QA course runs",
        )?;
    }
    if !templates.is_empty() {
        let template_refs: Vec<&str> = templates.iter().map(String::as_str).collect();
        checked(
            service
                .from("course_templates")
                .delete()
                .in_list("id", &template_refs)
                .execute()
                .await?,
            "Delete QA templates",
        )?;
    }
    if !orgs.is_empty() {
        let org_sql = orgs.iter().map(|o| q(o)).collect::<Vec<_>>().join(",");
        fixture
            .sql(&format!(
                "delete from private.company_premium_audit where organisation_id in({org_sql});"
            ))
            .await?;
        let org_refs: Vec<&str> = orgs.iter().map(String::as_str).collect();
        checked(
            service
                .from("client_organisation_memberships")
                .delete()
                .eq("user_id", company_id)
                .in_list("organisation_id", &org_refs)
                .execute()
                .await?,
            "Delete exact fictional company memberships",
        )?;
        checked(
            service
                .from("organisations")
                .delete()
                .in_list("id", &org_refs)
                .execute()
                .await?,
            "Delete QA organisations",
        )?;
    }
    Ok(())
}

async fn check_direct_company_rows_empty(who: &TestActor, org: &str) -> Result<(), QaError> {
    for resp in [
        who.client
            .from("organisation_contacts")
            .select("id")
            .eq("organisation_id", org)
            .execute()
            .await?,
        who.client
            .from("organisation_private_details")
            .select("organisation_id")
            .eq("organisation_id", org)
            .execute()
            .await?,
    ] {
        assert_eq!(checked(resp, "Private company data")?, json!([]));
    }
    Ok(())
}

async fn check_direct_company_rows_denied(who: &TestActor, org: &str) -> Result<(), QaError> {
    for resp in [
        who.client
            .from("organisation_contacts")
            .select("id")
            .eq("organisation_id", org)
            .execute()
            .await?,
        who.client
            .from("organisation_private_details")
            .select("organisation_id")
            .eq("organisation_id", org)
            .execute()
            .await?,
    ] {
        require_participant_denial(&resp);
    }
    Ok(())
}

#[tokio::test]
async fn api_operations() {
    if !qa::require_portal_test_mode("api_operations") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let orgs = Arc::new(Mutex::new(Vec::<String>::new()));
        let templates = Arc::new(Mutex::new(Vec::<String>::new()));
        let runs = Arc::new(Mutex::new(Vec::<String>::new()));
        let jobs = Arc::new(Mutex::new(Vec::<String>::new()));
        let tag = random_uuid();
        let mut count: usize = 0;

        let admin = fixture.actor("operations-admin", "admin").await?;
        let lecturer = fixture.actor("operations-lecturer", "lecturer").await?;
        let participant = fixture.actor("operations-participant", "participant").await?;
        let company = fixture.actor("operations-company", "client").await?;
        fixture.seed_clean_cv(&lecturer.id).await?;
        fixture.seed_active_contract(&lecturer.id).await?;

        {
            let fixture_ref = fixture.clone();
            let jobs = Arc::clone(&jobs);
            let runs = Arc::clone(&runs);
            let templates = Arc::clone(&templates);
            let orgs = Arc::clone(&orgs);
            let company_id = company.id.clone();
            let participant_id = participant.id.clone();
            fixture.defer(async move {
                let job_list = take_ids(&jobs);
                let run_list = take_ids(&runs);
                let template_list = take_ids(&templates);
                let org_list = take_ids(&orgs);
                cleanup_operation_fixtures(
                    &fixture_ref,
                    &job_list,
                    &run_list,
                    &template_list,
                    &org_list,
                    &company_id,
                    &participant_id,
                )
                .await
            });
        }

        fixture.password_only(&admin.client).await?;

        let private_notes = format!("Private customer note {tag}");
        let base = json!({
            "name": format!("Fictional operations {tag}"),
            "country": "DE",
            "time_zone": "Europe/Berlin",
            "city": "Fiktivstadt",
            "industry": "Training",
            "tags": ["Linux", "Python"],
            "private_notes": private_notes,
            "archived": false,
        });

        // 1. Password-only lecturers cannot mutate customers/courses
        assert!(
            lecturer
                .client
                .rpc(
                    "save_course_template",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": { "title": "Forged" },
                    }),
                )
                .await?
                .error
                .is_some()
        );
        assert!(
            lecturer
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": base,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        count += 1;
        println!("PASS Password-only lecturers cannot mutate customers/courses");

        // 2. Password-only admin creates organisation, private notes and business contact
        let org = checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({ "p_id": Value::Null, "p_payload": base }),
                )
                .await?,
            "Create organisation",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("save_organisation must return UUID"))?
        .to_owned();
        push_id(&orgs, org.clone());

        let contact = checked(
            admin
                .client
                .rpc(
                    "save_organisation_contact",
                    json!({
                        "p_id": Value::Null,
                        "p_organisation_id": org,
                        "p_payload": {
                            "name": "Fiktive Ansprechperson",
                            "position": "Kursplanung",
                            "email": "contact@example.invalid",
                            "phone": "+490000000",
                            "notes": format!("Private contact {tag}"),
                        },
                    }),
                )
                .await?,
            "Create private contact",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("save_organisation_contact must return UUID"))?
        .to_owned();

        let saved_notes = checked(
            admin
                .client
                .from("organisation_private_details")
                .select("private_notes")
                .eq("organisation_id", &org)
                .single()
                .execute()
                .await?,
            "Read authorised notes",
        )?;
        assert_eq!(saved_notes["private_notes"], base["private_notes"]);
        count += 1;
        println!("PASS Password-only admin creates organisation, private notes and business contact");

        // 3. Invalid timezone/contact cannot partially commit
        let mut bad_tz_payload = base.clone();
        let bad_tz_name = format!("Bad timezone {tag}");
        bad_tz_payload["name"] = json!(bad_tz_name);
        bad_tz_payload["time_zone"] = json!("Invalid/Zone");
        assert!(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": bad_tz_payload,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let rollback_rows = checked(
            fixture
                .service
                .from("organisations")
                .select("id")
                .eq("name", &bad_tz_name)
                .execute()
                .await?,
            "Check rollback",
        )?;
        assert_eq!(
            rollback_rows
                .as_array()
                .ok_or_else(|| QaError::new("Expected array for rollback check"))?
                .len(),
            0
        );
        assert!(
            admin
                .client
                .rpc(
                    "save_organisation_contact",
                    json!({
                        "p_id": Value::Null,
                        "p_organisation_id": org,
                        "p_payload": { "name": "Bad", "email": "javascript:invalid" },
                    }),
                )
                .await?
                .error
                .is_some()
        );
        count += 1;
        println!("PASS Invalid timezone/contact cannot partially commit");

        let topic_rows = checked(
            fixture
                .service
                .from("topics")
                .select("id")
                .limit(1)
                .execute()
                .await?,
            "Read fixture topic",
        )?;
        let topic = topic_rows
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|row| row.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(ref topic_id) = topic {
            checked(
                lecturer
                    .client
                    .from("lecturer_topics")
                    .insert(json!({
                        "user_id": lecturer.id,
                        "topic_id": topic_id,
                    }))
                    .execute()
                    .await?,
                "Declare own expertise for the scheduled topic",
            )?;
            let service = fixture.service.clone();
            let lecturer_id = lecturer.id.clone();
            let topic_id_owned = topic_id.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("lecturer_topics")
                        .delete()
                        .eq("user_id", &lecturer_id)
                        .eq("topic_id", &topic_id_owned)
                        .execute()
                        .await?,
                    "Remove own course expertise fixture",
                )?;
                Ok(())
            });
        }

        let topic_ids: Vec<String> = topic.into_iter().collect();
        let course = json!({
            "title": format!("Fictional course {tag}"),
            "description": "Reusable course description",
            "syllabus": r#"echo "<script>text only</script>""#,
            "prerequisites": "Shell basics",
            "topic_ids": topic_ids,
            "archived": false,
        });

        // 4. Reusable course template persists syllabus and dynamic topics
        let template = checked(
            admin
                .client
                .rpc(
                    "save_course_template",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": course,
                    }),
                )
                .await?,
            "Create course template",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("save_course_template must return UUID"))?
        .to_owned();
        push_id(&templates, template.clone());

        let saved_template = checked(
            admin
                .client
                .from("course_templates")
                .select("syllabus,course_template_topics(*)")
                .eq("id", &template)
                .single()
                .execute()
                .await?,
            "Read template",
        )?;
        assert_eq!(saved_template["syllabus"], course["syllabus"]);
        assert_eq!(
            saved_template["course_template_topics"]
                .as_array()
                .ok_or_else(|| QaError::new("Expected course_template_topics array"))?
                .len(),
            topic_ids.len()
        );
        count += 1;
        println!("PASS Reusable course template persists syllabus and dynamic topics");

        // 5. Template planning defaults stay private and support optional updates
        let budget = json!({ "amount": 1250.45, "currency": "EUR" });
        let target = json!({ "p_template_id": template });
        let mut with_budget = course.clone();
        with_budget["planning_budget"] = budget.clone();
        checked(
            admin
                .client
                .rpc(
                    "save_course_template",
                    json!({ "p_id": template, "p_payload": with_budget }),
                )
                .await?,
            "Set template budget",
        )?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("course_template_planning_budget", target.clone())
                    .await?,
                "Read template budget",
            )?,
            budget
        );
        assert_eq!(
            checked(
                lecturer
                    .client
                    .rpc("course_template_planning_budget", target.clone())
                    .await?,
                "Hide template budget from lecturer",
            )?,
            Value::Null
        );
        require_participant_denial(
            &participant
                .client
                .rpc("course_template_planning_budget", target.clone())
                .await?,
        );
        assert_eq!(
            checked(
                company
                    .client
                    .rpc("course_template_planning_budget", target.clone())
                    .await?,
                "Hide unrelated template budget from company",
            )?,
            Value::Null
        );
        checked(
            admin
                .client
                .rpc(
                    "save_course_template",
                    json!({ "p_id": template, "p_payload": course }),
                )
                .await?,
            "Save template without a budget change",
        )?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("course_template_planning_budget", target.clone())
                    .await?,
                "Preserve template budget",
            )?,
            budget
        );
        for rate_unit in ["per_hour", "per_day", "per_teaching_unit"] {
            let rate = json!({
                "amount": 1250.45,
                "currency": "EUR",
                "rate_unit": rate_unit,
            });
            let mut with_rate = course.clone();
            with_rate["planning_budget"] = rate.clone();
            checked(
                admin
                    .client
                    .rpc(
                        "save_course_template",
                        json!({ "p_id": template, "p_payload": with_rate }),
                    )
                    .await?,
                "Set template rate and basis",
            )?;
            assert_eq!(
                checked(
                    admin
                        .client
                        .rpc("course_template_planning_budget", target.clone())
                        .await?,
                    "Read template rate and basis",
                )?,
                rate
            );
            assert_eq!(
                checked(
                    lecturer
                        .client
                        .rpc("course_template_planning_budget", target.clone())
                        .await?,
                    "Hide the stored template rate from lecturer",
                )?,
                Value::Null
            );
        }
        for bad_budget in [
            json!({ "amount": 1250.455, "currency": "EUR" }),
            json!({ "amount": 1250.45, "currency": "EUR", "rate_unit": "per_month" }),
            json!({ "amount": 1250.45, "currency": "EUR", "platform_percent": 10 }),
        ] {
            let mut bad_payload = course.clone();
            bad_payload["planning_budget"] = bad_budget;
            assert_eq!(
                admin
                    .client
                    .rpc(
                        "save_course_template",
                        json!({ "p_id": template, "p_payload": bad_payload }),
                    )
                    .await?
                    .error_code(),
                Some("22023")
            );
        }
        let mut cleared_payload = course.clone();
        cleared_payload["planning_budget"] = Value::Null;
        checked(
            admin
                .client
                .rpc(
                    "save_course_template",
                    json!({ "p_id": template, "p_payload": cleared_payload }),
                )
                .await?,
            "Clear template budget",
        )?;
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("course_template_planning_budget", target)
                    .await?,
                "Read cleared budget",
            )?,
            Value::Null
        );
        count += 1;
        println!("PASS Template planning defaults stay private and support optional updates");

        let day_ms: i64 = 86_400_000;
        let first_ms = ((now_ms() + 80 * day_ms).div_euclid(day_ms)) * day_ms + 8 * 3_600_000;
        let mut sessions = Vec::with_capacity(2);
        for day in 0..2 {
            let start = format_utc_millis(first_ms + day * day_ms)?;
            let end = format_utc_millis(first_ms + day * day_ms + 5 * 3_600_000)?;
            sessions.push(json!({ "starts_at": start, "ends_at": end }));
        }
        let run_payload = json!({
            "template_id": template,
            "organisation_id": org,
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "venue": "Private course access supplied separately",
            "published": false,
            "archived": false,
            "sessions": sessions,
        });

        // 6. Draft run, sessions and template denied to unassigned lecturer and participant
        let run = checked(
            admin
                .client
                .rpc(
                    "save_course_run",
                    json!({ "p_id": Value::Null, "p_payload": run_payload }),
                )
                .await?,
            "Create actual run",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("save_course_run must return UUID"))?
        .to_owned();
        push_id(&runs, run.clone());

        for who in [&lecturer, &participant] {
            let queries = [
                who.client
                    .from("course_runs")
                    .select("id")
                    .eq("id", &run)
                    .execute()
                    .await?,
                who.client
                    .from("course_templates")
                    .select("id")
                    .eq("id", &template)
                    .execute()
                    .await?,
                who.client
                    .from("course_sessions")
                    .select("id")
                    .eq("course_run_id", &run)
                    .execute()
                    .await?,
            ];
            if who.id == lecturer.id {
                for resp in queries {
                    assert_eq!(checked(resp, "Draft course RLS")?, json!([]));
                }
            } else {
                for resp in queries {
                    require_participant_denial(&resp);
                }
            }
        }
        count += 1;
        println!("PASS Draft run, sessions and template denied to unassigned lecturer and participant");

        // 7. Legacy course visibility remains private before assignment
        checked(
            admin
                .client
                .rpc(
                    "set_course_visibility",
                    json!({
                        "p_id": run,
                        "p_published": true,
                        "p_archived": false,
                    }),
                )
                .await?,
            "Publish course",
        )?;
        let admin_run = checked(
            admin
                .client
                .from("course_runs")
                .select("*,course_sessions(*)")
                .eq("id", &run)
                .single()
                .execute()
                .await?,
            "Admin reads the course schedule",
        )?;
        assert_eq!(
            admin_run["course_sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("Expected course_sessions array"))?
                .len(),
            2
        );
        assert_eq!(
            checked(
                lecturer
                    .client
                    .from("course_runs")
                    .select("id")
                    .eq("id", &run)
                    .execute()
                    .await?,
                "Legacy visibility grants no lecturer preview",
            )?,
            json!([])
        );
        check_direct_company_rows_empty(&lecturer, &org).await?;
        check_direct_company_rows_denied(&participant, &org).await?;
        require_participant_denial(
            &participant
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
        );
        count += 1;
        println!("PASS Legacy course visibility remains private before assignment");

        // 8. Safe template/run copies omit assignments, contracts and chat members
        let copy_template = checked(
            admin
                .client
                .rpc(
                    "duplicate_course_template",
                    json!({
                        "p_id": template,
                        "p_title": format!("Safe copy {tag}"),
                    }),
                )
                .await?,
            "Duplicate template",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("duplicate_course_template must return UUID"))?
        .to_owned();
        push_id(&templates, copy_template.clone());
        let copied_template = checked(
            fixture
                .service
                .from("course_templates")
                .select("syllabus")
                .eq("id", &copy_template)
                .single()
                .execute()
                .await?,
            "Read template copy",
        )?;
        assert_eq!(copied_template["syllabus"], course["syllabus"]);

        let copy_run = checked(
            admin
                .client
                .rpc("duplicate_course_run", json!({ "p_id": run }))
                .await?,
            "Duplicate run",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("duplicate_course_run must return UUID"))?
        .to_owned();
        push_id(&runs, copy_run.clone());
        let copied = checked(
            fixture
                .service
                .from("course_runs")
                .select("published,course_sessions(*)")
                .eq("id", &copy_run)
                .single()
                .execute()
                .await?,
            "Read unpublished run copy",
        )?;
        assert_eq!(copied["published"], false);
        assert_eq!(
            copied["course_sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("Expected copied course_sessions"))?
                .len(),
            2
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .from("jobs")
                    .select("id")
                    .eq("course_run_id", &copy_run)
                    .execute()
                    .await?,
                "No copied jobs",
            )?
            .as_array()
            .ok_or_else(|| QaError::new("Expected jobs array"))?
            .len(),
            0
        );
        assert_eq!(
            checked(
                lecturer
                    .client
                    .from("course_runs")
                    .select("id")
                    .eq("id", &copy_run)
                    .execute()
                    .await?,
                "Unpublished copy privacy",
            )?
            .as_array()
            .ok_or_else(|| QaError::new("Expected lecturer course_runs array"))?
            .len(),
            0
        );
        count += 1;
        println!("PASS Safe template/run copies omit assignments, contracts and chat members");

        // 9. Overlapping sessions roll back the entire existing schedule change
        let before_schedule = checked(
            fixture
                .service
                .from("course_sessions")
                .select("id,starts_at,ends_at")
                .eq("course_run_id", &copy_run)
                .order("starts_at", true)
                .execute()
                .await?,
            "Read complete schedule",
        )?;
        let mut overlapping_payload = run_payload.clone();
        overlapping_payload["sessions"] = json!([sessions[0], sessions[0]]);
        assert!(
            admin
                .client
                .rpc(
                    "save_course_run",
                    json!({
                        "p_id": copy_run,
                        "p_payload": overlapping_payload,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let after_schedule = checked(
            fixture
                .service
                .from("course_sessions")
                .select("id,starts_at,ends_at")
                .eq("course_run_id", &copy_run)
                .order("starts_at", true)
                .execute()
                .await?,
            "Read rolled-back schedule",
        )?;
        assert_eq!(after_schedule, before_schedule);
        count += 1;
        println!("PASS Overlapping sessions roll back the entire existing schedule change");

        // 10. Confirmed assignment freezes linked course schedule and accepted commercial deal
        let job = random_uuid();
        push_id(&jobs, job.clone());
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "course_run_id": run,
                    "title": format!("Bound assignment {tag}"),
                    "description": "Fictional accepted assignment",
                    "customer_name": base["name"],
                    "delivery_type": "online",
                    "location": "Online",
                    "time_zone": "Europe/Berlin",
                    "status": "published",
                    "amount": 500,
                    "total_amount": 1000,
                    "currency": "EUR",
                    "rate_unit": "per_day",
                    "terms": "Fixed accepted terms",
                    "terms_version": 1,
                    "requires_contract": false,
                    "created_by": admin.id,
                }))
                .execute()
                .await?,
            "Create scoped job",
        )?;
        let course_sessions = checked(
            fixture
                .service
                .from("course_sessions")
                .select("*")
                .eq("course_run_id", &run)
                .execute()
                .await?,
            "Get bound sessions",
        )?;
        let job_session_rows: Vec<Value> = course_sessions
            .as_array()
            .ok_or_else(|| QaError::new("course_sessions must be array"))?
            .iter()
            .map(|s| {
                json!({
                    "job_id": job,
                    "course_session_id": s["id"],
                    "starts_at": s["starts_at"],
                    "ends_at": s["ends_at"],
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("job_sessions")
                .insert(Value::Array(job_session_rows))
                .execute()
                .await?,
            "Link job sessions",
        )?;

        let claim = checked(
            lecturer
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": 1,
                    }),
                )
                .await?,
            "Claim full block",
        )?;
        assert_eq!(claim["status"], "confirmed");

        let assigned = checked(
            lecturer
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
            "Assigned lecturer reads the privacy-preserving course workspace",
        )?;
        assert_eq!(assigned["id"], run);
        assert_eq!(
            assigned["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("assigned sessions must be array"))?
                .len(),
            2
        );
        assert_eq!(assigned["venue"], "");
        assert_eq!(assigned["contact"], Value::Null);
        assert_eq!(
            checked(
                lecturer
                    .client
                    .from("course_runs")
                    .select("id")
                    .eq("id", &run)
                    .execute()
                    .await?,
                "Hide raw course rows while the customer identity is withheld",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                lecturer
                    .client
                    .from("organisations")
                    .select("name")
                    .eq("id", &org)
                    .execute()
                    .await?,
                "Keep customer identity hidden before the reveal window",
            )?,
            json!([])
        );
        check_direct_company_rows_empty(&lecturer, &org).await?;

        let mut single_session_payload = run_payload.clone();
        single_session_payload["sessions"] = json!([sessions[0]]);
        let locked_run_err = admin
            .client
            .rpc(
                "save_course_run",
                json!({ "p_id": run, "p_payload": single_session_payload }),
            )
            .await?
            .error;
        assert_eq!(
            locked_run_err.as_ref().map(|e| e.message.as_str()),
            Some("course_locked")
        );

        let venue = "Updated fictional course access details";
        let mut updated_run_payload = run_payload.clone();
        updated_run_payload["published"] = json!(true);
        updated_run_payload["venue"] = json!(venue);
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc(
                        "save_course_run",
                        json!({ "p_id": run, "p_payload": updated_run_payload }),
                    )
                    .await?,
                "Update the assigned course venue",
            )?,
            run
        );
        let updated_workspace = checked(
            lecturer
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
            "Course workspace preserves the booked sessions without revealing the customer",
        )?;
        assert_eq!(updated_workspace["sessions"], assigned["sessions"]);
        assert_eq!(updated_workspace["venue"], "");
        assert_eq!(updated_workspace["contact"], Value::Null);

        let mut altered_course = course.clone();
        altered_course["title"] = json!("Silently altered course");
        let locked_template_err = admin
            .client
            .rpc(
                "save_course_template",
                json!({ "p_id": template, "p_payload": altered_course }),
            )
            .await?
            .error;
        assert_eq!(
            locked_template_err.as_ref().map(|e| e.message.as_str()),
            Some("course_locked")
        );

        assert!(
            admin
                .client
                .rpc(
                    "set_course_visibility",
                    json!({
                        "p_id": run,
                        "p_published": false,
                        "p_archived": true,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let claim_id = claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim missing claim_id"))?;
        let saved_claim = checked(
            lecturer
                .client
                .from("job_claims")
                .select("total_amount,terms")
                .eq("id", claim_id)
                .single()
                .execute()
                .await?,
            "Check immutable accepted offer",
        )?;
        let saved_total = saved_claim["total_amount"]
            .as_f64()
            .or_else(|| {
                saved_claim["total_amount"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
            })
            .ok_or_else(|| QaError::new("job_claims.total_amount must be numeric"))?;
        assert_eq!(saved_total, 1000.0);
        assert_eq!(saved_claim["terms"], "Fixed accepted terms");
        count += 1;
        println!(
            "PASS Confirmed assignment freezes linked course schedule and accepted commercial deal"
        );

        // 11. An enrolled participant gets course and chat scope through Premium and loses both on removal
        let room_title = format!("Participant {tag}");
        let room_args = json!({
            "p_title": room_title,
            "p_member_ids": [participant.id],
            "p_kind": "participant_course",
            "p_job_id": job,
        });
        require_participant_denial(&admin.client.rpc("create_chat_group", room_args.clone()).await?);
        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": company.id,
                        "p_organisation_id": org,
                        "p_remove": false,
                    }),
                )
                .await?,
            "Link the actual customer actor",
        )?;
        fixture
            .enable_premium_and_link_participant(&admin, &company, &participant, &org)
            .await?;

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": participant.id,
                        "p_status": "enrolled",
                    }),
                )
                .await?,
            "Enrol the consenting participant in the assigned course",
        )?;
        let room = checked(
            admin.client.rpc("create_chat_group", room_args).await?,
            "Create the scoped course channel",
        )?;
        let own_workspace = checked(
            participant
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
            "Read enrolled course through the participant projection",
        )?;
        assert_eq!(own_workspace["id"], run);
        assert_eq!(own_workspace["access"]["learner"], true);
        require_participant_denial(
            &participant
                .client
                .rpc("course_workspace", json!({ "p_run_id": copy_run }))
                .await?,
        );
        require_participant_denial(
            &participant
                .client
                .from("course_runs")
                .select("id")
                .eq("id", &run)
                .execute()
                .await?,
        );
        require_participant_denial(
            &participant
                .client
                .from("jobs")
                .select("id")
                .eq("id", &job)
                .execute()
                .await?,
        );
        assert_eq!(
            checked(
                participant
                    .client
                    .rpc("course_chat_rooms", json!({ "p_run_id": run }))
                    .await?,
                "Read course chat rooms",
            )?,
            json!([{ "id": room, "title": room_title, "can_post": true }])
        );

        checked(
            admin
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": run,
                        "p_user_id": participant.id,
                        "p_status": "removed",
                    }),
                )
                .await?,
            "Revoke the exact participant enrolment",
        )?;
        require_participant_denial(
            &participant
                .client
                .rpc("course_workspace", json!({ "p_run_id": run }))
                .await?,
        );
        require_participant_denial(
            &participant
                .client
                .rpc("course_chat_rooms", json!({ "p_run_id": run }))
                .await?,
        );
        count += 1;
        println!(
            "PASS An enrolled participant gets course and chat scope through Premium and loses both on removal"
        );

        // 12. Contact updates/archive and organisation archive are recoverable and audited
        checked(
            admin
                .client
                .rpc(
                    "save_organisation_contact",
                    json!({
                        "p_id": contact,
                        "p_organisation_id": org,
                        "p_payload": {
                            "name": "Updated contact",
                            "position": "Planning",
                            "email": "updated@example.invalid",
                            "phone": "",
                            "notes": "Updated private note",
                            "archived": true,
                        },
                    }),
                )
                .await?,
            "Archive contact",
        )?;
        let archived_contact = checked(
            admin
                .client
                .from("organisation_contacts")
                .select("archived_at")
                .eq("id", &contact)
                .single()
                .execute()
                .await?,
            "Read archive",
        )?;
        assert!(
            archived_contact["archived_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );

        let mut archived_org = base.clone();
        archived_org["archived"] = json!(true);
        checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({ "p_id": org, "p_payload": archived_org }),
                )
                .await?,
            "Archive directory entity",
        )?;
        let mut restored_org = base.clone();
        restored_org["archived"] = json!(false);
        checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({ "p_id": org, "p_payload": restored_org }),
                )
                .await?,
            "Restore directory entity",
        )?;
        let restored = checked(
            admin
                .client
                .from("organisations")
                .select("archived_at")
                .eq("id", &org)
                .single()
                .execute()
                .await?,
            "Read restored",
        )?;
        assert_eq!(restored["archived_at"], Value::Null);

        let audit = checked(
            fixture
                .service
                .from("audit_events")
                .select("action,details")
                .eq("actor_id", &admin.id)
                .execute()
                .await?,
            "Read operation audit",
        )?;
        assert!(
            audit
                .as_array()
                .ok_or_else(|| QaError::new("Expected audit_events array"))?
                .len()
                >= 9
        );
        assert!(
            !audit.to_string().contains(&private_notes),
            "Audit metadata does not duplicate private note text"
        );
        count += 1;
        println!("PASS Contact updates/archive and organisation archive are recoverable and audited");

        println!(
            "PASS: {count} real password-only operations API cases; private customer/contact boundaries, reusable content, safe copies, publication/enrolment/revocation and immutable accepted course blocks."
        );
        Ok(())
    })
    .await
    .expect("api_operations failed");
}
