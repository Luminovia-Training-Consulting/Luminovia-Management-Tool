//! Ported from `scripts/notification-mail-api-check.mjs`.
//! Real disposable Auth/PostgREST -> Python worker -> loopback-only SMTP.

use std::collections::HashSet;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiFixture, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::{random_uuid, repo_root};

// This code is fixed source, never constructed from a user value. Credentials
// enter only via the child environment, and the worker connects only to its
// fixed loopback relay endpoint. The captured SMTP dialogue stays local.
const CAPTURE_SCRIPT: &str = r#"
import json, os, smtplib, sys
from email import message_from_bytes, policy
from pathlib import Path
from unittest.mock import patch
sys.path.insert(0, str(Path("scripts").resolve()))
import test_notification_mail_worker as fixture
worker = fixture.worker
config = worker.Config.from_env(os.environ)
server = fixture.SmtpServer(sys.argv[1])
original_smtp = smtplib.SMTP
def connect(host, port, *, timeout):
    assert (host, port) == ("127.0.0.1", 2526)
    return original_smtp("127.0.0.1", server.server_address[1], timeout=timeout)
with fixture.server_context(server), patch.object(smtplib, "SMTP", connect):
    result = worker.run(config)
messages = [message_from_bytes(message, policy=policy.default) for message in server.messages]
print(json.dumps({
    "counts": result,
    "messages": len(messages),
    "ids": [message["Message-ID"] for message in messages],
    "recipients": [message["To"] for message in messages],
    "subjects": [message["Subject"] for message in messages],
    "bodies": [message.get_content() for message in messages],
}))
"#;

const MAX_WORKER_STDOUT_BYTES: usize = 65_536;

async fn read_bounded_stdout<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
) -> Result<(Vec<u8>, bool), QaError> {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            return Ok((buf, false));
        }
        if buf.len() + n > MAX_WORKER_STDOUT_BYTES {
            return Ok((buf, true));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn drain_stderr<R: tokio::io::AsyncRead + Unpin>(mut reader: R) {
    let mut chunk = [0_u8; 4096];
    while let Ok(n) = reader.read(&mut chunk).await {
        if n == 0 {
            break;
        }
    }
}

async fn run_worker(url: &str, service_key: &str, mode: &str) -> Result<Value, QaError> {
    let mut child = Command::new("python3")
        .args(["-c", CAPTURE_SCRIPT, mode])
        .current_dir(repo_root())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("PORTAL_NOTIFICATION_MAIL_ENABLED", "true")
        .env("PORTAL_NOTIFICATION_API_URL", url)
        .env("PORTAL_NOTIFICATION_APP_ORIGIN", "http://127.0.0.1:5273")
        .env("PORTAL_NOTIFICATION_SERVICE_KEY", service_key)
        .env("PORTAL_NOTIFICATION_SMTP_USERNAME", "info@example.invalid")
        .env(
            "PORTAL_NOTIFICATION_SMTP_PASSWORD",
            "fictional-smtp-fixture",
        )
        .env("PORTAL_NOTIFICATION_SMTP_PORT", "2526")
        .env("PORTAL_NOTIFICATION_TIMEOUT_SECONDS", "5")
        .env("PORTAL_NOTIFICATION_BATCH", "10")
        .spawn()
        .map_err(|_| QaError::new("Loopback mail worker could not start"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Loopback mail worker could not start"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Loopback mail worker could not start"))?;

    // Never relay Python tracebacks/HTTP headers to the outer test log.
    let stderr_task = tokio::spawn(drain_stderr(stderr));
    let work = async {
        let (out_bytes, overflow) = read_bounded_stdout(stdout).await?;
        if overflow {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(QaError::new(
                "Loopback mail worker failed or returned invalid data",
            ));
        }
        let status = child
            .wait()
            .await
            .map_err(|_| QaError::new("Loopback mail worker failed or returned invalid data"))?;
        if !status.success() {
            return Err(QaError::new(
                "Loopback mail worker failed or returned invalid data",
            ));
        }
        serde_json::from_slice::<Value>(&out_bytes)
            .map_err(|_| QaError::new("Loopback mail worker failed or returned invalid data"))
    };

    let result = match timeout(Duration::from_secs(30), work).await {
        Ok(res) => res,
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err(QaError::new(
                "Loopback mail worker failed or returned invalid data",
            ))
        }
    };
    let _ = stderr_task.await;
    result
}

