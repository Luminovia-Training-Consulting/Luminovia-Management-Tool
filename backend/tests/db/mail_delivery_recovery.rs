//! Ported from `scripts/mail-delivery-recovery-db-tests.mjs`.
//! Verifies mail delivery failure reporting, invitation retry idempotency,
//! company/class scope preservation, course mail retry, and Academy licensed
//! invitation recovery.

use crate::qa::{
    self, QaError,
    academy::{
        AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
        format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
    },
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;

async fn call_rpc(
    db: &TestDatabase,
    user: &str,
    name: &str,
    args: &[String],
) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!("select to_jsonb(public.{name}({}))", args.join(",")),
    )
    .await
}

async fn reject_invitation(db: &TestDatabase, id: &str, definite: bool) -> Result<(), QaError> {
    db.sql(&format!(
        "begin;set local role service_role;\
         set local request.jwt.claims='{{\"role\":\"service_role\"}}';\
         select public.complete_invitation_delivery_failure({},{definite});commit",
        q(id),
    ))
    .await?;
    Ok(())
}

async fn service_call(db: &TestDatabase, routine: &str, args: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;\
         set local request.jwt.claims='{{\"role\":\"service_role\"}}';\
         select public.{routine}({args});commit",
    ))
    .await
}

async fn academy_request(
    db: &TestDatabase,
    who: &str,
    endpoint: &str,
    args: &str,
    method: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "set local request.path={};\
             set local request.method={};select public.require_portal_access();\
             select public.{endpoint}({args});",
            q(&format!("/rpc/{endpoint}")),
            q(method),
        ),
    )
    .await
}

async fn academy_service(db: &TestDatabase, endpoint: &str, args: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;\
         set local request.jwt.claims='{{\"role\":\"service_role\"}}';\
         set local request.path={};\
         set local request.method='POST';select public.require_portal_access();\
         select public.{endpoint}({args});commit",
        q(&format!("/rpc/{endpoint}")),
    ))
    .await
}

fn find_failure<'a>(list: &'a Value, id: &str) -> &'a Value {
    list.as_array()
        .expect("failures array")
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
        .expect("expected failure row")
}

