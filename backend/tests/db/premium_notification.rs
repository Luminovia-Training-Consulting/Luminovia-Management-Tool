//! Ported from `scripts/premium-notification-db-tests.mjs`.
//! Isolated Premium LMS notification recipient and current-delivery checks.

use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

async fn rpc(db: &TestDatabase, user: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    let value = db
        .actor(
            user,
            &format!("select to_jsonb(public.{name}({}))", args.join(",")),
        )
        .await?;
    if value.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&value)?)
    }
}

async fn delivered(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    resource: &str,
) -> Result<String, QaError> {
    db.sql(&format!(
        "select private.notification_delivery_allowed({},{},{})",
        q(who),
        q(kind),
        q(resource),
    ))
    .await
}

async fn service(db: &TestDatabase, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{name}({})),'null'::jsonb);commit;",
        args.join(","),
    ))
    .await
}

fn sorted_item_ids(inbox: &Value) -> Result<Vec<String>, QaError> {
    let items = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("inbox items must be array"))?;
    let mut ids: Vec<String> = items
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("inbox item missing id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    ids.sort();
    Ok(ids)
}

#[tokio::test]
async fn db_premium_notification() {
    if !qa::require_portal_test_mode("db_premium_notification") {
        return;
    }

    let checks = with_default_test_database("premium_notification_test", |db| async move {
        let admin = random_uuid();
        let participant = random_uuid();
        let company_a = random_uuid();
        let company_b = random_uuid();
        let template = random_uuid();
        let run_a = random_uuid();
        let run_b = random_uuid();
        let room_a = random_uuid();
        let room_b = random_uuid();
        let message_a = random_uuid();
        let message_b = random_uuid();
        let question_a = random_uuid();
        let question_b = random_uuid();
        let membership_a = random_uuid();
        let membership_b = random_uuid();

        let notification_a = random_uuid();
        let notification_b = random_uuid();
        let chat_notice_a = random_uuid();
        let chat_notice_b = random_uuid();
        let operational_notice = random_uuid();
        let mut email_notice_b = String::new();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n      values ({admin},'fixture-admin@example.invalid',now()),\n             ({participant},'fixture-participant@example.invalid',now());\n      insert into public.user_roles(user_id,role)\n      values ({admin},'admin'),({participant},'participant');\n      insert into public.organisations(id,name)\n      values ({company_a},'Fictional Company A'),({company_b},'Fictional Company B');\n      insert into public.course_templates(id,title,syllabus)\n      values ({template},'Fictional Premium Course','Fictional syllabus');\n      insert into public.course_runs(id,template_id,organisation_id)\n      values ({run_a},{template},{company_a}),\n             ({run_b},{template},{company_b});\n      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n      values ({run_a},{participant},'enrolled',{admin}),\n             ({run_b},{participant},'enrolled',{admin});\n      insert into private.company_participant_link_requests(\n        id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at\n      ) values ({membership_a},{company_a},{admin},{req_a},\n        (select luminovia_user_id from public.profiles where id={participant}),\n        {participant},'accepted',now()+interval '14 days'),\n        ({membership_b},{company_b},{admin},{req_b},\n        (select luminovia_user_id from public.profiles where id={participant}),\n        {participant},'accepted',now()+interval '14 days');\n      insert into private.company_participant_memberships(\n        organisation_id,user_id,status,link_request_id,invited_by,joined_at\n      ) values ({company_a},{participant},'active',{membership_a},{admin},now()),\n        ({company_b},{participant},'active',{membership_b},{admin},now());\n      insert into public.chat_rooms(id,kind,title,owner_id,course_run_id)\n      values ({room_a},'participant_course','Fictional A chat',{admin},{run_a}),\n        ({room_b},'participant_course','Fictional B chat',{admin},{run_b});\n      insert into public.chat_members(room_id,user_id)\n      values ({room_a},{admin}),({room_a},{participant}),\n        ({room_b},{admin}),({room_b},{participant});\n      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body)\n      values ({message_a},{room_a},{admin},{cid_a},'fixture-a','Fictional A text'),\n        ({message_b},{room_b},{admin},{cid_b},'fixture-b','Fictional B text');\n      insert into private.course_questions(id,run_id,author_id,body,answer)\n      values ({question_a},{run_a},{participant},'Fictional A question','Fictional answer'),\n        ({question_b},{run_b},{participant},'Fictional B question','Fictional answer');",
            admin = q(&admin),
            participant = q(&participant),
            company_a = q(&company_a),
            company_b = q(&company_b),
            template = q(&template),
            run_a = q(&run_a),
            run_b = q(&run_b),
            membership_a = q(&membership_a),
            membership_b = q(&membership_b),
            req_a = q(&random_uuid()),
            req_b = q(&random_uuid()),
            room_a = q(&room_a),
            room_b = q(&room_b),
            message_a = q(&message_a),
            message_b = q(&message_b),
            cid_a = q(&random_uuid()),
            cid_b = q(&random_uuid()),
            question_a = q(&question_a),
            question_b = q(&question_b),
        ))
        .await?;

        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[
                q(&company_a),
                "true".to_owned(),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[
                q(&company_b),
                "true".to_owned(),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;

        db.sql(&format!(
            "insert into public.notifications(id,user_id,kind,resource_id)\n      values ({na},{participant},'course_answer',{qa}),\n        ({nb},{participant},'course_answer',{qb}),\n        ({ca},{participant},'chat_message',{ma}),\n        ({cb},{participant},'chat_message',{mb}),\n        ({op},{participant},'claim_confirmed',{op_res});",
            na = q(&notification_a),
            nb = q(&notification_b),
            ca = q(&chat_notice_a),
            cb = q(&chat_notice_b),
            op = q(&operational_notice),
            participant = q(&participant),
            qa = q(&question_a),
            qb = q(&question_b),
            ma = q(&message_a),
            mb = q(&message_b),
            op_res = q(&random_uuid()),
        ))
        .await?;

        let mut checks = 0_usize;

        check(
            "Participant inbox and both external delivery gates use current course scope",
            &mut checks,
            || async {
                let inbox = rpc(
                    &db,
                    &participant,
                    "notification_inbox",
                    &[
                        "false".to_owned(),
                        "null".to_owned(),
                        "null".to_owned(),
                        "40".to_owned(),
                    ],
                )
                .await?;
                let mut expected_ids = vec![
                    notification_a.clone(),
                    notification_b.clone(),
                    chat_notice_a.clone(),
                    chat_notice_b.clone(),
                ];
                expected_ids.sort();
                assert_eq!(sorted_item_ids(&inbox)?, expected_ids);
                assert_eq!(inbox["unread_count"], 4);
                let chat_item = inbox["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("inbox items must be array"))?
                    .iter()
                    .find(|item| item["id"].as_str() == Some(chat_notice_a.as_str()))
                    .ok_or_else(|| QaError::new("missing chatNoticeA"))?;
                assert_eq!(
                    chat_item["href"],
                    format!("/courses/{run_a}/workspace#course-chat")
                );
                assert_eq!(
                    delivered(&db, &participant, "course_answer", &question_a).await?,
                    "t"
                );
                assert_eq!(
                    delivered(&db, &participant, "chat_message", &message_a).await?,
                    "t"
                );
                assert_eq!(
                    delivered(&db, &participant, "claim_confirmed", &random_uuid()).await?,
                    "f"
                );
                assert_eq!(
                    db.actor(
                        &participant,
                        "set local request.path='/rpc/notification_inbox';select private.require_portal_access();select 1",
                    )
                    .await?,
                    "1"
                );
                let err = db
                    .actor(
                        &participant,
                        "set local request.path='/rpc/notification_preferences';select private.require_portal_access()",
                    )
                    .await
                    .unwrap_err();
                assert!(err.matches("42501"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "A leased email is suppressed after OFF while B remains preparable",
            &mut checks,
            || async {
                let email_question_a = random_uuid();
                let email_question_b = random_uuid();
                let email_notice_a = random_uuid();
                let notice_b = random_uuid();
                email_notice_b = notice_b;
                db.sql(&format!(
                    "update private.delivery_preferences set email_enabled=true\n          where user_id={participant};\n          insert into private.course_questions(id,run_id,author_id,body,answer)\n          values ({eqa},{run_a},{participant},'Fictional queued A','Answer A'),\n            ({eqb},{run_b},{participant},'Fictional queued B','Answer B');\n          insert into public.notifications(id,user_id,kind,resource_id)\n          values ({ena},{participant},'course_answer',{eqa}),\n            ({enb},{participant},'course_answer',{eqb});",
                    participant = q(&participant),
                    eqa = q(&email_question_a),
                    eqb = q(&email_question_b),
                    run_a = q(&run_a),
                    run_b = q(&run_b),
                    ena = q(&email_notice_a),
                    enb = q(&email_notice_b),
                ))
                .await?;
                let leases =
                    service(&db, "lease_notification_emails", &["10".to_owned()]).await?;
                let lease_list = leases
                    .as_array()
                    .ok_or_else(|| QaError::new("leases must be array"))?;
                assert_eq!(lease_list.len(), 2);
                rpc(
                    &db,
                    &admin,
                    "set_company_premium",
                    &[
                        q(&company_a),
                        "false".to_owned(),
                        "1".to_owned(),
                        q(&random_uuid()),
                    ],
                )
                .await?;
                let mut prepared = Vec::with_capacity(lease_list.len());
                for lease in lease_list {
                    let lease_id = lease["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("lease missing id"))?;
                    let lease_token = lease["lease_token"]
                        .as_str()
                        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
                    prepared.push(
                        service(
                            &db,
                            "prepare_notification_email",
                            &[q(lease_id), q(lease_token)],
                        )
                        .await?,
                    );
                }
                let truthy: Vec<&Value> = prepared.iter().filter(|v| !v.is_null()).collect();
                assert_eq!(truthy.len(), 1);
                assert_eq!(
                    truthy[0]["recipient"],
                    "fixture-participant@example.invalid"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.notification_email_outbox\n          where notification_id={} and state='suppressed'",
                        q(&email_notice_a),
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.notification_email_outbox\n          where notification_id={} and state='sending'",
                        q(&email_notice_b),
                    ))
                    .await?,
                    "1"
                );
                Ok(())
            },
        )
        .await?;

        check(
            "A OFF retains receipts but removes A inbox, direct rows and email/push eligibility",
            &mut checks,
            || async {
                let inbox = rpc(
                    &db,
                    &participant,
                    "notification_inbox",
                    &[
                        "false".to_owned(),
                        "null".to_owned(),
                        "null".to_owned(),
                        "40".to_owned(),
                    ],
                )
                .await?;
                let mut expected_ids = vec![
                    notification_b.clone(),
                    chat_notice_b.clone(),
                    email_notice_b.clone(),
                ];
                expected_ids.sort();
                assert_eq!(sorted_item_ids(&inbox)?, expected_ids);
                assert_eq!(inbox["unread_count"], 3);
                assert_eq!(
                    db.actor(&participant, "select count(*) from public.notifications")
                        .await?,
                    "3"
                );
                assert_eq!(
                    delivered(&db, &participant, "course_answer", &question_a).await?,
                    "f"
                );
                assert_eq!(
                    delivered(&db, &participant, "chat_message", &message_a).await?,
                    "f"
                );
                assert_eq!(
                    delivered(&db, &participant, "course_answer", &question_b).await?,
                    "t"
                );
                assert_eq!(
                    delivered(&db, &participant, "chat_message", &message_b).await?,
                    "t"
                );
                let err = rpc(
                    &db,
                    &participant,
                    "mark_notifications",
                    &[
                        format!("{}::uuid[]", q(&format!("{{{notification_a}}}"))),
                        "null".to_owned(),
                        "true".to_owned(),
                    ],
                )
                .await
                .unwrap_err();
                assert!(err.matches("42501"), "{err}");
                assert_eq!(
                    rpc(
                        &db,
                        &participant,
                        "mark_notifications",
                        &[
                            format!("{}::uuid[]", q(&format!("{{{notification_b}}}"))),
                            "null".to_owned(),
                            "true".to_owned(),
                        ],
                    )
                    .await?,
                    1
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.notifications\n          where user_id={}",
                        q(&participant),
                    ))
                    .await?,
                    "7"
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Removing B association stops all remaining Premium notification delivery",
            &mut checks,
            || async {
                rpc(
                    &db,
                    &admin,
                    "remove_company_participant",
                    &[
                        q(&company_b),
                        q(&participant),
                        "1".to_owned(),
                        q(&random_uuid()),
                    ],
                )
                .await?;
                let inbox = rpc(
                    &db,
                    &participant,
                    "notification_inbox",
                    &[
                        "false".to_owned(),
                        "null".to_owned(),
                        "null".to_owned(),
                        "40".to_owned(),
                    ],
                )
                .await?;
                assert_eq!(inbox["items"], json!([]));
                assert_eq!(
                    delivered(&db, &participant, "course_answer", &question_b).await?,
                    "f"
                );
                assert_eq!(
                    delivered(&db, &participant, "chat_message", &message_b).await?,
                    "f"
                );
                assert_eq!(
                    db.actor(&participant, "select count(*) from public.notifications")
                        .await?,
                    "0"
                );
                Ok(())
            },
        )
        .await?;

        Ok(checks)
    })
    .await
    .expect("db_premium_notification failed");

    println!("PASS: {checks} isolated Premium notification groups.");
}