async fn outbox_state(fixture: &ApiFixture, notification_id: &str) -> Result<String, QaError> {
    fixture
        .sql(&format!(
            "select state\n             from private.notification_email_outbox\n             where notification_id = {}",
            q(notification_id)
        ))
        .await
}

fn is_lower_uuid_like(s: &str) -> bool {
    s.len() == 36
        && s.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

#[derive(Clone)]
struct CompanyScope {
    label: &'static str,
    id: String,
    run: String,
}

#[allow(clippy::too_many_arguments)]
fn verify_delivery(
    result: &Value,
    delivery_id: &str,
    learner_email: &str,
    subject: &str,
    body_start: &str,
    template: &str,
    private_question: &str,
    private_answer: &str,
) {
    assert_eq!(result["counts"]["accepted"], 1);
    assert_eq!(result["counts"]["rpc_errors"], 0);
    assert_eq!(result["messages"], 1);
    assert_eq!(result["recipients"], json!([learner_email]));
    assert_eq!(
        result["ids"],
        json!([format!(
            "<luminovia-notification.{delivery_id}@luminovia.org>"
        )])
    );
    assert_eq!(result["subjects"], json!([subject]));
    let body = result["bodies"][0]
        .as_str()
        .expect("Expected string email body");
    assert!(body.starts_with(body_start));
    assert!(body.contains("http://127.0.0.1:5273/notifications"));
    assert!(!body.contains(template));
    assert!(!body.contains(private_question));
    assert!(!body.contains(private_answer));
}

async fn set_company_premium(
    admin: &TestActor,
    company: &CompanyScope,
    enabled: bool,
    version: i64,
) -> Result<(), QaError> {
    let label = format!("Commit company {} Premium change", company.label);
    let result = checked(
        admin
            .client
            .rpc(
                "set_company_premium",
                json!({
                    "p_organisation_id": company.id,
                    "p_enabled": enabled,
                    "p_expected_version": version,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        &label,
    )?;
    assert_eq!(
        result,
        json!({ "status": "updated", "enabled": enabled, "version": version + 1 })
    );
    Ok(())
}

async fn ask_and_answer_course_question(
    fixture: &ApiFixture,
    learner: &TestActor,
    admin: &TestActor,
    company: &CompanyScope,
    private_question: &str,
    private_answer: &str,
) -> Result<(String, String), QaError> {
    let created = checked(
        learner
            .client
            .rpc(
                "course_workspace_action",
                json!({
                    "p_run_id": company.run,
                    "p_action": "question",
                    "p_payload": { "body": private_question },
                    "p_expected_version": 0,
                }),
            )
            .await?,
        "Ask a question as the enrolled learner",
    )?;
    let question = created["id"]
        .as_str()
        .ok_or_else(|| QaError::new("question action missing id"))?;
    assert!(is_lower_uuid_like(question));

    checked(
        admin
            .client
            .rpc(
                "course_workspace_action",
                json!({
                    "p_run_id": company.run,
                    "p_action": "answer",
                    "p_payload": { "id": question, "answer": private_answer },
                    "p_expected_version": 1,
                }),
            )
            .await?,
        "Commit course answer as the permitted admin",
    )?;

    let receipt = fixture
        .sql(&format!(
            "select row_to_json(receipt) from (\n\
            select n.id as notification_id,o.id as delivery_id,o.state\n\
            from public.notifications n\n\
            join private.notification_email_outbox o on o.notification_id=n.id\n\
            where n.user_id={} and n.kind='course_answer' and n.resource_id={}\n\
        ) receipt",
            q(&learner.id),
            q(question),
        ))
        .await?;
    let parsed: Value = serde_json::from_str(&receipt)?;
    assert_eq!(parsed["state"], "pending");
    let notification_id = parsed["notification_id"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt missing notification_id"))?
        .to_owned();
    let delivery_id = parsed["delivery_id"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt missing delivery_id"))?
        .to_owned();
    Ok((notification_id, delivery_id))
}

async fn learner_inbox_ids(learner: &TestActor) -> Result<HashSet<String>, QaError> {
    let inbox = checked(
        learner.client.rpc_empty("notification_inbox").await?,
        "Read currently visible participant notices",
    )?;
    let ids = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox items must be array"))?
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    Ok(ids)
}

#[tokio::test]
async fn api_notification_mail() {
    if !qa::require_portal_test_mode("api_notification_mail") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("mail-worker-owner", "lecturer").await?;
        let peer = fixture.actor("mail-worker-peer", "lecturer").await?;
        {
            let service = fixture.service.clone();
            let owner_id = owner.id.clone();
            let peer_id = peer.id.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("notifications")
                        .delete()
                        .in_list("user_id", &[&owner_id, &peer_id])
                        .execute()
                        .await?,
                    "Remove own email notification fixtures",
                )?;
                Ok(())
            });
        }

        // The disposable seed can enqueue notifications for sample accounts.
        // Park every pre-existing pending delivery so the real service-wide
        // worker leases only this fixture's notices, then restore exact schedules.
        let parked = fixture
            .sql(&format!(
                "\n        with prior as (\n            select o.id, o.available_at\n            from private.notification_email_outbox o\n            left join public.notifications n on n.id = o.notification_id\n            where o.state = 'pending'\n              and (n.user_id is null or n.user_id not in ({}, {}))\n            for update of o\n        ), moved as (\n            update private.notification_email_outbox o\n            set available_at = 'infinity'::timestamptz\n            from prior where prior.id = o.id\n            returning prior.id, prior.available_at\n        )\n        select coalesce(jsonb_agg(to_jsonb(moved)), '[]'::jsonb) from moved\n    ",
                q(&owner.id),
                q(&peer.id),
            ))
            .await?;
        {
            let fixture_ref = fixture.clone();
            let parked_restore = parked.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "\n        update private.notification_email_outbox o\n        set available_at = prior.available_at\n        from jsonb_to_recordset({}::jsonb) as prior(id uuid, available_at timestamptz)\n        where o.id = prior.id and o.state = 'pending' and o.available_at = 'infinity'::timestamptz\n    ",
                        q(&parked_restore),
                    ))
                    .await?;
                Ok(())
            });
        }

        // Other unrelated deliveries must never be leased by this fixture.
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*)\n             from private.notification_email_outbox o\n             left join public.notifications n on n.id = o.notification_id\n             where (o.state in ('leased', 'sending')\n                    or (o.state = 'pending' and o.available_at <= now()))\n               and (n.user_id is null or n.user_id not in ({}, {}))",
                    q(&owner.id),
                    q(&peer.id),
                ))
                .await?,
            "0",
            "No unrelated delivery belongs in this disposable fixture"
        );

        let preferences = checked(
            owner.client.rpc_empty("delivery_preferences").await?,
            "Read actual channel defaults",
        )?;
        assert_eq!(preferences["email_enabled"], true);

        let mut current = checked(
            owner
                .client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_expected_version": preferences["version"],
                        "p_payload": {
                            "email_enabled": true,
                            "quiet_start": Value::Null,
                            "quiet_end": Value::Null,
                            "time_zone": "Australia/Brisbane",
                        },
                    }),
                )
                .await?,
            "Set own delivery time zone using real Auth",
        )?;

        for (rpc_name, args) in [
            ("lease_notification_emails", json!({ "p_limit": 1 })),
            ("refresh_notification_reminders", json!({ "p_limit": 1 })),
            (
                "prepare_notification_email",
                json!({ "p_id": random_uuid(), "p_lease_token": random_uuid() }),
            ),
            (
                "finish_notification_email",
                json!({
                    "p_id": random_uuid(),
                    "p_lease_token": random_uuid(),
                    "p_outcome": "accepted",
                }),
            ),
        ] {
            assert_eq!(
                owner.client.rpc(rpc_name, args).await?.error_code(),
                Some("42501"),
                "Browser identity cannot call {rpc_name}"
            );
        }

        assert_eq!(
            checked(
                peer.client.rpc_empty("delivery_preferences").await?,
                "Peer isolation",
            )?["email_enabled"],
            true
        );

        let service_key = fixture.service.api_key();

        let accepted = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": accepted,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        assert_eq!(outbox_state(&fixture, &accepted).await?, "pending");

        let first = run_worker(&fixture.url, service_key, "accepted").await?;
        assert_eq!(first["counts"]["accepted"], 1);
        assert_eq!(first["counts"]["rpc_errors"], 0);
        assert_eq!(first["messages"], 1);
        assert_eq!(first["recipients"], json!([owner.email]));
        let accepted_outbox_id = fixture
            .sql(&format!(
                "select id from private.notification_email_outbox where notification_id={}",
                q(&accepted)
            ))
            .await?;
        assert_eq!(
            first["ids"][0],
            format!("<luminovia-notification.{accepted_outbox_id}@luminovia.org>")
        );
        assert_eq!(outbox_state(&fixture, &accepted).await?, "accepted");

        let uncertain = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": uncertain,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        let lost_reply = run_worker(&fixture.url, service_key, "ambiguous_data").await?;
        assert_eq!(lost_reply["counts"]["uncertain"], 1);
        assert_eq!(lost_reply["messages"], 1);
        assert_eq!(outbox_state(&fixture, &uncertain).await?, "uncertain");
        let repeated = run_worker(&fixture.url, service_key, "accepted").await?;
        assert_eq!(
            repeated["messages"], 0,
            "A later scheduled batch cannot resend uncertain DATA"
        );
        assert_eq!(outbox_state(&fixture, &uncertain).await?, "uncertain");

        let suppressed = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": suppressed,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        assert_eq!(outbox_state(&fixture, &suppressed).await?, "pending");
        current = checked(
            owner
                .client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_expected_version": current["version"],
                        "p_payload": {
                            "email_enabled": false,
                            "quiet_start": Value::Null,
                            "quiet_end": Value::Null,
                            "time_zone": "Australia/Brisbane",
                        },
                    }),
                )
                .await?,
            "Withdraw opt-in after enqueue, before delivery",
        )?;
        assert_eq!(current["email_enabled"], false);
        let revoked = run_worker(&fixture.url, service_key, "accepted").await?;
        assert_eq!(revoked["messages"], 0);
        assert_eq!(revoked["counts"]["suppressed"], 1);
        assert_eq!(outbox_state(&fixture, &suppressed).await?, "suppressed");
        println!(
            "Actual Auth/PostgREST/Python/loopback-SMTP acceptance, uncertain fencing, opt-out recheck and browser worker denial passed."
        );

        // The participant has two independent company-course scopes. Its existing
        // delivery choice is seeded for this test; participant settings stay scoped.
        let admin = fixture.actor("premium-mail-admin", "admin").await?;
        let learner = fixture.actor("premium-mail-learner", "participant").await?;
        let template = random_uuid();
        let company_a = CompanyScope {
            label: "A",
            id: random_uuid(),
            run: random_uuid(),
        };
        let company_b = CompanyScope {
            label: "B",
            id: random_uuid(),
            run: random_uuid(),
        };
        let companies = [company_a.clone(), company_b.clone()];
        let company_ids = format!("{},{}", q(&company_a.id), q(&company_b.id));
        let run_ids = format!("{},{}", q(&company_a.run), q(&company_b.run));
        {
            let fixture_ref = fixture.clone();
            let admin_id = admin.id.clone();
            let learner_id = learner.id.clone();
            let template_id = template.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "\n        delete from public.notifications where user_id in ({}, {});\n        delete from private.company_premium_commands where organisation_id in ({company_ids});\n        delete from private.company_premium_audit where organisation_id in ({company_ids});\n        delete from private.company_premium_settings where organisation_id in ({company_ids});\n        delete from public.course_enrolments where course_run_id in ({run_ids});\n        delete from public.course_runs where id in ({run_ids});\n        delete from public.course_templates where id = {};\n        delete from public.organisations where id in ({company_ids});\n    ",
                        q(&admin_id),
                        q(&learner_id),
                        q(&template_id),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "\n        insert into public.course_templates(id, title)\n        values ({}, 'Fictional Premium SMTP course');\n        update private.delivery_preferences set email_enabled = true\n        where user_id = {};\n        update public.profiles set locale = 'en' where id = {};\n    ",
                q(&template),
                q(&learner.id),
                q(&learner.id),
            ))
            .await?;

        let reference = checked(
            fixture
                .service
                .from("profiles")
                .select("luminovia_user_id")
                .eq("id", &learner.id)
                .single()
                .execute()
                .await?,
            "Read own fictional learner reference",
        )?;
        let lv_id = reference["luminovia_user_id"]
            .as_str()
            .ok_or_else(|| QaError::new("learner profile missing luminovia_user_id"))?;

        for company in &companies {
            let org_name = format!("Fictional Premium SMTP {}", company.label);
            fixture
                .sql(&format!(
                    "\n            insert into public.organisations(id, name) values\n                ({}, {});\n            insert into public.course_runs(id, template_id, organisation_id, published)\n            values ({}, {}, {}, true);\n        ",
                    q(&company.id),
                    q(&org_name),
                    q(&company.run),
                    q(&template),
                    q(&company.id),
                ))
                .await?;
            set_company_premium(&admin, company, true, 0).await?;
            checked(
                admin
                    .client
                    .rpc(
                        "request_company_participant_link",
                        json!({
                            "p_organisation_id": company.id,
                            "p_luminovia_user_id": lv_id,
                            "p_request_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Request scoped link",
            )?;
            let invitations = checked(
                learner
                    .client
                    .rpc_empty("my_company_participant_invitations")
                    .await?,
                "Read learner invitations",
            )?;
            let invitation = invitations
                .as_array()
                .and_then(|arr| arr.iter().find(|row| row["organisation_id"] == company.id))
                .ok_or_else(|| QaError::new("Expected invitation for company"))?;
            checked(
                learner
                    .client
                    .rpc(
                        "accept_company_participant_invitation",
                        json!({
                            "p_organisation_id": company.id,
                            "p_expected_version": invitation["version"],
                            "p_request_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Accept scoped link",
            )?;
            checked(
                admin
                    .client
                    .rpc(
                        "manage_course_enrolment",
                        json!({
                            "p_course_run_id": company.run,
                            "p_user_id": learner.id,
                            "p_status": "enrolled",
                        }),
                    )
                    .await?,
                "Enrol learner within the respective company",
            )?;
        }

        let private_question = "Fictional private question not for mail";
        let private_answer = "Fictional private answer not for mail";
        let (pending_a_notif, _pending_a_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_a,
            private_question,
            private_answer,
        )
        .await?;
        let (pending_b_notif, pending_b_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_b,
            private_question,
            private_answer,
        )
        .await?;
        assert!(learner_inbox_ids(&learner).await?.contains(&pending_a_notif));

        set_company_premium(&admin, &company_a, false, 1).await?;
        let while_off = learner_inbox_ids(&learner).await?;
        assert!(!while_off.contains(&pending_a_notif));
        assert!(while_off.contains(&pending_b_notif));

        let off_result = run_worker(&fixture.url, service_key, "accepted").await?;
        assert_eq!(off_result["counts"]["suppressed"], 1);
        assert_eq!(outbox_state(&fixture, &pending_a_notif).await?, "suppressed");
        assert_eq!(outbox_state(&fixture, &pending_b_notif).await?, "accepted");
        verify_delivery(
            &off_result,
            &pending_b_delivery,
            &learner.email,
            "Luminovia: Reply to a course question",
            "Reply to a course question",
            &template,
            private_question,
            private_answer,
        );

        set_company_premium(&admin, &company_a, true, 2).await?;
        assert!(learner_inbox_ids(&learner).await?.contains(&pending_a_notif));
        assert_eq!(
            run_worker(&fixture.url, service_key, "accepted").await?["messages"],
            0,
            "Reactivation cannot replay prior email"
        );
        assert_eq!(outbox_state(&fixture, &pending_a_notif).await?, "suppressed");
        assert_eq!(outbox_state(&fixture, &pending_b_notif).await?, "accepted");

        fixture
            .sql(&format!(
                "update public.profiles set locale = 'de' where id = {}",
                q(&learner.id)
            ))
            .await?;
        let (fresh_a_notif, fresh_a_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_a,
            private_question,
            private_answer,
        )
        .await?;
        let fresh_result = run_worker(&fixture.url, service_key, "accepted").await?;
        verify_delivery(
            &fresh_result,
            &fresh_a_delivery,
            &learner.email,
            "Luminovia: Antwort auf eine Kursfrage",
            "Antwort auf eine Kursfrage",
            &template,
            private_question,
            private_answer,
        );
        assert_ne!(fresh_result["ids"][0], off_result["ids"][0]);
        assert_eq!(outbox_state(&fixture, &fresh_a_notif).await?, "accepted");
        assert_eq!(
            run_worker(&fixture.url, service_key, "accepted").await?["messages"],
            0
        );

        println!(
            "PASS Premium LMS two-company Auth/PostgREST/loopback SMTP: A OFF, B delivered, A ON without historical mail replay, private payload redaction and DE/EN Message-ID verification."
        );
        Ok(())
    })
    .await
    .expect("api_notification_mail failed");
}
