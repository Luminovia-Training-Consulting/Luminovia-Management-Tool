//! Course handover and licence downgrade/grace/expiry rehearsal helpers.

use super::CliError;
use super::rehearsal_stack::{
    Actor, LocalStackInfo, api_request, day_iso, expect_json, rand_uuid, run_psql,
};
use jiff::Timestamp;
use luminovia_backend::identifiers::is_uuid_any_case;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use serde_json::{Value, json};

pub async fn rehearse_course_handover(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    organisation: &str,
    admin: &Actor,
    teacher: &Actor,
    learner: &Actor,
    outside: &Actor,
) -> Result<String, CliError> {
    let rpc = |path: &str, actor: &Actor, input: &Value, expected: u16| {
        let url = format!("/rest/v1/rpc/{path}");
        let body = input.clone();
        let path_owned = path.to_owned();
        let actor_owned = actor.clone();
        async move {
            let resp = api_request(
                client,
                stack,
                reqwest::Method::POST,
                &url,
                Some(&actor_owned),
                Some(&body),
            )
            .await?;
            let st = resp.status().as_u16();
            if st != expected {
                return Err(CliError::new(format!(
                    "{path_owned} returned HTTP {st}, expected {expected}"
                )));
            }
            if expected == 200 {
                resp.json::<Value>()
                    .await
                    .map_err(|_| CliError::new(format!("{path_owned} invalid JSON")))
            } else {
                Ok(Value::Null)
            }
        }
    };

    let now = Timestamp::now();
    let start = day_iso(now, 10)?;
    let end = day_iso(now, 10)?;
    let creation = json!({
        "p_request_id": rand_uuid()?,
        "p_organisation_id": organisation,
        "p_template_id": null,
        "p_template_title": "Fictional Workshop",
        "p_payload": {
            "time_zone": "Australia/Brisbane",
            "delivery_type": "online",
            "venue": "",
            "sessions": [{ "starts_at": start, "ends_at": end }],
        },
    });
    rpc("academy_create_course_draft", learner, &creation, 403).await?;
    let draft = rpc("academy_create_course_draft", admin, &creation, 200).await?;
    let course = draft["course_run_id"]
        .as_str()
        .filter(|s| is_uuid_any_case(s))
        .ok_or_else(|| CliError::new("Missing course_run_id"))?
        .to_owned();
    if rpc("academy_create_course_draft", admin, &creation, 200).await? != draft {
        return Err(CliError::new("academy_create_course_draft retry mismatch"));
    }

    let publish = json!({ "p_course_id": course, "p_capacity": 2 });
    let enrol = json!({
        "p_course_run_id": course,
        "p_user_id": learner.id,
        "p_status": "enrolled",
    });
    let workspace = json!({ "p_run_id": course });
    rpc("academy_publish_course", admin, &publish, 409).await?;
    rpc("manage_course_enrolment", admin, &enrol, 409).await?;
    rpc("course_workspace", learner, &workspace, 403).await?;

    let assigned = rpc(
        "academy_assign_course_instructor",
        admin,
        &json!({
            "p_course_id": course,
            "p_instructor_id": teacher.id,
            "p_request_id": rand_uuid()?,
        }),
        200,
    )
    .await?;
    if assigned.get("status").and_then(Value::as_str) != Some("confirmed") {
        return Err(CliError::new("Instructor assignment not confirmed"));
    }
    rpc("academy_publish_course", teacher, &publish, 403).await?;
    let pub_res = rpc("academy_publish_course", admin, &publish, 200).await?;
    if pub_res != json!({ "published": true, "capacity": 2 }) {
        return Err(CliError::new("Unexpected publish response"));
    }
    rpc(
        "manage_course_enrolment",
        admin,
        &json!({
            "p_course_run_id": course,
            "p_user_id": outside.id,
            "p_status": "enrolled",
        }),
        403,
    )
    .await?;
    rpc("manage_course_enrolment", admin, &enrol, 204).await?;
    rpc("course_workspace", outside, &workspace, 403).await?;
    let enrolled = rpc("course_workspace", learner, &workspace, 200).await?;
    if enrolled["id"].as_str() != Some(course.as_str())
        || enrolled["access"]["learner"].as_bool() != Some(true)
        || enrolled["time_zone"].as_str() != Some("Australia/Brisbane")
    {
        return Err(CliError::new("Enrolled workspace mismatch"));
    }

    let quiz_config = json!({
        "p_run_id": course,
        "p_action": "quiz_config",
        "p_payload": {
            "questions": [{
                "prompt": "What is the fictional lesson's correct choice?",
                "options": ["Choice A", "Choice B"],
                "correct": 1,
            }],
            "published": true,
            "pass_percent": 80,
            "max_attempts": 2,
        },
        "p_expected_version": 0,
    });
    rpc("academy_learning_action", learner, &quiz_config, 403).await?;
    rpc("academy_learning_action", teacher, &quiz_config, 200).await?;
    let before = rpc("course_workspace", learner, &workspace, 200).await?;
    let quiz = &before["quiz"];
    if quiz["published"].as_bool() != Some(true) || quiz["questions"][0].get("correct").is_some() {
        return Err(CliError::new("Quiz visibility check failed"));
    }
    let attempt = json!({
        "p_run_id": course,
        "p_action": "quiz_attempt",
        "p_payload": { "answers": [1], "request_id": rand_uuid()? },
        "p_expected_version": quiz["version"],
    });
    rpc("academy_learning_action", outside, &attempt, 403).await?;
    rpc("academy_learning_action", learner, &attempt, 400).await?;

    let update_session_sql = Query::update()
        .table(("public", "course_sessions"))
        .value(
            "starts_at",
            Expr::from(Func::cust("now")).sub(Expr::val("5 minutes").cast_as("interval")),
        )
        .value(
            "ends_at",
            Expr::from(Func::cust("now")).add(Expr::val("55 minutes").cast_as("interval")),
        )
        .and_where(Expr::col("course_run_id").eq(Expr::val(course.as_str()).cast_as("uuid")))
        .returning_col("id")
        .to_string(PostgresQueryBuilder);
    if run_psql(&stack.project, &update_session_sql)
        .await?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count()
        != 1
    {
        return Err(CliError::new("Only the fictional session should start"));
    }
    let recorded = rpc("academy_learning_action", learner, &attempt, 200).await?;
    if recorded["score"].as_i64() != Some(100) || recorded["passed"].as_bool() != Some(true) {
        return Err(CliError::new("Quiz attempt score mismatch"));
    }
    if rpc("academy_learning_action", learner, &attempt, 200).await? != recorded {
        return Err(CliError::new("Quiz attempt idempotent replay mismatch"));
    }
    let after = rpc("course_workspace", learner, &workspace, 200).await?;
    if after["quiz"]["attempts"].as_i64() != Some(1)
        || after["quiz"]["passed"].as_bool() != Some(true)
        || after["quiz"]["last_score"].as_i64() != Some(100)
    {
        return Err(CliError::new("Quiz progress mismatch"));
    }
    Ok(course)
}

