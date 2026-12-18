//! Ported from `scripts/participant-origin-deletion-db-tests.mjs`.
//! Exercises participant provenance in actual scoped deletion previews and worker transactions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn str_field<'a>(val: &'a Value, field: &str) -> Result<&'a str, QaError> {
    val.get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new(format!("missing string field '{field}' in {val}")))
}

async fn actor_aal2_json(
    db: &TestDatabase,
    user_id: &str,
    name: &str,
    args: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(user_id, "aal2", &format!("select public.{name}({args})"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn service_deletion(db: &TestDatabase, name: &str, args: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;set local request.jwt.claims='{{\"role\":\"service_role\"}}';select public._deletion_{name}({args});commit;"
    ))
    .await
}

fn assert_err_contains_ci<T: std::fmt::Debug>(res: Result<T, QaError>, needle_lower: &str) {
    let err = res.expect_err(&format!("expected error matching /{needle_lower}/i"));
    assert!(
        err.message.to_ascii_lowercase().contains(needle_lower),
        "expected /{needle_lower}/i, got {err}"
    );
}

#[tokio::test]
async fn db_participant_origin_deletion() {
    if !qa::require_portal_test_mode("db_participant_origin_deletion") {
        return;
    }

    with_default_test_database("participant_origin_deletion", |db| async move {
        let admin = random_uuid();
        let member = random_uuid();
        let other = random_uuid();
        let room_a = random_uuid();
        let room_b = random_uuid();
        let message = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let run_a = random_uuid();
        let run_b = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id, email)
                   values ({}, 'fixture-admin@example.invalid'),
                          ({}, 'fixture-member@example.invalid'),
                          ({}, 'fixture-other@example.invalid');
   insert into public.user_roles(user_id,role) values ({},'admin'),({},'lecturer'),({},'lecturer');
   insert into public.organisations(id,name) values ({},'Fictional course company');
   insert into public.course_templates(id,title) values ({},'Fictional course');
   insert into public.course_runs(id,template_id,organisation_id) values
     ({},{},{}),({},{},{});
   insert into public.chat_rooms(id,kind,title,owner_id,course_run_id) values
     ({},'participant_course','Fictional A',{},{}),
     ({},'participant_course','Fictional B',{},{});
   insert into public.chat_members(room_id,user_id) values ({},{}),({},{}),({},{}),({},{});
   insert into private.participant_chat_origins(room_id,user_id,manual) values ({},{},true),({},{},true),({},{},true),({},{},true);
   insert into public.messages(id,room_id,sender_id,client_id,request_hash,body) values({},{},{},{},'fixture','Fictional text');
   insert into public.messages(room_id,sender_id,client_id,request_hash,body) values({},{},{},'fixture','Fictional other room text');
   insert into private.chat_hidden_messages(user_id,message_id) values ({},{});
   create schema storage; create table storage.objects(bucket_id text,name text,primary key(bucket_id,name));
   create trigger permanent_deletion_storage_fence before insert or update on storage.objects for each row execute function private.guard_deleted_storage_path();",
            q(&admin),
            q(&member),
            q(&other),
            q(&admin),
            q(&member),
            q(&other),
            q(&organisation),
            q(&template),
            q(&run_a),
            q(&template),
            q(&organisation),
            q(&run_b),
            q(&template),
            q(&organisation),
            q(&room_a),
            q(&admin),
            q(&run_a),
            q(&room_b),
            q(&admin),
            q(&run_b),
            q(&room_a),
            q(&admin),
            q(&room_a),
            q(&member),
            q(&room_b),
            q(&admin),
            q(&room_b),
            q(&other),
            q(&room_a),
            q(&admin),
            q(&room_a),
            q(&member),
            q(&room_b),
            q(&admin),
            q(&room_b),
            q(&other),
            q(&message),
            q(&room_b),
            q(&admin),
            q(&random_uuid()),
            q(&room_a),
            q(&admin),
            q(&random_uuid()),
            q(&other),
            q(&message),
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

        let preview = |kind: &str, id: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let args = format!("{},{}", q(kind), q(id));
            async move { actor_aal2_json(&db, &admin, "deletion_preview", &args).await }
        };
        let confirm = |plan: &Value| {
            let db = db.clone();
            let admin = admin.clone();
            let plan_id = plan["plan_id"].as_str().unwrap_or_default().to_owned();
            async move {
                let args = format!("{},{},'DELETE'", q(&plan_id), q(&random_uuid()));
                actor_aal2_json(&db, &admin, "deletion_confirm", &args).await
            }
        };
        let apply = |plan: Value| {
            let db = db.clone();
            let admin = admin.clone();
            async move {
                let plan_id = str_field(&plan, "plan_id")?;
                let operation = actor_aal2_json(
                    &db,
                    &admin,
                    "deletion_confirm",
                    &format!("{},{},'DELETE'", q(plan_id), q(&random_uuid())),
                )
                .await?;
                let operation_id = str_field(&operation, "operation_id")?;
                let permit =
                    actor_aal2_json(&db, &admin, "deletion_execution", &q(operation_id)).await?;
                let permit_id = str_field(&permit, "permit_id")?;
                let keys = format!("{},{}", q(operation_id), q(permit_id));
                service_deletion(&db, "apply", &keys).await?;
                if plan["kind"] == "account" {
                    let err = service_deletion(&db, "complete", &format!("{keys},true,true"))
                        .await
                        .expect_err("expected Auth deletion pending error");
                    assert!(err.matches("Auth deletion pending"), "{err}");
                    // SQL-only fixture emulates native Auth deletion after the separate service step.
                    let target_id = str_field(&plan, "id")?;
                    db.sql(&format!("delete from auth.users where id={}", q(target_id)))
                        .await?;
                }
                service_deletion(&db, "complete", &format!("{keys},true,true")).await?;
                Ok::<(), QaError>(())
            }
        };

        let mut checks = 0_usize;

        // Check 1: Room and account previews include matching provenance, hidden rows and the room activity marker
        {
            let a = preview("account", &member).await?;
            let r = preview("chat_room", &room_b).await?;
            assert_eq!(a["can_confirm"], json!(true));
            assert_eq!(a["counts"]["private.participant_chat_origins"], json!(1));
            assert!(
                !a["counts"]
                    .as_object()
                    .ok_or_else(|| QaError::new("expected a.counts object"))?
                    .contains_key("public.course_chat_activity")
            );
            assert_eq!(r["can_confirm"], json!(true), "{}", r["blockers"]);
            assert_eq!(r["counts"]["private.participant_chat_origins"], json!(2));
            assert_eq!(r["counts"]["private.chat_hidden_messages"], json!(1));
            assert_eq!(r["counts"]["public.course_chat_activity"], json!(1));
            let wiki = db
                .sql_json(&format!(
                    "select private.deletion_scope('wiki_page',{})",
                    q(&random_uuid()),
                ))
                .await?;
            assert!(
                wiki.as_array()
                    .ok_or_else(|| QaError::new("expected wiki scope array"))?
                    .iter()
                    .any(|entry| entry["table"] == "private.wiki_revision_attachments")
            );
            checks += 1;
            println!("PASS Room and account previews include matching provenance, hidden rows and the room activity marker");
        }

        // Check 2: A changed room activity revision invalidates the reviewed plan before confirmation
        {
            let r = preview("chat_room", &room_b).await?;
            db.sql(&format!(
                "update public.course_chat_activity set revision=gen_random_uuid() where room_id={}",
                q(&room_b),
            ))
            .await?;
            assert_err_contains_ci(confirm(&r).await, "scope changed");
            checks += 1;
            println!("PASS A changed room activity revision invalidates the reviewed plan before confirmation");
        }

        // Check 3: Changed provenance invalidates reviewed deletion before confirmation
        {
            let a = preview("account", &member).await?;
            let r = preview("chat_room", &room_b).await?;
            db.sql(&format!(
                "update private.participant_chat_origins set manual=false,unknown=true where room_id={} and user_id={}; update private.participant_chat_origins set manual=false,unknown=true where room_id={} and user_id={};",
                q(&room_a),
                q(&member),
                q(&room_b),
                q(&other),
            ))
            .await?;
            assert_err_contains_ci(confirm(&a).await, "scope changed");
            assert_err_contains_ci(confirm(&r).await, "scope changed");
            checks += 1;
            println!("PASS Changed provenance invalidates reviewed deletion before confirmation");
        }

        // Check 4: Confirmed account deletion removes only its own origins
        {
            apply(preview("account", &member).await?).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.participant_chat_origins where user_id={}",
                    q(&member),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.participant_chat_origins where room_id={}",
                    q(&room_a),
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Confirmed account deletion removes only its own origins");
        }

        // Check 5: Confirmed room deletion removes its provenance, hidden rows and activity, preserving other rooms
        {
            apply(preview("chat_room", &room_b).await?).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.participant_chat_origins where room_id={}",
                    q(&room_b),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_hidden_messages where message_id={}",
                    q(&message),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql_json("select jsonb_agg(room_id) from public.course_chat_activity")
                    .await?,
                json!([room_a])
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.participant_chat_origins where room_id={}",
                    q(&room_a),
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Confirmed room deletion removes its provenance, hidden rows and activity, preserving other rooms");
        }

        println!("{checks} participant origin deletion checks passed");
        Ok(())
    })
    .await
    .expect("db_participant_origin_deletion failed");
}
