//! Ported from `scripts/job-sort-db-tests.mjs`.
//! Real PostgreSQL role-scoped customer/topic ordering and stable keyset cursors.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_job_sort() {
    if !crate::qa::require_portal_test_mode("db_job_sort") {
        return;
    }

    with_default_test_database("job_text_sort", |db| async move {
        let lecturer = random_uuid();
        let manager = random_uuid();
        let outsider = random_uuid();
        let x = random_uuid();
        let y = random_uuid();
        let org = random_uuid();
        let jobs: Vec<String> = (0..5).map(|_| random_uuid()).collect();
        let jobs_in = jobs.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values({lecturer_q},'teacher@example.invalid'),({manager_q},'manager@example.invalid'),({outsider_q},'client@example.invalid');\n\
             insert into public.user_roles(user_id,role) values({lecturer_q},'lecturer'),({manager_q},'management'),({outsider_q},'client');\n\
             insert into public.topics(id,label_de,label_en,kind) values({x_q},'Alpha','Zulu','topic'),({y_q},'Zulu','Alpha','topic');\n\
             insert into public.lecturer_topics(user_id,topic_id) values({lecturer_q},{x_q});\n\
             insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values\n\
             ({j0},'Test A','Fictional Zebra','online','published',10,'EUR','fixed_total',10,'Fictional terms'),\n\
             ({j1},'Test B','Fictional Alpha','online','published',10,'EUR','fixed_total',10,'Fictional terms'),\n\
             ({j2},'Test C','Fictional Alpha','online','published',10,'EUR','fixed_total',10,'Fictional terms'),\n\
             ({j3},'Test D','Fictional Other','online','draft',10,'EUR','fixed_total',10,'Fictional terms'),\n\
             ({j4},'Test E','Fictional Zero','online','published',10,'EUR','fixed_total',10,'Fictional terms');\n\
             insert into public.job_sessions(job_id,starts_at,ends_at)\n\
             select id,now()+interval '5 days',now()+interval '5 days 1 hour'\n\
             from public.jobs where id in ({jobs_in});\n\
             insert into public.job_requirements(job_id,topic_id) values({j0},{x_q}),({j0},{y_q}),({j1},{y_q}),({j2},{y_q});\n\
             insert into public.organisations(id,name) values({org_q},'Fictional policy organisation');\n\
             insert into private.compensation_policy(singleton,version,regular_percent,senior_percent,updated_by) values(true,1,10,90,{manager_q});\n\
             update public.jobs set amount=0,total_amount=0 where id={j1};\n\
             insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version)\n\
             values({j1},{org_q},777,777,0,0,0,'EUR','role_split',10,90,1);",
            lecturer_q = q(&lecturer),
            manager_q = q(&manager),
            outsider_q = q(&outsider),
            x_q = q(&x),
            y_q = q(&y),
            org_q = q(&org),
            j0 = q(&jobs[0]),
            j1 = q(&jobs[1]),
            j2 = q(&jobs[2]),
            j3 = q(&jobs[3]),
            j4 = q(&jobs[4]),
            jobs_in = jobs_in,
        ))
        .await?;

        let page = {
            let db = db.clone();
            move |who: &str, sort: &str, cursor: Option<Value>, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let sort = sort.to_owned();
                let aal = aal.to_owned();
                async move {
                    let filter_json = json!({ "sort": sort }).to_string();
                    let cursor_sql = match cursor {
                        Some(c) => format!("{}::jsonb", q(&c.to_string())),
                        None => "null".to_owned(),
                    };
                    let raw = db
                        .actor_with_aal(
                            &who,
                            &aal,
                            &format!(
                                "select public.job_discovery({}::jsonb,{cursor_sql},2)",
                                q(&filter_json)
                            ),
                        )
                        .await?;
                    let parsed: Value = serde_json::from_str(&raw)?;
                    Ok::<Value, QaError>(parsed)
                }
            }
        };

        let all = |sort: &str, who: &str| {
            let sort = sort.to_owned();
            let who = who.to_owned();
            let page = page.clone();
            async move {
                let mut cursor: Option<Value> = None;
                let mut items: Vec<Value> = Vec::new();
                loop {
                    let p = page(&who, &sort, cursor, "aal1").await?;
                    let batch = p["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("job_discovery missing items array"))?;
                    items.extend(batch.iter().cloned());
                    cursor = match p.get("next_cursor") {
                        Some(v) if !v.is_null() => Some(v.clone()),
                        _ => None,
                    };
                    if cursor.is_none() {
                        break;
                    }
                }
                Ok::<Vec<Value>, QaError>(items)
            }
        };

        let concealed = all("customer_asc", &lecturer).await?;
        let concealed_names: Vec<&str> = concealed
            .iter()
            .map(|row| row["customer_name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(concealed_names, vec!["", "", "", ""]);
        let mut expected_concealed_ids = vec![
            jobs[0].clone(),
            jobs[1].clone(),
            jobs[2].clone(),
            jobs[4].clone(),
        ];
        expected_concealed_ids.sort();
        let concealed_ids: Vec<String> = concealed
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(concealed_ids, expected_concealed_ids);

        let mut rows = all("customer_asc", &manager).await?;
        let manager_names: Vec<&str> = rows
            .iter()
            .map(|v| v["customer_name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            manager_names,
            vec![
                "Fictional Alpha",
                "Fictional Alpha",
                "Fictional Zebra",
                "Fictional Zero",
            ]
        );
        let mut expected_alpha_ids = vec![jobs[1].clone(), jobs[2].clone()];
        expected_alpha_ids.sort();
        let actual_alpha_ids: Vec<String> = rows[..2]
            .iter()
            .map(|v| v["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(actual_alpha_ids, expected_alpha_ids);

        rows = all("topic_de_asc", &lecturer).await?;
        let mut expected_de = vec![jobs[4].clone(), jobs[0].clone()];
        expected_de.extend(expected_alpha_ids.clone());
        let actual_de: Vec<String> = rows
            .iter()
            .map(|v| v["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(actual_de, expected_de);

        rows = all("topic_en_asc", &lecturer).await?;
        let mut en_tail = vec![jobs[0].clone(), jobs[1].clone(), jobs[2].clone()];
        en_tail.sort();
        let mut expected_en = vec![jobs[4].clone()];
        expected_en.extend(en_tail);
        let actual_en: Vec<String> = rows
            .iter()
            .map(|v| v["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(actual_en, expected_en);
        assert_eq!(actual_en.iter().collect::<HashSet<_>>().len(), 4);

        for sort in ["customer_asc", "topic_de_asc", "topic_en_asc"] {
            let filters_json = json!({ "sort": sort }).to_string();
            let view = db
                .actor_json(
                    &lecturer,
                    &format!(
                        "select public.save_job_view({},{},{}::jsonb,0)",
                        q(&random_uuid()),
                        q(&format!("Fictional {sort}")),
                        q(&filters_json),
                    ),
                )
                .await?;
            assert_eq!(view["filters"]["sort"], sort);
        }

        let err = db
            .actor(&outsider, "select private.job_discovery_candidates('{}'::jsonb)")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let cursor = page(&lecturer, "topic_de_asc", None, "aal1").await?["next_cursor"].clone();
        let err = page(&lecturer, "customer_asc", Some(cursor), "aal1")
            .await
            .expect_err("expected Invalid discovery cursor");
        assert!(err.matches("Invalid discovery cursor"), "{err}");

        let err = page(&outsider, "customer_asc", None, "aal1")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let management = page(&manager, "customer_asc", None, "aal2").await?;
        let management_items = management["items"]
            .as_array()
            .expect("management items array");
        let protected_item = management_items
            .iter()
            .find(|item| item["id"] == jobs[1])
            .expect("protectedItem present");
        assert!(protected_item["amount"].is_null());
        assert!(protected_item["total_amount"].is_null());
        assert_eq!(management["next_cursor"]["number"], "0");
        assert!(management_items.iter().all(|item| {
            item.get("gross_amount").is_none() && item.get("platform_percent").is_none()
        }));

        assert!(
            !page(&lecturer, "customer_asc", None, "aal1").await?["items"]
                .as_array()
                .expect("lecturer items array")
                .iter()
                .any(|item| item["id"] == jobs[3])
        );

        println!(
            "PASS role-scoped customer/topic ordering, multilingual labels, ties, keyset and cursor isolation"
        );
        Ok(())
    })
    .await
    .expect("db_job_sort failed");
}
