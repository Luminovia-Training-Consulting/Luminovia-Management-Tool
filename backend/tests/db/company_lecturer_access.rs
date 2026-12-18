//! Ported from `scripts/company-lecturer-access-db-tests.mjs`.
//! Company/lecturer profiles and direct messages require a persisted assignment relationship.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::Value;
use std::sync::Arc;

async fn rpc_value(
    db: &TestDatabase,
    actor_id: &str,
    name: &str,
    args: &[&str],
) -> Result<String, QaError> {
    let quoted = args.iter().map(|a| q(a)).collect::<Vec<_>>().join(",");
    db.actor(actor_id, &format!("select public.{name}({quoted})"))
        .await
}

async fn rpc_rows(
    db: &TestDatabase,
    actor_id: &str,
    name: &str,
    args: &[&str],
) -> Result<Vec<Value>, QaError> {
    let quoted = args.iter().map(|a| q(a)).collect::<Vec<_>>().join(",");
    let val = db
        .actor_json(
            actor_id,
            &format!("select coalesce(json_agg(x),'[]'::json) from public.{name}({quoted}) x"),
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new(format!("{name} did not return a JSON array")))
}

fn ids_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn assert_rejects_any_icase(res: Result<impl std::fmt::Debug, QaError>, patterns: &[&str]) {
    let err = res.expect_err("expected query/RPC rejection");
    let lower = err.message.to_ascii_lowercase();
    assert!(
        patterns
            .iter()
            .any(|p| err.matches(p) || lower.contains(&p.to_ascii_lowercase())),
        "expected error matching one of {patterns:?}, got: {err}"
    );
}