pub struct TransitionActors<'a> {
    pub admin: &'a Actor,
    pub learner: &'a Actor,
    pub outside: &'a Actor,
}

pub async fn verify_licence_transitions(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    run_id: &str,
    actors: &TransitionActors<'_>,
    terms: &mut Value,
    now: Timestamp,
) -> Result<(), CliError> {
    let TransitionActors {
        admin,
        learner,
        outside,
    } = *actors;
    let renew_terms = |next_terms: &Value| {
        let project = stack.project.clone();
        let raw = serde_json::to_string(next_terms).unwrap_or_default();
        async move {
            let sql = Query::select()
                .expr(
                    Func::cust("private.apply_verified_installation_licence")
                        .arg(Expr::val(raw).cast_as("jsonb")),
                )
                .to_string(PostgresQueryBuilder);
            run_psql(&project, &sql).await
        }
    };
    let capabilities = || {
        let client = client.clone();
        let stack = stack.clone();
        async move {
            expect_json(
                api_request(
                    &client,
                    &stack,
                    reqwest::Method::GET,
                    "/rest/v1/rpc/installation_capabilities",
                    None,
                    None,
                )
                .await?,
                200,
                None,
            )
            .await
        }
    };
    let workspace = |who: &Actor| {
        let client = client.clone();
        let stack = stack.clone();
        let path = format!("/rest/v1/rpc/course_workspace?p_run_id={run_id}");
        let who_owned = who.clone();
        async move {
            api_request(
                &client,
                &stack,
                reqwest::Method::GET,
                &path,
                Some(&who_owned),
                None,
            )
            .await
        }
    };
    let grades = || {
        let client = client.clone();
        let stack = stack.clone();
        let path = format!("/rest/v1/rpc/course_gradebook?p_run_id={run_id}");
        let admin_owned = admin.clone();
        async move {
            api_request(
                &client,
                &stack,
                reqwest::Method::GET,
                &path,
                Some(&admin_owned),
                None,
            )
            .await
        }
    };

    terms["issued_at"] = json!(day_iso(now, -19)?);
    terms["modules"] = json!(["lms-standard"]);
    renew_terms(terms).await?;
    if capabilities().await?["academy_standard_only"].as_bool() != Some(true) {
        return Err(CliError::new("Expected academy_standard_only: true"));
    }
    let std_ws = expect_json(workspace(learner).await?, 200, None).await?;
    if std_ws["lms_enabled"].as_bool() != Some(false)
        || std_ws["access"]["learner"].as_bool() != Some(true)
    {
        return Err(CliError::new("Standard workspace flags mismatch"));
    }
    if expect_json(workspace(outside).await?, 403, None).await?["code"].as_str() != Some("42501")
        || expect_json(grades().await?, 403, None).await?["code"].as_str() != Some("42501")
    {
        return Err(CliError::new(
            "Expected 42501 on restricted standard routes",
        ));
    }

    terms["issued_at"] = json!(day_iso(now, -18)?);
    terms["modules"] = json!(["lms"]);
    renew_terms(terms).await?;
    if !capabilities().await?["academy_standard_only"].is_null() {
        return Err(CliError::new("academy_standard_only should be absent"));
    }
    if expect_json(workspace(learner).await?, 200, None).await?["lms_enabled"].as_bool()
        != Some(true)
        || grades().await?.status().as_u16() != 200
    {
        return Err(CliError::new("Expected reactivated LMS access"));
    }

    terms["issued_at"] = json!(day_iso(now, -17)?);
    terms["starts_at"] = json!(day_iso(now, -16)?);
    terms["expires_at"] = json!(day_iso(now, -5)?);
    terms["grace_until"] = json!(day_iso(now, 10)?);
    terms["modules"] = json!(["lms-standard"]);
    renew_terms(terms).await?;
    if capabilities().await?["licence_status"].as_str() != Some("grace")
        || expect_json(workspace(learner).await?, 200, None).await?["lms_enabled"].as_bool()
            != Some(false)
    {
        return Err(CliError::new("Expected grace state"));
    }
    let grace_write = api_request(
        client,
        stack,
        reqwest::Method::POST,
        "/rest/v1/rpc/academy_learning_action",
        Some(learner),
        Some(&json!({
            "p_run_id": run_id,
            "p_action": "feedback",
            "p_payload": { "rating": 4, "comment": "Fictional feedback" },
            "p_expected_version": 0,
        })),
    )
    .await?;
    if expect_json(grace_write, 403, None).await?["code"].as_str() != Some("42501") {
        return Err(CliError::new("Grace write must be denied"));
    }

    terms["issued_at"] = json!(day_iso(now, -15)?);
    terms["starts_at"] = json!(day_iso(now, -14)?);
    terms["expires_at"] = json!(day_iso(now, -13)?);
    terms["grace_until"] = json!(day_iso(now, -12)?);
    terms["modules"] = json!(["lms-standard"]);
    renew_terms(terms).await?;
    if capabilities().await?["licence_status"].as_str() != Some("expired")
        || expect_json(workspace(learner).await?, 403, None).await?["code"].as_str()
            != Some("42501")
    {
        return Err(CliError::new("Expired state must deny workspace"));
    }

    terms["issued_at"] = json!(day_iso(now, -11)?);
    terms["starts_at"] = json!(day_iso(now, -10)?);
    terms["expires_at"] = json!(day_iso(now, 20)?);
    terms["grace_until"] = json!(day_iso(now, 30)?);
    terms["modules"] = json!(["lms"]);
    renew_terms(terms).await?;
    if capabilities().await?["licence_status"].as_str() != Some("active")
        || expect_json(workspace(learner).await?, 200, None).await?["lms_enabled"].as_bool()
            != Some(true)
        || grades().await?.status().as_u16() != 200
    {
        return Err(CliError::new("Reactivation after expiry failed"));
    }
    Ok(())
}
