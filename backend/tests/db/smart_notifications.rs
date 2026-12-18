//! Ported from `scripts/smart-notifications-db-tests.mjs`.
//! Disposable queue/event regressions, including real Supabase legacy-GUC semantics.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_smart_notifications() {
    if !require_portal_test_mode("db_smart_notifications") {
        return;
    }

    with_default_test_database("smart_notifications", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let learner = random_uuid();
        let client = random_uuid();
        let admin = random_uuid();

        let users_values = [&owner, &peer, &learner, &client, &admin]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)values{users_values};\
             insert into public.user_roles(user_id,role)values({},'lecturer'),({},'lecturer'),({},'participant'),({},'client'),({},'admin');",
            q(&owner),
            q(&peer),
            q(&learner),
            q(&client),
            q(&admin),
        ))
        .await?;

        let task = random_uuid();
        let room = random_uuid();
        let message = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let session = random_uuid();
        let claim = random_uuid();
        let job = random_uuid();
        let question = random_uuid();
        let prep = random_uuid();

        let mut dm_pair = [owner.clone(), peer.clone()];
        dm_pair.sort();
        let dm_key = dm_pair.join(":");

        db.sql(&format!(
            "insert into public.chat_rooms(id,kind,owner_id,dm_key)values({},'dm',{},{});\
             insert into public.chat_members(room_id,user_id)values({},{}),({},{});\
             insert into public.messages(id,room_id,sender_id,body,client_id,request_hash)values({},{},{},'Private message never in external payload',{},'fictional');\
             insert into private.work_tasks(id,creator_id,assignee_id,scope,title,due_at,source_message_id,client_id,request_payload)values({},{},{},'private','Private task title',now()+interval '1 hour',{},{},'{{}}');",
            q(&room),
            q(&owner),
            q(&dm_key),
            q(&room),
            q(&owner),
            q(&room),
            q(&peer),
            q(&message),
            q(&room),
            q(&owner),
            q(&random_uuid()),
            q(&task),
            q(&owner),
            q(&owner),
            q(&message),
            q(&random_uuid()),
        ))
        .await?;

        let helper = |who: &str, kind: &str, id: &str| {
            let db = db.clone();
            let stmt = format!(
                "select private.notification_delivery_allowed({},{},{})",
                q(who),
                q(kind),
                q(id),
            );
            async move { db.sql(&stmt).await }
        };

        assert_eq!(helper(&owner, "task_due", &task).await?, "t");
        assert_eq!(helper(&peer, "task_due", &task).await?, "f");
        assert_eq!(helper(&admin, "task_due", &task).await?, "f");

        // Match the actual Supabase helper, which may prefer a legacy sub GUC.
        db.sql(
            "create or replace function auth.uid() returns uuid language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claim.sub',true),''),(nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub'))::uuid$$;",
        )
        .await?;

        let claims = json!({
            "sub": peer,
            "role": "authenticated",
            "aal": "aal1",
            "custom": "preserved",
        })
        .to_string();

        assert_eq!(
            db.sql(&format!(
                "begin;set local request.jwt.claim.sub={};set local request.jwt.claims={};select private.notification_delivery_allowed({},'task_due',{})||':'||private.notification_delivery_allowed({},'task_due',{})||':'||auth.uid()||':'||(current_setting('request.jwt.claims')={});rollback;",
                q(&peer),
                q(&claims),
                q(&owner),
                q(&task),
                q(&peer),
                q(&task),
                q(&claims),
            ))
            .await?,
            format!("true:false:{peer}:true"),
        );

        assert_eq!(
            db.sql(&format!(
                "begin;set local request.jwt.claim.sub={};set local request.jwt.claims={};
              select private.notification_delivery_allowed({},'claim_cancelled',{})||
                ':'||auth.uid()||':'||(current_setting('request.jwt.claims')={});rollback;",
                q(&peer),
                q(&claims),
                q(&owner),
                q(&random_uuid()),
                q(&claims),
            ))
            .await?,
            format!("true:{peer}:true"),
            "A current recipient can receive a cancellation without a live target; caller claims survive"
        );

        db.sql(&format!(
            "begin;create or replace function private.notification_target(p_kind text,p_resource uuid)returns jsonb language plpgsql stable security definer set search_path='' as $test$begin raise exception 'Fictional target failure';end;$test$;set local request.jwt.claim.sub={};set local request.jwt.claims={};do $test$begin begin perform private.notification_delivery_allowed({},'task_due',{});raise exception 'Expected failure';exception when raise_exception then if auth.uid()<>{}::uuid or current_setting('request.jwt.claims')<>{} then raise exception 'Claims escaped exception';end if;end;end;$test$;rollback;",
            q(&peer),
            q(&claims),
            q(&owner),
            q(&task),
            q(&peer),
            q(&claims),
        ))
        .await?;

        assert_eq!(
            db.sql("select has_function_privilege('authenticated','private.notification_delivery_allowed(uuid,text,uuid)','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('service_role','private.notification_delivery_allowed(uuid,text,uuid)','execute')")
                .await?,
            "f"
        );
        println!(
            "PASS Queue-recipient ACL checks isolate two identities and administrators, retain exact caller claims after success/denial/error, and expose no helper"
        );

        db.sql(&format!(
            "update private.delivery_preferences set email_enabled=true where user_id={};",
            q(&owner)
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select private.generate_due_work_notifications({})",
                q(&owner)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.generate_due_work_notifications({})",
                q(&owner)
            ))
            .await?,
            "0"
        );
        let notice = db
            .sql(&format!(
                "select id from public.notifications where user_id={} and kind='task_due'",
                q(&owner)
            ))
            .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.notification_email_outbox where notification_id={}",
                q(&notice)
            ))
            .await?,
            "1"
        );

        let lease_arr = db
            .sql_json("begin;set local role service_role;select public.lease_notification_emails(1);commit;")
            .await?;
        let lease = lease_arr
            .as_array()
            .and_then(|arr| arr.first())
            .ok_or_else(|| QaError::new("lease_notification_emails returned empty"))?;
        let lease_id = lease["id"]
            .as_str()
            .ok_or_else(|| QaError::new("lease.id missing"))?;
        let lease_token = lease["lease_token"]
            .as_str()
            .ok_or_else(|| QaError::new("lease.lease_token missing"))?;

        db.sql(&format!(
            "update public.chat_members set removed_at=now() where user_id={} and room_id={}",
            q(&owner),
            q(&room),
        ))
        .await?;
        assert_eq!(helper(&owner, "task_due", &task).await?, "f");
        assert_eq!(
            db.sql(&format!(
                "begin;set local role service_role;select public.prepare_notification_email({},{}) is null;commit;",
                q(lease_id),
                q(lease_token),
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select state from private.notification_email_outbox where id={}",
                q(lease_id)
            ))
            .await?,
            "suppressed"
        );

        db.sql(&format!(
            "update private.notification_preferences set reminders=false where user_id={};delete from public.notifications where id={};",
            q(&owner),
            q(&notice),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select private.generate_due_work_notifications({})",
                q(&owner)
            ))
            .await?,
            "0"
        );
        println!(
            "PASS Idempotent due source, opt-out, email queue and current private-message revocation before actual dispatch"
        );

        db.sql(&format!(
            "insert into public.organisations(id,name)values({},'Fictional academy');\
             insert into public.client_organisation_memberships(user_id,organisation_id)values({},{});\
             insert into public.course_templates(id,title)values({},'Fictional notified course');\
             insert into public.course_runs(id,template_id,organisation_id)values({},{},{});\
             insert into public.course_sessions(id,course_run_id,starts_at,ends_at)values({},{},now(),now()+interval '1 hour');\
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)values({},{},'enrolled',{});\
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)values({},{},'Fictional job','Fictional academy','online','filled',100,'EUR','fixed_total',100,'Fictional');\
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)values({},{},{},{},100,'EUR','fixed_total',100,'Fictional',1);",
            q(&organisation),
            q(&client),
            q(&organisation),
            q(&template),
            q(&run),
            q(&template),
            q(&organisation),
            q(&session),
            q(&run),
            q(&run),
            q(&learner),
            q(&admin),
            q(&job),
            q(&run),
            q(&claim),
            q(&job),
            q(&owner),
            q(&random_uuid()),
        ))
        .await?;

        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&organisation),
                q(&random_uuid()),
            ),
        )
        .await?;

        let membership_request = random_uuid();
        db.sql(&format!(
            "insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) values ({},{},{},{},
      (select luminovia_user_id from public.profiles where id={}),
      {},'accepted',now()+interval '14 days');
      insert into private.company_participant_memberships(
        organisation_id,user_id,status,link_request_id,invited_by,joined_at
      ) values ({},{},'active',{},{},now());",
            q(&membership_request),
            q(&organisation),
            q(&admin),
            q(&random_uuid()),
            q(&learner),
            q(&learner),
            q(&organisation),
            q(&learner),
            q(&membership_request),
            q(&admin),
        ))
        .await?;

        let direct_question_err = db
            .actor(
                &learner,
                &format!(
                    "insert into private.course_questions(id,run_id,author_id,body)values({},{},{},'Fictional question')",
                    q(&question),
                    q(&run),
                    q(&learner),
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(direct_question_err.matches("42501"), "{direct_question_err}");

        db.actor(
            &learner,
            &format!(
                "select public.course_workspace_action({},'question',jsonb_build_object('body','Fictional question'),0)",
                q(&run),
            ),
        )
        .await?;

        let qid = db
            .sql(&format!(
                "select id from private.course_questions where run_id={} limit 1",
                q(&run)
            ))
            .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and kind='course_question' and user_id={}",
                q(&qid),
                q(&owner),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and user_id in({},{})",
                q(&qid),
                q(&peer),
                q(&client),
            ))
            .await?,
            "0"
        );
        assert_eq!(helper(&owner, "course_question", &qid).await?, "t");
        assert_eq!(helper(&client, "course_question", &qid).await?, "f");

        db.sql(&format!(
            "insert into private.course_preparation_items(id,run_id,label,client_visible)values({},{},'Private staff preparation',false);update private.course_preparation_items set done=true where id={};",
            q(&prep),
            q(&run),
            q(&prep),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and user_id={}",
                q(&prep),
                q(&client),
            ))
            .await?,
            "0"
        );
        db.sql(&format!(
            "update private.course_preparation_items set done=false,client_visible=true where id={}",
            q(&prep),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and user_id={}",
                q(&prep),
                q(&client),
            ))
            .await?,
            "1"
        );
        assert_eq!(helper(&client, "course_preparation_updated", &prep).await?, "t");

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&client),
        ))
        .await?;
        assert_eq!(helper(&client, "course_preparation_updated", &prep).await?, "f");

        // The company account remains active after the membership is removed.
        // Both mark-read modes now use the same visible receipt set as the inbox.
        let hidden_notice = db
            .sql(&format!(
                "
      select id from public.notifications where user_id={}
        and kind='course_preparation_updated' and resource_id={}
    ",
                q(&client),
                q(&prep),
            ))
            .await?;
        let visible_notice = random_uuid();
        db.sql(&format!(
            "insert into public.notifications(id,user_id,kind)
      values ({},{},'activity')",
            q(&visible_notice),
            q(&client),
        ))
        .await?;

        let company_inbox = db
            .actor_json(&client, "select public.notification_inbox()")
            .await?;
        let company_items = company_inbox["items"]
            .as_array()
            .ok_or_else(|| QaError::new("company_inbox.items missing"))?;
        assert!(
            company_items
                .iter()
                .any(|item| item["id"].as_str() == Some(&visible_notice))
        );
        assert!(
            !company_items
                .iter()
                .any(|item| item["id"].as_str() == Some(&hidden_notice))
        );

        let mark_err = db
            .actor(
                &client,
                &format!(
                    "select public.mark_notifications(
          array[{},{}]::uuid[],null,true)",
                    q(&visible_notice),
                    q(&hidden_notice),
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(mark_err.matches("42501"), "{mark_err}");

        assert_eq!(
            db.sql(&format!(
                "select read_at is null from public.notifications
      where id={}",
                q(&visible_notice),
            ))
            .await?,
            "t"
        );
        let as_of = company_inbox["as_of"]
            .as_str()
            .ok_or_else(|| QaError::new("company_inbox.as_of missing"))?;
        assert_eq!(
            db.actor(
                &client,
                &format!(
                    "select public.mark_notifications(null,{},true)",
                    q(as_of),
                ),
            )
            .await?,
            company_items.len().to_string(),
        );
        assert_eq!(
            db.sql(&format!(
                "select read_at is not null from public.notifications
      where id={}",
                q(&visible_notice),
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select read_at is null from public.notifications
      where id={}",
                q(&hidden_notice),
            ))
            .await?,
            "t"
        );
        let target_check = db
            .actor(
                &peer,
                &format!(
                    "select private.notification_target('course_preparation_updated',{})->>'title'",
                    q(&prep),
                ),
            )
            .await
            .unwrap_or_else(|_| "denied".to_owned());
        assert_eq!(target_check, "denied");

        println!(
            "PASS Committed course Q&A/preparation events have exact staff/client audiences; current membership revocation hides target"
        );
        println!("PASS Selected and bulk mark-read respect the Internal inbox's current company scope");

        let quiz = json!({
            "questions": [
                {
                    "prompt": "Fictional directory command?",
                    "options": ["ls", "rm"],
                    "correct": 0,
                }
            ],
            "pass_percent": 80,
            "max_attempts": 2,
            "published": true,
        });
        db.actor(
            &owner,
            &format!(
                "select public.course_workspace_action({},'quiz_config',{},0)",
                q(&run),
                q(&quiz.to_string()),
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where user_id={} and kind='course_quiz_published' and resource_id={}",
                q(&learner),
                q(&run),
            ))
            .await?,
            "1"
        );
        assert_eq!(helper(&learner, "course_quiz_published", &run).await?, "t");

        let document = random_uuid();
        let version = random_uuid();
        let obj_path = format!("fictional/{}", random_uuid());
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({},{},{},'personal','material','Fictional exact shared file.pdf','application/pdf',1,'clean',{});insert into public.document_versions(id,document_id,version,object_path,original_name,sha256,size_bytes,mime_type,status,uploaded_by,client_id)values({},{},1,{},'Fictional exact shared file.pdf',repeat('a',64),1,'application/pdf','clean',{},{});update public.documents set current_version_id={} where id={};",
            q(&document),
            q(&admin),
            q(&admin),
            q(&random_uuid()),
            q(&version),
            q(&document),
            q(&obj_path),
            q(&admin),
            q(&random_uuid()),
            q(&version),
            q(&document),
        ))
        .await?;

        let share_payload = json!({
            "version_id": version,
            "audience": "participants",
            "category": "material",
        });
        let share = || {
            let db = db.clone();
            let admin = admin.clone();
            let run = run.clone();
            let payload_str = share_payload.to_string();
            async move {
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "select public.course_workspace_action({},'resource_share',{},0)",
                        q(&run),
                        q(&payload_str),
                    ),
                )
                .await
            }
        };

        let shared_json: Value = serde_json::from_str(&share().await?)?;
        let resource = shared_json["id"]
            .as_str()
            .ok_or_else(|| QaError::new("shared resource.id missing"))?
            .to_owned();
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where user_id={} and kind='course_resource_shared' and resource_id={}",
                q(&learner),
                q(&resource),
            ))
            .await?,
            "1"
        );
        db.sql(&format!(
            "update public.notifications set read_at=now() where user_id={} and kind='course_resource_shared' and resource_id={};",
            q(&learner),
            q(&resource),
        ))
        .await?;
        share().await?;
        assert_eq!(
            db.sql(&format!(
                "select read_at is not null from public.notifications where user_id={} and kind='course_resource_shared' and resource_id={}",
                q(&learner),
                q(&resource),
            ))
            .await?,
            "t"
        );
        db.actor_with_aal(
            &admin,
            "aal1",
            &format!(
                "select public.course_workspace_action({},'resource_remove',jsonb_build_object('id',{}),0)",
                q(&run),
                q(&resource),
            ),
        )
        .await?;
        share().await?;
        assert_eq!(
            db.sql(&format!(
                "select read_at is null from public.notifications where user_id={} and kind='course_resource_shared' and resource_id={}",
                q(&learner),
                q(&resource),
            ))
            .await?,
            "t"
        );
        println!(
            "PASS Actual quiz-config action notifies after its committed revision; exact resource restoration renews notice while idempotent sharing does not"
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&owner),
        ))
        .await?;
        assert_eq!(helper(&owner, "claim_cancelled", &random_uuid()).await?, "f");
        println!("PASS Existing-identity suspension suppresses even mandatory external receipts");
        println!("5 smart notification PostgreSQL groups passed");

        Ok(())
    })
    .await
    .expect("db_smart_notifications failed");
}
