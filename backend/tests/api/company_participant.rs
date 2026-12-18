//! Ported from `scripts/company-participant-api-check.mjs`.
//! Actual Auth/REST regression for organisation decisions and whole-course self-cancellation.
//! The canonical test runner owns the disposable stack; all identities and resources are fictional.

use std::sync::Arc;

use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_company_participant() {
    if !qa::require_portal_test_mode("api_company_participant") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("decision-admin", "admin").await?;
        let company = fixture.actor("decision-company", "client").await?;
        let outsider = fixture.actor("decision-outsider", "client").await?;
        let teacher = fixture.actor("decision-teacher", "lecturer").await?;
        let learner = fixture.actor("decision-learner", "participant").await?;
        let peer = fixture.actor("decision-peer", "participant").await?;

        let org = random_uuid();
        let foreign_org = random_uuid();
        let template = random_uuid();
        let early = random_uuid();
        let late = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let class_id = random_uuid();
        let foreign_class = random_uuid();
        let users = vec![
            manager.id.clone(),
            company.id.clone(),
            outsider.id.clone(),
            teacher.id.clone(),
            learner.id.clone(),
            peer.id.clone(),
        ];

        // Delete only this fixture's UUID-scoped records before the helper removes Auth users.
        {
            let fixture_cleanup = Arc::clone(&fixture);
            let org = org.clone();
            let foreign_org = foreign_org.clone();
            let template = template.clone();
            let early = early.clone();
            let late = late.clone();
            let job = job.clone();
            let claim = claim.clone();
            let class_id = class_id.clone();
            let foreign_class = foreign_class.clone();
            let company_id = company.id.clone();
            let outsider_id = outsider.id.clone();
            let users = users.clone();
            fixture.defer(async move {
                let users_sql = users.iter().map(|u| q(u)).collect::<Vec<_>>().join(",");
                fixture_cleanup
                    .sql(&format!(
                        "delete from private.company_lecturer_decisions where claim_id={claim_q};
      delete from private.company_premium_commands where organisation_id={org_q};delete from private.company_premium_settings where organisation_id={org_q};delete from private.company_premium_audit where organisation_id={org_q};
      delete from private.job_lifecycle_requests where actor_id in({users_sql});
      delete from public.notifications where user_id in({users_sql});
      delete from public.audit_events where actor_id in({users_sql});
      delete from public.claim_events where claim_id={claim_q};
      delete from public.assignment_sessions where claim_id={claim_q};
      delete from public.job_claims where id={claim_q};
      delete from public.job_sessions where job_id={job_q};
      delete from public.jobs where id={job_q};
      delete from public.course_enrolments where course_run_id in({early_q},{late_q});
      delete from public.course_sessions where course_run_id in({early_q},{late_q});
      delete from public.course_runs where id in({early_q},{late_q});
      delete from public.course_templates where id={template_q};
      delete from private.course_classes where id in({class_q},{foreign_class_q});
      delete from public.client_organisation_memberships where user_id in({company_q},{outsider_q});
      delete from public.organisations where id in({org_q},{foreign_org_q});",
                        claim_q = q(&claim),
                        org_q = q(&org),
                        job_q = q(&job),
                        early_q = q(&early),
                        late_q = q(&late),
                        template_q = q(&template),
                        class_q = q(&class_id),
                        foreign_class_q = q(&foreign_class),
                        company_q = q(&company_id),
                        outsider_q = q(&outsider_id),
                        foreign_org_q = q(&foreign_org),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id, name)
               values ({org_q}, 'Fictional integration company'),
                      ({foreign_org_q}, 'Fictional other company');
    insert into public.client_organisation_memberships(user_id, organisation_id)
    values ({company_q}, {org_q}),
           ({outsider_q}, {foreign_org_q});
    insert into private.course_classes(id,organisation_id,name)
    values ({class_q},{org_q},'Fictional participant class'),
           ({foreign_class_q},{foreign_org_q},'Foreign participant class');
    insert into public.course_templates(id, title)
    values ({template_q}, 'Fictional integration course');
    insert into public.course_runs(id, template_id, organisation_id)
    values ({early_q}, {template_q}, {org_q}),
           ({late_q}, {template_q}, {org_q});
    insert into public.course_sessions(course_run_id, starts_at, ends_at)
    values ({early_q}, now() + interval '8 days', now() + interval '8 days 1 hour'),
           ({early_q}, now() + interval '9 days', now() + interval '9 days 1 hour'),
           ({late_q}, now() + interval '6 days', now() + interval '6 days 1 hour');
    insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
    values ({job_q}, {early_q}, 'Fictional integration assignment', 'Fictional integration company', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional immutable terms');
    insert into public.job_sessions(job_id, starts_at, ends_at)
    values ({job_q}, now() + interval '8 days', now() + interval '8 days 1 hour');
    insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version, created_at)
    values ({claim_q}, {job_q}, {teacher_q}, {claim_idem_q}, 100, 'EUR', 'fixed_total', 100, 'Fictional immutable terms', 1, now() - interval '73 hours');
    insert into public.assignment_sessions(claim_id, lecturer_id, starts_at, ends_at)
    values ({claim_q}, {teacher_q}, now() + interval '8 days', now() + interval '8 days 1 hour');",
                org_q = q(&org),
                foreign_org_q = q(&foreign_org),
                company_q = q(&company.id),
                outsider_q = q(&outsider.id),
                class_q = q(&class_id),
                foreign_class_q = q(&foreign_class),
                template_q = q(&template),
                early_q = q(&early),
                late_q = q(&late),
                job_q = q(&job),
                claim_q = q(&claim),
                teacher_q = q(&teacher.id),
                claim_idem_q = q(&random_uuid()),
            ))
            .await?;

        checked(
            manager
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
            "Enable company premium",
        )?;

        // Use real company and participant sessions to establish the verified link
        // before the course-cancellation path. An identical client retry is safe.
        let learner_id = fixture
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner.id)
            ))
            .await?;
        let link = json!({
            "p_organisation_id": org,
            "p_luminovia_user_id": learner_id,
            "p_request_id": random_uuid(),
        });
        let requested = json!({ "status": "request_submitted" });
        assert_eq!(
            outsider
                .client
                .rpc("request_company_participant_link", link.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            checked(
                company
                    .client
                    .rpc("request_company_participant_link", link.clone())
                    .await?,
                "Submit participant link request",
            )?,
            requested
        );
        assert_eq!(
            checked(
                company
                    .client
                    .rpc("request_company_participant_link", link)
                    .await?,
                "Retry participant link request",
            )?,
            requested
        );
        assert_eq!(
            checked(
                company
                    .client
                    .rpc(
                        "request_company_participant_link",
                        json!({
                            "p_organisation_id": org,
                            "p_luminovia_user_id": "UNKNOWN-FICTIONAL-ID",
                            "p_request_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Submit opaque unknown participant link request",
            )?,
            requested
        );

        let history_args = json!({ "p_organisation_id": org, "p_limit": 1 });
        let history = company
            .client
            .rpc("company_participant_history", history_args.clone())
            .await?;
        assert_eq!(history.status, 200);
        let first = checked(history, "Read first page of company_participant_history")?;
        assert_lms_response("company_participant_history", &first)?;
        assert_eq!(first["has_more"], true);
        assert_eq!(first["items"][0]["kind"], "user_id_link_requested");

        let after = checked(
            company
                .client
                .rpc(
                    "company_participant_history",
                    json!({
                        "p_organisation_id": org,
                        "p_limit": 1,
                        "p_before_at": first["items"][0]["occurred_at"],
                        "p_before_id": first["items"][0]["id"],
                    }),
                )
                .await?,
            "Read second page of company_participant_history",
        )?;
        assert_lms_response("company_participant_history", &after)?;
        assert_eq!(after["has_more"], false);
        assert_eq!(after["items"][0]["kind"], first["items"][0]["kind"]);
        assert_ne!(after["items"][0]["id"], first["items"][0]["id"]);

        assert_eq!(
            outsider
                .client
                .rpc("company_participant_history", history_args)
                .await?
                .status,
            403
        );
        assert_eq!(
            company
                .client
                .rpc(
                    "company_participant_history",
                    json!({
                        "p_organisation_id": org,
                        "p_limit": 1,
                        "p_before_at": first["items"][0]["occurred_at"],
                    }),
                )
                .await?
                .status,
            400
        );

        let pending = checked(
            learner
                .client
                .rpc_empty("my_company_participant_invitations")
                .await?,
            "Learner reads pending invitations",
        )?;
        let pending_arr = pending
            .as_array()
            .ok_or_else(|| QaError::new("my_company_participant_invitations must return array"))?;
        assert_eq!(pending_arr.len(), 1);
        assert_eq!(pending_arr[0]["organisation_id"], org);
        assert_eq!(
            checked(
                peer.client
                    .rpc_empty("my_company_participant_invitations")
                    .await?,
                "Peer sees empty invitations",
            )?,
            json!([])
        );
        let accept_res = checked(
            learner
                .client
                .rpc(
                    "accept_company_participant_invitation",
                    json!({
                        "p_organisation_id": org,
                        "p_expected_version": pending_arr[0]["version"],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Learner accepts invitation",
        )?;
        assert_eq!(accept_res["status"], "accepted");

        let confirmed = checked(
            company
                .client
                .rpc(
                    "company_participant_history",
                    json!({ "p_organisation_id": org }),
                )
                .await?,
            "Read confirmed company_participant_history",
        )?;
        assert_lms_response("company_participant_history", &confirmed)?;
        let confirmed_count = confirmed["items"]
            .as_array()
            .ok_or_else(|| QaError::new("confirmed.items must be array"))?
            .iter()
            .filter(|item| item["kind"] == "association_confirmed")
            .count();
        assert_eq!(confirmed_count, 1);

        let read_roster = || async {
            checked(
                company
                    .client
                    .rpc(
                        "company_participants",
                        json!({ "p_organisation_id": org }),
                    )
                    .await?,
                "Read company_participants roster",
            )
        };
        let roster = read_roster().await?;
        let current_participant = roster
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["user_id"] == learner.id)
                    .cloned()
            })
            .ok_or_else(|| QaError::new("Learner missing from company_participants roster"))?;

        let placement = json!({
            "p_organisation_id": org,
            "p_user_id": learner.id,
            "p_class_id": class_id,
            "p_expected_version": current_participant["version"],
        });
        assert_eq!(
            outsider
                .client
                .rpc("set_company_participant_class", placement.clone())
                .await?
                .status,
            403
        );
        let mut foreign_placement = placement.clone();
        foreign_placement["p_class_id"] = json!(foreign_class);
        assert_eq!(
            company
                .client
                .rpc("set_company_participant_class", foreign_placement)
                .await?
                .status,
            403
        );
        let assigned = company
            .client
            .rpc("set_company_participant_class", placement.clone())
            .await?;
        assert_eq!(assigned.status, 204);
        assert!(assigned.error.is_none());

        let updated_roster = read_roster().await?;
        let updated_participant = updated_roster
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["user_id"] == learner.id)
                    .cloned()
            })
            .ok_or_else(|| QaError::new("Learner missing from updated roster"))?;
        assert_eq!(
            updated_participant["class_name"],
            "Fictional participant class"
        );
        assert_eq!(
            company
                .client
                .rpc("set_company_participant_class", placement)
                .await?
                .status,
            409
        );

        // Exercise the live course enrolment form and participant withdrawal gate
        // over REST. Never seed these enrolments directly into PostgreSQL.
        let early_args = json!({ "p_course_run_id": early });
        let candidates = json!({
            "p_course_run_id": early,
            "p_search": learner_id,
        });
        assert_eq!(
            outsider
                .client
                .rpc("course_enrolment_candidates", candidates.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc("course_enrolment_candidates", candidates.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        let cand_list = checked(
            company
                .client
                .rpc("course_enrolment_candidates", candidates.clone())
                .await?,
            "Company reads course_enrolment_candidates",
        )?;
        let cand_ids: Vec<&str> = cand_list
            .as_array()
            .ok_or_else(|| QaError::new("candidates must be array"))?
            .iter()
            .filter_map(|row| row["user_id"].as_str())
            .collect();
        assert_eq!(cand_ids, vec![learner.id.as_str()]);

        for course_id in [&early, &late] {
            let response = company
                .client
                .rpc(
                    "manage_course_enrolment",
                    json!({
                        "p_course_run_id": course_id,
                        "p_user_id": learner.id,
                        "p_status": "enrolled",
                    }),
                )
                .await?;
            let status = response.status;
            checked(response, "Company enrols participant")?;
            assert_eq!(status, 204);
        }

        assert_eq!(
            checked(
                company
                    .client
                    .rpc("course_enrolment_candidates", candidates)
                    .await?,
                "Enrolled learner no longer appears as candidate",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                learner
                    .client
                    .rpc("course_withdrawal_window", early_args.clone())
                    .await?,
                "Early course allows withdrawal",
            )?["can_withdraw"],
            true
        );
        assert_eq!(
            checked(
                learner
                    .client
                    .rpc("course_withdrawal_window", json!({ "p_course_run_id": late }))
                    .await?,
                "Late course denies withdrawal",
            )?["can_withdraw"],
            false
        );
        assert_eq!(
            peer.client
                .rpc("course_withdrawal_window", early_args.clone())
                .await?
                .error_code(),
            Some("42501")
        );

        // Real JWTs must not allow foreign organisations or another participant to act.
        assert_eq!(
            outsider
                .client
                .rpc("company_lecturer_decisions", json!({ "p_job_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            outsider
                .client
                .rpc(
                    "decide_company_lecturer",
                    json!({
                        "p_claim_id": claim,
                        "p_decision": "rejected",
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc("cancel_own_course_enrolment", early_args.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            learner
                .client
                .rpc(
                    "cancel_own_course_enrolment",
                    json!({ "p_course_run_id": late }),
                )
                .await?
                .error_code(),
            Some("22023"),
            "An active enrolled account is denied only when the cancellation deadline has passed"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.course_enrolments where course_run_id={} and user_id={}",
                    q(&late),
                    q(&learner.id)
                ))
                .await?,
            "enrolled"
        );

        let items = checked(
            company
                .client
                .rpc("company_lecturer_decisions", json!({ "p_job_id": job }))
                .await?,
            "Read company_lecturer_decisions",
        )?;
        let decision_item = items
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["claim_id"] == claim))
            .ok_or_else(|| QaError::new("Claim missing from company_lecturer_decisions"))?;
        assert_eq!(decision_item["status"], "auto_accepted");

        checked(
            company
                .client
                .rpc(
                    "decide_company_lecturer",
                    json!({
                        "p_claim_id": claim,
                        "p_decision": "accepted",
                    }),
                )
                .await?,
            "Company accepts lecturer",
        )?;
        checked(
            company
                .client
                .rpc(
                    "decide_company_lecturer",
                    json!({
                        "p_claim_id": claim,
                        "p_decision": "rejected",
                    }),
                )
                .await?,
            "Company rejects lecturer",
        )?;

        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.job_claims where id={}",
                    q(&claim)
                ))
                .await?,
            "cancelled"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.jobs where id={}",
                    q(&job)
                ))
                .await?,
            "published"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await?,
            "0"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select total_amount from public.job_claims where id={}",
                    q(&claim)
                ))
                .await?,
            "100.00"
        );

        let withdrawal = learner
            .client
            .rpc("cancel_own_course_enrolment", early_args.clone())
            .await?;
        let withdrawal_status = withdrawal.status;
        checked(withdrawal, "Learner cancels own course enrolment")?;
        assert_eq!(withdrawal_status, 204);
        assert_eq!(
            learner
                .client
                .rpc("course_withdrawal_window", early_args)
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.course_enrolments where course_run_id={} and user_id={}",
                    q(&early),
                    q(&learner.id)
                ))
                .await?,
            "removed"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.course_sessions where course_run_id={}",
                    q(&early)
                ))
                .await?,
            "2"
        );

        println!(
            "PASS actual REST: scoped and opaque company participant history, organisation isolation, 72-hour projection, accept/reject, released assignment and amount preservation, own course cancellation and deadline denial."
        );
        Ok(())
    })
    .await
    .expect("api_company_participant failed");
}