#[tokio::test]
async fn db_mail_delivery_recovery() {
    if !qa::require_portal_test_mode("db_mail_delivery_recovery") {
        return;
    }

    with_default_test_database("mail_recovery_test", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let teacher = random_uuid();
        let course = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();
        let notice = random_uuid();

        let reserve = |address: &str, request: &str| {
            let db = Arc::clone(&db);
            let admin = admin.clone();
            let address = address.to_owned();
            let request = request.to_owned();
            async move {
                call_rpc(
                    &db,
                    &admin,
                    "reserve_account_invitation",
                    &[
                        q(&address),
                        "'Fictional recipient'".to_owned(),
                        "'lecturer'".to_owned(),
                        "null".to_owned(),
                        q(&request),
                    ],
                )
                .await
            }
        };

        let retry_invite = |id: &str, address: &str, request: &str| {
            let db = Arc::clone(&db);
            let admin = admin.clone();
            let id = id.to_owned();
            let address = address.to_owned();
            let request = request.to_owned();
            async move {
                call_rpc(
                    &db,
                    &admin,
                    "reserve_invitation_delivery_retry",
                    &[q(&id), q(&address), q(&request)],
                )
                .await
            }
        };

        let failures = |who: &str| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            async move { call_rpc(&db, &who, "mail_delivery_failures", &[]).await }
        };

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values\
             ({},'mail-recovery-admin@example.invalid',now()),\
             ({},'old-course-mail@example.invalid',now());\
             insert into public.user_roles(user_id,role) values ({},'admin'),({},'lecturer');",
            q(&admin),
            q(&teacher),
            q(&admin),
            q(&teacher),
        ))
        .await?;

        let unknown = reserve("uncertain-invite@example.invalid", &random_uuid()).await?;
        let unknown_id = unknown["invitation_id"]
            .as_str()
            .expect("unknown invitation_id")
            .to_owned();
        reject_invitation(&db, &unknown_id, false).await?;
        let failures_list = failures(&admin).await?;
        let unsafe_row = find_failure(&failures_list, &unknown_id);
        assert_eq!(unsafe_row["status"], "uncertain");
        assert_eq!(unsafe_row["retry_allowed"], false);

        let err = retry_invite(&unknown_id, "new-uncertain@example.invalid", &random_uuid())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = failures(&teacher).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .actor(
                &teacher,
                &format!(
                    "select public.complete_invitation_delivery_failure({},true)",
                    q(&unknown_id)
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS Delivery failures require administration; ambiguous invitation outcomes cannot be retried"
        );

        let original = reserve("original-invite@example.invalid", &random_uuid()).await?;
        let original_id = original["invitation_id"]
            .as_str()
            .expect("original invitation_id")
            .to_owned();
        reject_invitation(&db, &original_id, true).await?;
        let key = random_uuid();
        let replacement = retry_invite(&original_id, "corrected-invite@example.invalid", &key).await?;
        assert_eq!(replacement["status"], "reserved");
        assert_eq!(replacement["email"], "corrected-invite@example.invalid");
        assert_eq!(replacement["role"], "lecturer");
        assert_eq!(replacement["display_name"], "Fictional recipient");

        let replacement_email = replacement["email"]
            .as_str()
            .expect("replacement email")
            .to_owned();
        let replacement_id = replacement["invitation_id"]
            .as_str()
            .expect("replacement invitation_id")
            .to_owned();

        assert_eq!(
            retry_invite(&original_id, &replacement_email, &key).await?["status"],
            "in_progress"
        );
        assert_eq!(
            retry_invite(&original_id, "other-address@example.invalid", &random_uuid()).await?
                ["status"],
            "idempotency_conflict"
        );
        assert_eq!(
            reserve(&replacement_email, &random_uuid()).await?["status"],
            "in_progress"
        );

        reject_invitation(&db, &replacement_id, true).await?;
        let same_address = retry_invite(&replacement_id, &replacement_email, &random_uuid()).await?;
        assert_eq!(same_address["status"], "reserved");
        assert_ne!(same_address["invitation_id"], replacement["invitation_id"]);
        let after_retry = failures(&admin).await?;
        assert!(
            !after_retry
                .as_array()
                .expect("failures array")
                .iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(original_id.as_str()))
        );
        println!(
            "PASS Corrected and unchanged-address invitation retries retain prior evidence and reserve once"
        );

        let client = random_uuid();
        let org = random_uuid();
        let class_id = random_uuid();
        let removed_class = random_uuid();
        let invited = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values\
             ({},'company-inviter@example.invalid',now());\
             insert into public.user_roles(user_id,role) values ({},'client');\
             insert into public.organisations(id,name) values ({},'Fictional company invitation');\
             insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});\
             insert into private.course_classes(id,organisation_id,name) values\
             ({}, {}, 'Original class'),({}, {}, 'Removed class');",
            q(&client),
            q(&client),
            q(&org),
            q(&client),
            q(&org),
            q(&class_id),
            q(&org),
            q(&removed_class),
            q(&org),
        ))
        .await?;
        call_rpc(
            &db,
            &admin,
            "set_company_premium",
            &[q(&org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
        )
        .await?;

        let make_rejected_class_invite = |email: &str, class_scope: &str| {
            let db = Arc::clone(&db);
            let client = client.clone();
            let org = org.clone();
            let email = email.to_owned();
            let class_scope = class_scope.to_owned();
            async move {
                let reservation = call_rpc(
                    &db,
                    &client,
                    "reserve_class_participant_invitation",
                    &[
                        q(&org),
                        q(&email),
                        "'Fictional class participant'".to_owned(),
                        q(&random_uuid()),
                        q(&class_scope),
                    ],
                )
                .await?;
                let req_id = reservation["request_id"]
                    .as_str()
                    .expect("request_id")
                    .to_owned();
                let sending: Value = serde_json::from_str(
                    &service_call(&db, "claim_company_participant_invitation", &q(&req_id)).await?,
                )?;
                assert_eq!(sending["deliver"], true);
                let inv_id = sending["invitation_id"]
                    .as_str()
                    .expect("sending invitation_id")
                    .to_owned();
                reject_invitation(&db, &inv_id, true).await?;
                service_call(
                    &db,
                    "finish_company_participant_invitation",
                    &format!("{},false", q(&req_id)),
                )
                .await?;
                Ok::<String, QaError>(inv_id)
            }
        };

        let class_email = "class-original@example.invalid";
        let original_class_invite = make_rejected_class_invite(class_email, &class_id).await?;
        let removed =
            make_rejected_class_invite("removed-class@example.invalid", &removed_class).await?;
        db.sql(&format!(
            "delete from private.course_classes where id={};",
            q(&removed_class)
        ))
        .await?;
        let failures_after_delete = failures(&admin).await?;
        assert_eq!(
            find_failure(&failures_after_delete, &removed)["retry_allowed"],
            false
        );

        let err = retry_invite(
            &removed,
            "replaced-without-class@example.invalid",
            &random_uuid(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = call_rpc(
            &db,
            &client,
            "reserve_invitation_delivery_retry",
            &[
                q(&original_class_invite),
                q(class_email),
                q(&random_uuid()),
            ],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            find_failure(&failures_after_delete, &original_class_invite)["retry_allowed"],
            true
        );

        let class_retry_key = random_uuid();
        let corrected_class_invite =
            retry_invite(&original_class_invite, class_email, &class_retry_key).await?;
        assert_eq!(corrected_class_invite["status"], "reserved");
        let dispatch_id = corrected_class_invite["dispatch_id"]
            .as_str()
            .expect("dispatch_id")
            .to_owned();
        let class_sending: Value = serde_json::from_str(
            &service_call(&db, "claim_company_participant_invitation", &q(&dispatch_id)).await?,
        )?;
        assert_eq!(
            class_sending["invitation_id"],
            corrected_class_invite["invitation_id"]
        );
        assert_eq!(class_sending["organisation_id"], org);
        let second_claim: Value = serde_json::from_str(
            &service_call(&db, "claim_company_participant_invitation", &q(&dispatch_id)).await?,
        )?;
        assert_eq!(second_claim["deliver"], false);

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},{},now());",
            q(&invited),
            q(class_email),
        ))
        .await?;
        let class_sending_inv = class_sending["invitation_id"]
            .as_str()
            .expect("class_sending invitation_id");
        service_call(
            &db,
            "complete_account_invitation",
            &format!(
                "{},{},'Fictional class participant',true",
                q(class_sending_inv),
                q(&invited)
            ),
        )
        .await?;
        service_call(
            &db,
            "finish_company_participant_invitation",
            &format!("{},true", q(&dispatch_id)),
        )
        .await?;
        let placement = db
            .sql_json(&format!(
                "select to_jsonb(m) from private.company_participant_memberships m where m.user_id={}",
                q(&invited),
            ))
            .await?;
        assert_eq!(placement["organisation_id"], org);
        assert_eq!(placement["class_id"], class_id);
        assert_eq!(placement["status"], "pending");
        assert_eq!(
            retry_invite(&original_class_invite, class_email, &class_retry_key).await?["status"],
            "already_sent"
        );
        println!(
            "PASS Internal company recovery keeps the exact original class and consent before any learner access"
        );

        let finished = "2026-01-02T03:04:05Z";
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) \
             values({},'Fictional course','Fictional company','online','filled',100,'EUR','fixed_total',100,'Fictional terms');\
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) \
             values({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);\
             insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) \
             values({},{},{},now()+interval '2 hours',now()+interval '3 hours');\
             insert into public.notifications(id,user_id,kind,resource_id) values({},{},'session_reminder',{});\
             update private.delivery_preferences set email_enabled=true where user_id={};",
            q(&course),
            q(&claim),
            q(&course),
            q(&teacher),
            q(&random_uuid()),
            q(&session),
            q(&claim),
            q(&teacher),
            q(&notice),
            q(&teacher),
            q(&session),
            q(&teacher),
        ))
        .await?;

        let outbox = db
            .sql(&format!(
                "update private.notification_email_outbox \
                 set state='failed',attempts=3,finished_at={},error_code='smtp_recipient_rejected' \
                 where notification_id={} returning id",
                q(finished),
                q(&notice),
            ))
            .await?;
        assert!(
            outbox.len() == 36
                && outbox
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'-'),
            "expected UUID outbox id, got {outbox}"
        );

        let course_args = |request: &str| vec![q(&outbox), q(finished), q(request)];
        let receipt_key = random_uuid();
        let err = call_rpc(
            &db,
            &teacher,
            "retry_course_mail_delivery",
            &course_args(&receipt_key),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let before_mail_failures = failures(&admin).await?;
        let initial_mail = find_failure(&before_mail_failures, &outbox);
        assert_eq!(initial_mail["recipient"], "old-course-mail@example.invalid");
        assert_eq!(initial_mail["retry_allowed"], true);

        db.sql(&format!(
            "update auth.users set email='verified-course-mail@example.invalid' where id={}",
            q(&teacher)
        ))
        .await?;
        let after_email_update = failures(&admin).await?;
        let corrected_mail = find_failure(&after_email_update, &outbox);
        assert_eq!(
            corrected_mail["recipient"],
            "verified-course-mail@example.invalid"
        );

        assert_eq!(
            call_rpc(
                &db,
                &admin,
                "retry_course_mail_delivery",
                &course_args(&receipt_key)
            )
            .await?,
            json!(outbox)
        );
        assert_eq!(
            call_rpc(
                &db,
                &admin,
                "retry_course_mail_delivery",
                &course_args(&receipt_key)
            )
            .await?,
            json!(outbox)
        );
        let err = call_rpc(
            &db,
            &admin,
            "retry_course_mail_delivery",
            &course_args(&random_uuid()),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(
            db.sql(&format!(
                "select state from private.notification_email_outbox where id={}",
                q(&outbox)
            ))
            .await?,
            "pending"
        );
        assert_eq!(
            db.sql(&format!(
                "select attempt_count from private.course_mail_delivery_retries where outbox_id={}",
                q(&outbox)
            ))
            .await?,
            "3"
        );
        println!(
            "PASS Course mail retry preserves the original occurrence, uses current confirmed email and deduplicates the write"
        );

        db.sql(&format!(
            "update private.notification_email_outbox set state='uncertain',finished_at={} where id={}",
            q(finished),
            q(&outbox),
        ))
        .await?;
        let uncertain_mail = failures(&admin).await?;
        assert_eq!(find_failure(&uncertain_mail, &outbox)["retry_allowed"], false);
        let err = call_rpc(
            &db,
            &admin,
            "retry_course_mail_delivery",
            &course_args(&random_uuid()),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        println!("PASS Course mail provider ambiguity cannot be requeued");

        Ok(())
    })
    .await
    .expect("db_mail_delivery_recovery failed");
}