#[tokio::test]
async fn db_company_lecturer_access() {
    if !qa::require_portal_test_mode("db_company_lecturer_access") {
        return;
    }

    with_default_test_database("company_lecturer_access", |db: Arc<TestDatabase>| async move {
        let client = random_uuid();
        let unrelated_client = random_uuid();
        let historical_client = random_uuid();
        let lecturer = random_uuid();
        let unrelated_lecturer = random_uuid();
        let manager = random_uuid();
        let organisation = random_uuid();
        let unrelated_organisation = random_uuid();
        let historical_organisation = random_uuid();
        let template = random_uuid();
        let current_run = random_uuid();
        let historical_run = random_uuid();
        let current_job = random_uuid();
        let historical_job = random_uuid();
        let current_claim = random_uuid();
        let historical_claim = random_uuid();
        let stale_room = random_uuid();
        let stale_group = random_uuid();

        let users = [
            (&client, "client", "Fictional Current Company"),
            (&unrelated_client, "client", "Fictional Unrelated Company"),
            (&historical_client, "client", "Fictional Former Company"),
            (&lecturer, "lecturer", "Fictional Lecturer One"),
            (&unrelated_lecturer, "lecturer", "Fictional Lecturer Two"),
            (&manager, "management", "Fictional Manager"),
        ];

        let auth_values = users
            .iter()
            .map(|(id, _, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role, _)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let profile_updates = users
            .iter()
            .map(|(id, _, name)| {
                format!(
                    "update public.profiles set display_name={} where id={};",
                    q(name),
                    q(id)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
      values {auth_values};
    insert into public.user_roles(user_id,role)
      values {role_values};
    {profile_updates}
    insert into public.organisations(id,name) values
      ({},'Fictional Current Organisation'),
      ({},'Fictional Unrelated Organisation'),
      ({},'Fictional Historical Organisation');
    insert into public.client_organisation_memberships(user_id,organisation_id) values
      ({},{}),
      ({},{}),
      ({},{});
    insert into private.company_premium_settings(organisation_id,enabled) values
      ({},true),
      ({},true),
      ({},true);
    insert into public.course_templates(id,title) values ({},'Fictional Course');
    insert into public.course_runs(id,template_id,organisation_id) values
      ({},{},{}),
      ({},{},{});
    insert into public.jobs(
      id,course_run_id,title,customer_name,delivery_type,status,amount,currency,
      rate_unit,total_amount,terms
    ) values
      ({},{},'Fictional Current Assignment','Current Company','online','filled',0,'EUR','per_hour',0,'Terms'),
      ({},{},'Fictional Past Assignment','Former Company','online','filled',0,'EUR','per_hour',0,'Terms');
    insert into public.job_claims(
      id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,
      total_amount,terms,terms_version
    ) values
      ({},{},{},{},'confirmed',0,'EUR','per_hour',0,'Terms',1),
      ({},{},{},{},'cancelled',0,'EUR','per_hour',0,'Terms',1);
    insert into public.chat_rooms(id,kind,dm_key)
      values ({},'dm',{});
    insert into public.chat_members(room_id,user_id) values
      ({},{}),
      ({},{});
    insert into public.chat_rooms(id,kind,course_run_id)
      values ({},'participant_course',{});
    insert into public.chat_members(room_id,user_id) values
      ({},{}),
      ({},{});
  ",
            q(&organisation),
            q(&unrelated_organisation),
            q(&historical_organisation),
            q(&client),
            q(&organisation),
            q(&unrelated_client),
            q(&unrelated_organisation),
            q(&historical_client),
            q(&historical_organisation),
            q(&organisation),
            q(&unrelated_organisation),
            q(&historical_organisation),
            q(&template),
            q(&current_run),
            q(&template),
            q(&organisation),
            q(&historical_run),
            q(&template),
            q(&historical_organisation),
            q(&current_job),
            q(&current_run),
            q(&historical_job),
            q(&historical_run),
            q(&current_claim),
            q(&current_job),
            q(&lecturer),
            q(&random_uuid()),
            q(&historical_claim),
            q(&historical_job),
            q(&lecturer),
            q(&random_uuid()),
            q(&stale_room),
            q(&format!("stale:{stale_room}")),
            q(&stale_room),
            q(&unrelated_client),
            q(&stale_room),
            q(&lecturer),
            q(&stale_group),
            q(&historical_run),
            q(&stale_group),
            q(&unrelated_client),
            q(&stale_group),
            q(&lecturer),
        ))
        .await?;

        let current_contacts = rpc_rows(&db, &client, "chat_contacts", &[]).await?;
        assert_eq!(ids_of(&current_contacts), vec![lecturer.clone()]);
        assert_eq!(rpc_rows(&db, &unrelated_client, "chat_contacts", &[]).await?, Vec::<Value>::new());

        // A separate teaching role cannot turn a company account into an unscoped company contact.
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'lecturer')",
            q(&unrelated_client)
        ))
        .await?;
        let scoped_check = async {
            assert!(
                !ids_of(&rpc_rows(&db, &lecturer, "chat_contacts", &[]).await?)
                    .contains(&unrelated_client)
            );
            assert!(
                !ids_of(&rpc_rows(&db, &unrelated_client, "chat_contacts", &[]).await?)
                    .contains(&lecturer)
            );
            assert_rejects_any_icase(
                rpc_value(&db, &unrelated_client, "person_profile", &[&lecturer]).await,
                &["42501"],
            );
            Ok::<(), QaError>(())
        }
        .await;
        let cleanup_res = db
            .sql(&format!(
                "delete from public.user_roles where user_id={} and role='lecturer'",
                q(&unrelated_client)
            ))
            .await;
        scoped_check?;
        cleanup_res?;

        assert!(
            !ids_of(&rpc_rows(&db, &lecturer, "chat_contacts", &[]).await?)
                .contains(&unrelated_client)
        );
        assert_eq!(
            ids_of(&rpc_rows(&db, &historical_client, "chat_contacts", &[]).await?),
            vec![lecturer.clone()]
        );
        let lecturer_contacts = ids_of(&rpc_rows(&db, &lecturer, "chat_contacts", &[]).await?);
        assert!(lecturer_contacts.contains(&client));
        assert!(lecturer_contacts.contains(&historical_client));
        assert!(!lecturer_contacts.contains(&unrelated_client));
        assert!(
            !ids_of(&rpc_rows(&db, &manager, "chat_contacts", &[]).await?).contains(&client)
        );

        let current_profiles: Vec<Value> =
            serde_json::from_str(&rpc_value(&db, &client, "people_directory", &[]).await?)?;
        let unrelated_profiles: Vec<Value> = serde_json::from_str(
            &rpc_value(&db, &unrelated_client, "people_directory", &[]).await?,
        )?;
        let historical_profiles: Vec<Value> = serde_json::from_str(
            &rpc_value(&db, &historical_client, "people_directory", &[]).await?,
        )?;
        assert_eq!(ids_of(&current_profiles), vec![lecturer.clone()]);
        assert_eq!(unrelated_profiles, Vec::<Value>::new());
        assert_eq!(ids_of(&historical_profiles), vec![lecturer.clone()]);
        assert_rejects_any_icase(
            rpc_value(&db, &client, "person_profile", &[&unrelated_lecturer]).await,
            &["Profile access denied"],
        );

        let current_room = rpc_value(&db, &client, "create_dm", &[&lecturer]).await?;
        let historical_room =
            rpc_value(&db, &historical_client, "create_dm", &[&lecturer]).await?;
        let message_id = rpc_value(
            &db,
            &client,
            "send_message",
            &[&current_room, "Fictional matched message", &random_uuid()],
        )
        .await?;
        let historical_message_id = rpc_value(
            &db,
            &historical_client,
            "send_message",
            &[
                &historical_room,
                "Fictional historical message",
                &random_uuid(),
            ],
        )
        .await?;
        let historical_messages =
            rpc_rows(&db, &lecturer, "chat_messages", &[&historical_room]).await?;
        let current_messages =
            rpc_rows(&db, &lecturer, "chat_messages", &[&current_room]).await?;
        assert!(!message_id.is_empty());
        assert!(!historical_message_id.is_empty());
        assert!(
            historical_messages
                .iter()
                .any(|m| m["body"] == "Fictional historical message")
        );
        assert!(
            current_messages
                .iter()
                .any(|m| m["body"] == "Fictional matched message")
        );
        assert!(
            ids_of(&rpc_rows(&db, &lecturer, "chat_rooms_list", &[]).await?)
                .contains(&current_room)
        );
        assert!(
            ids_of(&rpc_rows(&db, &client, "chat_rooms_list", &[]).await?).contains(&current_room)
        );

        assert_rejects_any_icase(
            rpc_value(&db, &client, "create_dm", &[&unrelated_lecturer]).await,
            &["contact", "access denied", "not allowed"],
        );
        assert_rejects_any_icase(
            rpc_value(&db, &unrelated_client, "create_dm", &[&lecturer]).await,
            &["contact", "access denied", "not allowed"],
        );
        assert_rejects_any_icase(
            rpc_value(&db, &manager, "create_dm", &[&client]).await,
            &["contact", "access denied", "not allowed"],
        );
        assert!(
            !ids_of(&rpc_rows(&db, &unrelated_client, "chat_rooms_list", &[]).await?)
                .contains(&stale_room)
        );
        assert_eq!(
            db.actor(
                &unrelated_client,
                &format!(
                    "select count(*) from public.chat_rooms where id={}",
                    q(&stale_room)
                )
            )
            .await?,
            "0"
        );
        assert_rejects_any_icase(
            rpc_rows(&db, &unrelated_client, "chat_messages", &[&stale_room]).await,
            &["access denied"],
        );
        assert_rejects_any_icase(
            rpc_value(
                &db,
                &unrelated_client,
                "send_message",
                &[&stale_room, "Forged contact", &random_uuid()],
            )
            .await,
            &["access denied"],
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_rooms where id={}",
                q(&stale_room)
            ))
            .await?,
            "1"
        );

        // A retained company request can be the only organisation FK for an assignment.
        // A matching free-text customer name is never a substitute for that FK.
        let standalone_job = random_uuid();
        db.sql(&format!(
            "
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({},'Fictional Standalone Assignment','Fictional Current Organisation','online','filled',0,'EUR','per_hour',0,'Terms');
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ({},{},{},'cancelled',0,'EUR','per_hour',0,'Terms',1);
  ",
            q(&standalone_job),
            q(&standalone_job),
            q(&unrelated_lecturer),
            q(&random_uuid()),
        ))
        .await?;

        assert_rejects_any_icase(
            rpc_value(&db, &client, "create_dm", &[&unrelated_lecturer]).await,
            &["contact", "access denied", "not allowed"],
        );
        db.sql(&format!(
            "insert into private.client_course_requests(organisation_id,requested_by,client_id,payload,status,job_id)
    values ({},{},{},'{{}}','published',{})",
            q(&historical_organisation),
            q(&historical_client),
            q(&random_uuid()),
            q(&standalone_job),
        ))
        .await?;
        assert!(
            ids_of(&rpc_rows(&db, &historical_client, "chat_contacts", &[]).await?)
                .contains(&unrelated_lecturer)
        );
        assert!(
            ids_of(&rpc_rows(&db, &unrelated_lecturer, "chat_contacts", &[]).await?)
                .contains(&historical_client)
        );
        let profile_json: Value = serde_json::from_str(
            &rpc_value(&db, &historical_client, "person_profile", &[&unrelated_lecturer]).await?,
        )?;
        assert_eq!(profile_json["id"], unrelated_lecturer);

        let standalone_room =
            rpc_value(&db, &unrelated_lecturer, "create_dm", &[&historical_client]).await?;
        rpc_value(
            &db,
            &historical_client,
            "send_message",
            &[
                &standalone_room,
                "Fictional retained assignment",
                &random_uuid(),
            ],
        )
        .await?;

        // If sources disagree, neither company inherits contact from that assignment.
        db.sql(&format!(
            "insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
    values ({},{},100,100,50,50,50,'EUR')",
            q(&standalone_job),
            q(&organisation),
        ))
        .await?;
        assert_rejects_any_icase(
            rpc_value(&db, &client, "create_dm", &[&unrelated_lecturer]).await,
            &["contact", "access denied", "not allowed"],
        );
        assert_rejects_any_icase(
            rpc_value(&db, &historical_client, "person_profile", &[&unrelated_lecturer]).await,
            &["Profile access denied"],
        );
        assert_rejects_any_icase(
            rpc_rows(&db, &unrelated_lecturer, "chat_messages", &[&standalone_room]).await,
            &["access denied"],
        );

        // Removing membership revokes a previously valid relationship on the same account.
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()
    where user_id={} and organisation_id={}",
            q(&client),
            q(&organisation),
        ))
        .await?;
        assert_eq!(
            rpc_rows(&db, &client, "chat_contacts", &[]).await?,
            Vec::<Value>::new()
        );
        assert_rejects_any_icase(
            rpc_rows(&db, &lecturer, "chat_messages", &[&current_room]).await,
            &["access denied"],
        );

        println!(
            "PASS company/lecturer profile, directory, contact and existing-DM boundaries"
        );
        Ok(())
    })
    .await
    .expect("db_company_lecturer_access failed");
}
