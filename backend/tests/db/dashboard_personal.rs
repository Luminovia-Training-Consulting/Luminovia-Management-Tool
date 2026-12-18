//! Ported from `scripts/dashboard-personal-db-tests.mjs`.
//! Real PostgreSQL tests for private dashboard layout and own teaching readiness.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone)]
struct AssignmentFixture {
    job: String,
    claim: String,
    session: String,
}

#[tokio::test]
async fn db_dashboard_personal() {
    if !qa::require_portal_test_mode("db_dashboard_personal") {
        return;
    }

    with_default_test_database("dashboard_personal", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let widgets = vec![
            "teaching_day",
            "activity",
            "contracts",
            "files",
            "followups",
        ];

        let rpc = |who: &str, name: &str, args: Vec<String>| {
            let db = db.clone();
            let who = who.to_owned();
            let name = name.to_owned();
            let stmt = format!("select public.{name}({})", args.join(","));
            async move {
                let result = db.actor_json(&who, &stmt).await?;
                if name == "dashboard_preferences" || name == "save_dashboard_preferences" {
                    assert_lms_response(&name, &result)?;
                }
                Ok::<Value, QaError>(result)
            }
        };

        let mut checks: usize = 0;

        let user_values = [&teacher, &peer, &admin]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)\n               values {user_values};\n    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin');",
            q(&teacher),
            q(&peer),
            q(&admin),
        ))
        .await?;

        // Check 1: Private defaults and grants deny direct access and anonymous execution
        assert_eq!(
            rpc(&teacher, "dashboard_preferences", vec![]).await?,
            json!({
                "widget_order": widgets,
                "hidden_widgets": [],
                "version": 0,
            })
        );
        let err = db
            .actor(&teacher, "select * from private.dashboard_preferences")
            .await
            .expect_err("direct table read should fail");
        assert!(err.matches("permission denied"), "{err}");
        let err = db
            .actor_with_aal(&admin, "aal1", "select * from private.teaching_preparation")
            .await
            .expect_err("admin direct table read should fail");
        assert!(err.matches("permission denied"), "{err}");
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.dashboard_preferences()','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.teaching_day()','execute')")
                .await?,
            "f"
        );
        checks += 1;
        println!("PASS Private defaults and grants deny direct access and anonymous execution");

        // Check 2: Saved order survives another call while peer and administrator remain private
        let reversed_widgets: Vec<&str> = widgets.iter().copied().rev().collect();
        let payload = json!({
            "widget_order": reversed_widgets,
            "hidden_widgets": ["contracts"],
        });
        let payload_str = payload.to_string();
        assert_eq!(
            rpc(
                &teacher,
                "save_dashboard_preferences",
                vec![q(&payload_str), "0".to_owned()],
            )
            .await?["version"],
            1
        );
        assert_eq!(
            rpc(&teacher, "dashboard_preferences", vec![]).await?,
            json!({
                "widget_order": reversed_widgets,
                "hidden_widgets": ["contracts"],
                "version": 1,
            })
        );
        assert_eq!(
            rpc(&peer, "dashboard_preferences", vec![]).await?["hidden_widgets"],
            json!([])
        );
        assert_eq!(
            rpc(&admin, "dashboard_preferences", vec![]).await?["widget_order"],
            json!(widgets)
        );
        checks += 1;
        println!(
            "PASS Saved order survives another call while peer and administrator remain private"
        );

        // Check 3: Malformed sets and forged actor properties never mutate the saved layout
        for bad in [
            json!({
                "widget_order": reversed_widgets,
                "hidden_widgets": ["contracts"],
                "user_id": peer,
            }),
            json!({
                "widget_order": ["files", "files", "files", "files", "files"],
                "hidden_widgets": ["contracts"],
            }),
            json!({
                "widget_order": reversed_widgets,
                "hidden_widgets": ["unknown"],
            }),
            json!({
                "widget_order": reversed_widgets,
                "hidden_widgets": ["files", "files"],
            }),
            json!({
                "widget_order": reversed_widgets,
                "hidden_widgets": [42],
            }),
        ] {
            let err = rpc(
                &teacher,
                "save_dashboard_preferences",
                vec![q(&bad.to_string()), "1".to_owned()],
            )
            .await
            .expect_err("malformed preferences must fail 22023");
            assert!(err.matches("22023"), "{err}");
        }
        assert_eq!(
            rpc(&teacher, "dashboard_preferences", vec![]).await?["version"],
            1
        );
        checks += 1;
        println!("PASS Malformed sets and forged actor properties never mutate the saved layout");

        // Check 4: Actual concurrent writes produce exactly one CAS winner
        let payload_no_hidden = json!({
            "widget_order": reversed_widgets,
            "hidden_widgets": [],
        });
        let (w1, w2) = tokio::join!(
            rpc(
                &teacher,
                "save_dashboard_preferences",
                vec![q(&payload_str), "1".to_owned()],
            ),
            rpc(
                &teacher,
                "save_dashboard_preferences",
                vec![q(&payload_no_hidden.to_string()), "1".to_owned()],
            ),
        );
        let results = [w1, w2];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        let losing = results
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("one concurrent write must lose");
        assert!(losing.matches("PT409"), "{losing}");
        assert_eq!(
            rpc(&teacher, "dashboard_preferences", vec![]).await?["version"],
            2
        );
        checks += 1;
        println!("PASS Actual concurrent writes produce exactly one CAS winner");

        let day = "((now() at time zone 'Europe/Berlin')::date::timestamp at time zone 'Europe/Berlin')";

        let assignment = |who: &str,
                          title: &str,
                          starts: &str,
                          ends: &str,
                          released: bool,
                          cancelled: bool,
                          course_run: Option<&str>| {
            let db = db.clone();
            let job = random_uuid();
            let claim = random_uuid();
            let session = random_uuid();
            let course_run_sql = match course_run {
                Some(cr) => q(cr),
                None => "null".to_owned(),
            };
            let claim_status = if cancelled { "cancelled" } else { "confirmed" };
            let released_sql = if released { "now()" } else { "null" };
            let stmt = format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,location,amount,currency,rate_unit,total_amount,terms,course_run_id) values({},{},'Fictional teaching client','online','filled','https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms',{course_run_sql});\n      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version) values({},{},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);\n      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at) values({},{},{},{starts},{ends},{released_sql});",
                q(&job),
                q(title),
                q(&claim),
                q(&job),
                q(who),
                q(&random_uuid()),
                q(claim_status),
                q(&session),
                q(&claim),
                q(who),
            );
            async move {
                db.sql(&stmt).await?;
                Ok::<AssignmentFixture, QaError>(AssignmentFixture { job, claim, session })
            }
        };

        let current = assignment(
            &teacher,
            "Own current course",
            &format!("{day}+interval '9 hours'"),
            &format!("{day}+interval '10 hours'"),
            false,
            false,
            None,
        )
        .await?;
        let crossing = assignment(
            &teacher,
            "Own midnight course",
            &format!("{day}+interval '23 hours 30 minutes'"),
            &format!("{day}+interval '24 hours 30 minutes'"),
            false,
            false,
            None,
        )
        .await?;
        assignment(
            &teacher,
            "Ends exactly at day start",
            &format!("{day}-interval '2 hours'"),
            day,
            false,
            false,
            None,
        )
        .await?;
        assignment(
            &teacher,
            "Starts exactly next day",
            &format!("{day}+interval '25 hours'"),
            &format!("{day}+interval '26 hours'"),
            false,
            false,
            None,
        )
        .await?;
        let released = assignment(
            &teacher,
            "Released course",
            &format!("{day}+interval '11 hours'"),
            &format!("{day}+interval '12 hours'"),
            true,
            false,
            None,
        )
        .await?;
        let cancelled = assignment(
            &teacher,
            "Cancelled course",
            &format!("{day}+interval '13 hours'"),
            &format!("{day}+interval '14 hours'"),
            false,
            true,
            None,
        )
        .await?;
        assignment(
            &peer,
            "Foreign private course",
            &format!("{day}+interval '9 hours'"),
            &format!("{day}+interval '10 hours'"),
            false,
            false,
            None,
        )
        .await?;

        db.sql(&format!(
            "insert into public.documents(owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values\n    ({t},{t},'job_after','material',{job},'Permitted handout.pdf','application/pdf',1,'clean',{k1}),\n    ({t},{t},'job_after','material',{job},'Quarantined handout.pdf','application/pdf',1,'quarantined',{k2});",
            t = q(&teacher),
            job = q(&current.job),
            k1 = q(&random_uuid()),
            k2 = q(&random_uuid()),
        ))
        .await?;

        // Check 5: Teaching day returns only own committed active sessions and permitted clean files
        let today = rpc(&teacher, "teaching_day", vec![]).await?;
        assert_eq!(today["time_zone"], "Europe/Berlin");
        assert_eq!(
            today["day"],
            db.sql("select (now() at time zone 'Europe/Berlin')::date")
                .await?
        );
        let session_ids: Vec<&str> = today["sessions"]
            .as_array()
            .expect("sessions array")
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert_eq!(session_ids, vec![current.session.as_str(), crossing.session.as_str()]);
        let doc_names: Vec<&str> = today["sessions"][0]["documents"]
            .as_array()
            .expect("documents array")
            .iter()
            .filter_map(|d| d["name"].as_str())
            .collect();
        assert_eq!(doc_names, vec!["Permitted handout.pdf"]);
        let today_serialized = today.to_string();
        assert!(!today_serialized.contains("amount"));
        assert!(!today_serialized.contains("contacts"));
        assert_eq!(
            rpc(&admin, "teaching_day", vec![]).await?["sessions"]
                .as_array()
                .expect("admin sessions array")
                .len(),
            0
        );
        checks += 1;
        println!(
            "PASS Teaching day returns only own committed active sessions and permitted clean files"
        );

        // Check 6: Personal checklist persists without granting a peer or admin assignment access
        assert_eq!(
            rpc(
                &teacher,
                "save_teaching_preparation",
                vec![
                    q(&current.claim),
                    q("materials_ready"),
                    "true".to_owned(),
                    "0".to_owned(),
                ],
            )
            .await?["materials_ready"],
            true
        );
        let item = &rpc(&teacher, "teaching_day", vec![]).await?["sessions"][0];
        assert_eq!(item["preparation"]["version"], 1);
        assert_eq!(item["preparation"]["materials_ready"], true);
        for who in [&peer, &admin] {
            let err = rpc(
                who,
                "save_teaching_preparation",
                vec![
                    q(&current.claim),
                    q("materials_ready"),
                    "false".to_owned(),
                    "1".to_owned(),
                ],
            )
            .await
            .expect_err("peer/admin save_teaching_preparation should fail");
            assert!(err.matches("42501"), "{err}");
        }
        let err = rpc(
            &teacher,
            "save_teaching_preparation",
            vec![
                q(&current.claim),
                q("materials_ready"),
                "false".to_owned(),
                "0".to_owned(),
            ],
        )
        .await
        .expect_err("stale preparation version should fail 40001");
        assert!(err.matches("40001"), "{err}");
        let err = rpc(
            &teacher,
            "save_teaching_preparation",
            vec![
                q(&current.claim),
                q("arbitrary"),
                "true".to_owned(),
                "1".to_owned(),
            ],
        )
        .await
        .expect_err("arbitrary checklist key should fail 22023");
        assert!(err.matches("22023"), "{err}");
        checks += 1;
        println!(
            "PASS Personal checklist persists without granting a peer or admin assignment access"
        );

        // Check 7: Released history and cancelled claims cannot receive new preparation acknowledgements
        for fixture in [&released, &cancelled] {
            let err = rpc(
                &teacher,
                "save_teaching_preparation",
                vec![
                    q(&fixture.claim),
                    q("materials_ready"),
                    "true".to_owned(),
                    "0".to_owned(),
                ],
            )
            .await
            .expect_err("released/cancelled claim preparation should fail");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.teaching_preparation where claim_id={}",
                    q(&fixture.claim)
                ))
                .await?,
                "0"
            );
        }
        checks += 1;
        println!(
            "PASS Released history and cancelled claims cannot receive new preparation acknowledgements"
        );

        // Check 8: Shared teaching-day slots retain stable bounded previews and exact current file totals
        let organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let next_session = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({org},'Fictional teaching company');\n                insert into public.course_templates(id,title) values ({tpl},'Fictional teaching template');\n                insert into public.course_runs(id,template_id,organisation_id)\n                  values ({run},{tpl},{org});\n                insert into private.course_preparation_items(run_id,label,done)\n                  values ({run},'First check',true),({run},'Second check',false);",
            org = q(&organisation),
            tpl = q(&template),
            run = q(&run),
        ))
        .await?;
        rpc(
            &admin,
            "set_company_premium",
            vec![
                q(&organisation),
                "true".to_owned(),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        let block = assignment(
            &teacher,
            "Own split teaching block",
            &format!("{day}+interval '15 hours'"),
            &format!("{day}+interval '16 hours'"),
            false,
            false,
            Some(&run),
        )
        .await?;
        let job_docs: Vec<String> = (0..23).map(|_| random_uuid()).collect();
        let course_docs: Vec<String> = (0..13).map(|_| random_uuid()).collect();
        let versions: Vec<String> = (0..course_docs.len()).map(|_| random_uuid()).collect();
        let job_docs_arr = job_docs.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
        let course_docs_arr = course_docs
            .iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");
        let versions_arr = versions.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");

        db.sql(&format!(
            "insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)\n                values ({ns},{cl},{tc},{day}+interval '16 hours',{day}+interval '17 hours');\n              insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id,created_at)\n                select item.id,{tc},{tc},'job_after','material',{job},\n                  'Job material '||item.rank,'application/pdf',1,\n                  case when item.rank=1 then 'quarantined' else 'clean' end,gen_random_uuid(),{day}+item.rank*interval '1 second'\n                from unnest(array[{job_docs_arr}]::uuid[]) with ordinality item(id,rank);\n              insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n                select item.id,{adm},{adm},'personal','material',\n                  'Course material '||item.rank,'application/pdf',1,'clean',gen_random_uuid()\n                from unnest(array[{course_docs_arr}]::uuid[]) with ordinality item(id,rank);\n              insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n                select item.id,item.document_id,{adm},gen_random_uuid(),1,'tests/'||item.id,\n                  'Course material '||item.rank,'application/pdf',1,'clean',repeat('a',64)\n                from unnest(array[{versions_arr}]::uuid[], array[{course_docs_arr}]::uuid[])\n                  with ordinality item(id,document_id,rank);\n              insert into private.course_resources(run_id,version_id,audience,category,created_by,created_at,removed_at)\n                select {run},item.id,'all','material',{adm},{day}+item.rank*interval '1 second',\n                  case when item.rank=1 then {day} end\n                from unnest(array[{versions_arr}]::uuid[]) with ordinality item(id,rank);",
            ns = q(&next_session),
            cl = q(&block.claim),
            tc = q(&teacher),
            job = q(&block.job),
            adm = q(&admin),
            run = q(&run),
        ))
        .await?;

        let block_slots = || async {
            let td = rpc(&teacher, "teaching_day", vec![]).await?;
            let filtered: Vec<Value> = td["sessions"]
                .as_array()
                .expect("sessions array")
                .iter()
                .filter(|s| s["job_id"].as_str() == Some(block.job.as_str()))
                .cloned()
                .collect();
            Ok::<Vec<Value>, QaError>(filtered)
        };

        let slots = block_slots().await?;
        let slot_ids: Vec<&str> = slots.iter().filter_map(|s| s["id"].as_str()).collect();
        assert_eq!(slot_ids, vec![block.session.as_str(), next_session.as_str()]);
        for slot in &slots {
            assert_eq!(slot["document_count"], 22);
            let doc_ids: Vec<&str> = slot["documents"]
                .as_array()
                .expect("slot documents")
                .iter()
                .filter_map(|d| d["id"].as_str())
                .collect();
            let expected_docs: Vec<&str> = job_docs[1..21].iter().map(String::as_str).collect();
            assert_eq!(doc_ids, expected_docs);
            assert_eq!(slot["course_resource_count"], 12);
            let res_ids: Vec<&str> = slot["course_resources"]
                .as_array()
                .expect("slot course_resources")
                .iter()
                .filter_map(|r| r["version_id"].as_str())
                .collect();
            let expected_vers: Vec<&str> = versions[1..11].iter().map(String::as_str).collect();
            assert_eq!(res_ids, expected_vers);
            assert_eq!(slot["shared_preparation"], json!({ "done": 1, "total": 2 }));
        }

        db.sql(&format!(
            "update public.documents set deleted_at=now() where id in ({},{})",
            q(&job_docs[1]),
            q(&course_docs[1]),
        ))
        .await?;
        for slot in block_slots().await? {
            assert_eq!(slot["document_count"], 21);
            let doc_ids: Vec<&str> = slot["documents"]
                .as_array()
                .expect("slot documents")
                .iter()
                .filter_map(|d| d["id"].as_str())
                .collect();
            let expected_docs: Vec<&str> = job_docs[2..22].iter().map(String::as_str).collect();
            assert_eq!(doc_ids, expected_docs);
            assert_eq!(slot["course_resource_count"], 11);
            let res_ids: Vec<&str> = slot["course_resources"]
                .as_array()
                .expect("slot course_resources")
                .iter()
                .filter_map(|r| r["version_id"].as_str())
                .collect();
            let expected_vers: Vec<&str> = versions[2..12].iter().map(String::as_str).collect();
            assert_eq!(res_ids, expected_vers);
        }
        checks += 1;
        println!(
            "PASS Shared teaching-day slots retain stable bounded previews and exact current file totals"
        );

        // Check 9: Profile time zone controls day boundaries without exposing private calendar events
        db.sql(&format!(
            "update public.profiles set time_zone='Australia/Brisbane' where id={}",
            q(&teacher)
        ))
        .await?;
        let today = rpc(&teacher, "teaching_day", vec![]).await?;
        assert_eq!(today["time_zone"], "Australia/Brisbane");
        assert_eq!(
            today["day"],
            db.sql("select (now() at time zone 'Australia/Brisbane')::date")
                .await?
        );
        assert!(!today.to_string().contains("personal_events"));
        checks += 1;
        println!(
            "PASS Profile time zone controls day boundaries without exposing private calendar events"
        );

        // Check 10: Inactive current identity cannot read or mutate personal dashboard or preparation
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&teacher)
        ))
        .await?;
        for call in [
            rpc(&teacher, "dashboard_preferences", vec![]).await,
            rpc(&teacher, "teaching_day", vec![]).await,
            rpc(
                &teacher,
                "save_teaching_preparation",
                vec![
                    q(&current.claim),
                    q("materials_ready"),
                    "false".to_owned(),
                    "1".to_owned(),
                ],
            )
            .await,
        ] {
            let err = call.expect_err("inactive identity must fail");
            assert!(err.matches("42501"), "{err}");
        }
        checks += 1;
        println!("PASS Inactive current identity cannot read or mutate personal dashboard or preparation");

        println!("Passed {checks} personal dashboard PostgreSQL groups.");
        Ok(())
    })
    .await
    .expect("db_dashboard_personal failed");
}