#[tokio::test]
async fn db_academy_mail_delivery_recovery() {
    if !qa::require_portal_test_mode("db_academy_mail_delivery_recovery") {
        return;
    }

    for edition in ["customer-managed", "customer-self-hosted"] {
        with_default_test_database("academy_mail_recovery_test", |db: Arc<TestDatabase>| async move {
            let installation = random_uuid();
            let admin = random_uuid();
            let outsider = random_uuid();
            let keypair = AcademyKeyPair::generate()?;
            let now = now_ms();
            let relative = |days: i64| format_utc_millis(now + days * 86_400_000);
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "ac".repeat(20),
                issued_at: relative(-3)?,
                starts_at: relative(-2)?,
                expires_at: relative(2)?,
                grace_until: relative(3)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 12,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let envelope = sign_academy_licence(&terms, &keypair.signing_key)?;
            let expected = AcademyExpected::from(&terms);
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope,
                    public_key: keypair.verifying_key,
                    expected,
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;

            db.sql(&format!(
                "select private.configure_academy_course_access({},{},true);\
                 insert into auth.users(id,email,email_confirmed_at) values\
                 ({},'academy-mail-admin@example.invalid',now()),\
                 ({},'academy-instructor@example.invalid',now());\
                 insert into public.user_roles(user_id,role) values ({},'admin'),({},'lecturer');",
                q(&installation),
                q(&terms.release_commit),
                q(&admin),
                q(&outsider),
                q(&admin),
                q(&outsider),
            ))
            .await?;

            let email = "old-academy-recipient@example.invalid";
            let original = academy_request(
                &db,
                &admin,
                "reserve_academy_account",
                &format!(
                    "{},{},'Fictional Academy recipient','lecturer',null,'invite'",
                    q(&random_uuid()),
                    q(email),
                ),
                "POST",
            )
            .await?;
            let creation_id = original["creation_id"]
                .as_str()
                .expect("creation_id")
                .to_owned();

            let err = academy_request(
                &db,
                &admin,
                "academy_reject_invitation_delivery",
                &q(&creation_id),
                "POST",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.sql(&format!(
                    "begin;set local role service_role;\
                     set local request.jwt.claims='{{\"role\":\"service_role\"}}';\
                     set local request.path='/rpc/academy_reject_invitation_delivery';\
                     set local request.method='POST';select public.require_portal_access();\
                     select public.academy_reject_invitation_delivery({});commit",
                    q(&creation_id),
                ))
                .await?,
                "t"
            );

            let initial = academy_request(&db, &admin, "mail_delivery_failures", "", "GET").await?;
            assert_eq!(
                find_failure(&initial, &creation_id)["retry_allowed"],
                true
            );

            let err = academy_request(&db, &outsider, "mail_delivery_failures", "", "GET")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let desired = "correct-academy-recipient@example.invalid";
            let key = random_uuid();
            let payload = format!("{},{},{}", q(&creation_id), q(desired), q(&key));
            let accepted = academy_request(
                &db,
                &admin,
                "academy_reserve_invitation_delivery_retry",
                &payload,
                "POST",
            )
            .await?;
            assert_eq!(accepted["status"], "reserved");
            assert_eq!(accepted["email"], desired);
            assert_eq!(accepted["role"], "lecturer");
            assert_eq!(
                academy_request(
                    &db,
                    &admin,
                    "academy_reserve_invitation_delivery_retry",
                    &payload,
                    "POST",
                )
                .await?["status"],
                "in_progress"
            );

            let err = academy_request(
                &db,
                &admin,
                "academy_reserve_invitation_delivery_retry",
                &format!("{},{},{}", q(&creation_id), q(desired), q(&random_uuid())),
                "POST",
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            assert_eq!(
                academy_request(&db, &admin, "mail_delivery_failures", "", "GET")
                    .await?
                    .as_array()
                    .expect("failures array")
                    .len(),
                0
            );
            println!(
                "PASS {edition} invitation recovery uses the licensed native administration gate and a scoped replacement"
            );

            let company = random_uuid();
            let org = random_uuid();
            let course = random_uuid();
            let template = random_uuid();
            let lost_course = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) \
                 values ({},{},now());\
                 insert into public.user_roles(user_id,role) values ({},'client');\
                 insert into public.organisations(id,name) values ({},'Fictional Academy company');\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});\
                 insert into public.course_templates(id,title) values ({},'Fictional Academy course');\
                 insert into public.course_runs(id,template_id,organisation_id) \
                 values ({},{},{}),({},{},{});",
                q(&company),
                q(&format!("{company}@example.invalid")),
                q(&company),
                q(&org),
                q(&company),
                q(&org),
                q(&template),
                q(&course),
                q(&template),
                q(&org),
                q(&lost_course),
                q(&template),
                q(&org),
            ))
            .await?;

            let company_invite = |course_id: &str, address: &str| {
                let db = Arc::clone(&db);
                let company = company.clone();
                let course_id = course_id.to_owned();
                let address = address.to_owned();
                async move {
                    let raw = academy_service(
                        &db,
                        "reserve_academy_company_invitation",
                        &format!(
                            "{},{},{},'Fictional company learner',{}",
                            q(&company),
                            q(&random_uuid()),
                            q(&address),
                            q(&course_id),
                        ),
                    )
                    .await?;
                    let result: Value = serde_json::from_str(&raw)?;
                    assert_eq!(result["status"], "reserved");
                    let cid = result["creation_id"]
                        .as_str()
                        .expect("creation_id")
                        .to_owned();
                    assert_eq!(
                        academy_service(
                            &db,
                            "academy_reject_invitation_delivery",
                            &q(&cid)
                        )
                        .await?,
                        "t"
                    );
                    Ok::<String, QaError>(cid)
                }
            };

            let original_course_invite =
                company_invite(&course, "original-company@example.invalid").await?;
            let stale_company_invite =
                company_invite(&lost_course, "lost-course-company@example.invalid").await?;
            db.sql(&format!(
                "update public.course_runs set archived_at=now() where id={}",
                q(&lost_course)
            ))
            .await?;

            let failures_after_archive =
                academy_request(&db, &admin, "mail_delivery_failures", "", "GET").await?;
            assert_eq!(
                find_failure(&failures_after_archive, &stale_company_invite)["retry_allowed"],
                false
            );

            let err = academy_request(
                &db,
                &admin,
                "academy_reserve_invitation_delivery_retry",
                &format!(
                    "{},'archived-course@example.invalid',{}",
                    q(&stale_company_invite),
                    q(&random_uuid()),
                ),
                "POST",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let same_scope = academy_request(
                &db,
                &admin,
                "academy_reserve_invitation_delivery_retry",
                &format!(
                    "{},'corrected-company@example.invalid',{}",
                    q(&original_course_invite),
                    q(&random_uuid()),
                ),
                "POST",
            )
            .await?;
            assert_eq!(same_scope["status"], "reserved");
            assert_eq!(same_scope["organisation_id"], org);
            assert_eq!(same_scope["role"], "participant");
            let same_scope_id = same_scope["creation_id"]
                .as_str()
                .expect("same_scope creation_id");
            assert_eq!(
                db.sql(&format!(
                    "select delivery_course_id from private.academy_account_requests \
                     where id={}",
                    q(same_scope_id)
                ))
                .await?,
                course
            );
            println!(
                "PASS {edition} company invitations preserve the exact course and reject archived courses"
            );

            Ok(())
        })
        .await
        .expect("db_academy_mail_delivery_recovery failed");
    }
}
