//! Ported from `scripts/teaching-day-course-db-tests.mjs`.
//! Own-day shared-course projection against complete disposable SQL history; fictional contacts/files only.

use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn check_group<F, Fut>(count: &mut usize, name: &str, f: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    f().await?;
    *count += 1;
    println!("PASS {name}");
    Ok(())
}

#[tokio::test]
async fn db_teaching_day_course() {
    if !qa::require_portal_test_mode("db_teaching_day_course") {
        return;
    }

    with_default_test_database("teaching_day_course", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let client = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let contact = random_uuid();
        let foreign_contact = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let session = random_uuid();
        let doc = random_uuid();
        let version = random_uuid();
        let later = random_uuid();

        let user_values = [&teacher, &peer, &client]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        // The fixture profile uses UTC, so seed its local day in UTC as well.
        db.sql(&format!(
            "insert into auth.users(id,email)values {user_values};\
insert into public.user_roles(user_id,role)values({teacher},'lecturer'),({peer},'lecturer'),({client},'client');\
insert into public.organisations(id,name)values({org},'Fictional teaching academy'),({other_org},'Other private academy');\
insert into public.organisation_contacts(id,organisation_id,name,email,phone,notes)values({contact},{org},'Explicit course contact','course@example.invalid','+49 40 123','Private internal note never returned'),({foreign_contact},{other_org},'Private foreign contact','secret@example.invalid','','Secret other organisation');\
insert into public.course_templates(id,title)values({template},'Fictional daily course');\
insert into public.course_runs(id,template_id,organisation_id)values({run},{template},{org});\
insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)values({job},{run},'Fictional current day','Fictional academy','online','filled',100,'EUR','fixed_total',100,'Fictional terms');\
insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)values({claim},{job},{teacher},{idk},100,'EUR','fixed_total',100,'Fictional accepted terms',1);\
insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)values({session},{claim},{teacher},(date_trunc('day',now() at time zone 'UTC')+interval '10 hours') at time zone 'UTC',(date_trunc('day',now() at time zone 'UTC')+interval '11 hours') at time zone 'UTC');\
update public.profiles set time_zone='UTC' where id={teacher};\
insert into private.course_preparation_items(run_id,label,done)values({run},'Shared completed item',true),({run},'Shared missing item',false);",
            teacher = q(&teacher),
            peer = q(&peer),
            client = q(&client),
            org = q(&org),
            other_org = q(&other_org),
            contact = q(&contact),
            foreign_contact = q(&foreign_contact),
            template = q(&template),
            run = q(&run),
            job = q(&job),
            claim = q(&claim),
            idk = q(&random_uuid()),
            session = q(&session),
        ))
        .await?;

        let day = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                let parsed = db.actor_json(&who, "select public.teaching_day()").await?;
                rpc_response("teaching_day", 200, &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let mut count: usize = 0;

        check_group(
            &mut count,
            "Current assignment exposes a real course, shared count and its default company contact",
            || async {
                let d = &day(&teacher).await?["sessions"][0];
                assert_eq!(d["course_run_id"], run);
                assert_eq!(d["course_materials_available"], true);
                assert_eq!(d["course_contact"]["name"], "Explicit course contact");
                assert_eq!(d["shared_preparation"], json!({"done": 1, "total": 2}));
                assert_eq!(d["preparation"]["contact_ready"], false);
                assert_eq!(
                    day(&peer).await?["sessions"]
                        .as_array()
                        .expect("sessions array")
                        .len(),
                    0
                );
                assert_eq!(
                    day(&client).await?["sessions"]
                        .as_array()
                        .expect("sessions array")
                        .len(),
                    0
                );
                Ok(())
            },
        )
        .await?;

        check_group(
            &mut count,
            "A selected same-organisation active contact takes precedence without notes or private fields",
            || async {
                db.sql(&format!(
                    "insert into private.course_workspace_settings(run_id,contact_id)values({},{})",
                    q(&run),
                    q(&contact)
                ))
                .await?;
                assert_eq!(
                    day(&teacher).await?["sessions"][0]["course_contact"],
                    json!({
                        "name": "Explicit course contact",
                        "email": "course@example.invalid",
                        "phone": "+49 40 123",
                    })
                );
                assert!(!serde_json::to_string(&day(&teacher).await?)?.contains("Private internal"));
                db.sql(&format!(
                    "update private.course_workspace_settings set contact_id={} where run_id={}",
                    q(&foreign_contact),
                    q(&run)
                ))
                .await?;
                assert_eq!(
                    day(&teacher).await?["sessions"][0]["course_contact"]["email"],
                    "course@example.invalid"
                );
                db.sql(&format!(
                    "update private.course_workspace_settings set contact_id={} where run_id={};update public.organisation_contacts set archived_at=now() where id={}",
                    q(&contact),
                    q(&run),
                    q(&contact)
                ))
                .await?;
                assert!(day(&teacher).await?["sessions"][0]["course_contact"].is_null());
                db.sql(&format!(
                    "update public.organisation_contacts set archived_at=null where id={}",
                    q(&contact)
                ))
                .await?;
                Ok(())
            },
        )
        .await?;

        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({doc},{peer},{peer},'personal','material','Agreed old.pdf','application/pdf',10,'clean',{c1});\
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({version},{doc},{peer},{c2},1,'fictional/old.pdf','Agreed old.pdf','application/pdf',10,'clean',{h1}),({later},{doc},{peer},{c3},2,'fictional/new.pdf','Private replacement.pdf','application/pdf',10,'clean',{h2});\
update public.documents set current_version_id={later} where id={doc};",
            doc = q(&doc),
            peer = q(&peer),
            c1 = q(&random_uuid()),
            version = q(&version),
            c2 = q(&random_uuid()),
            h1 = q(&"a".repeat(64)),
            later = q(&later),
            c3 = q(&random_uuid()),
            h2 = q(&"b".repeat(64)),
        ))
        .await?;

        for _ in 0..12 {
            let id = random_uuid();
            let d = random_uuid();
            let v = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({d},{peer},{peer},'personal','material','Fictional resource.pdf','application/pdf',10,'clean',{c1});\
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({v},{d},{peer},{c2},1,{obj},'Fictional resource.pdf','application/pdf',10,'clean',{h});\
insert into private.course_resources(id,run_id,version_id,audience,category,created_by)values({id},{run},{v},'staff','material',{peer});",
                d = q(&d),
                peer = q(&peer),
                c1 = q(&random_uuid()),
                v = q(&v),
                c2 = q(&random_uuid()),
                obj = q(&format!("fictional/{v}")),
                h = q(&"c".repeat(64)),
                id = q(&id),
                run = q(&run),
            ))
            .await?;
        }

        // Ordinary shared materials are available through Standard LMS on the
        // internal installation. Premium-only resource categories remain gated.
        check_group(
            &mut count,
            "Teaching Day shows Standard materials while Premium features stay off",
            || async {
                let res = day(&teacher).await?;
                let d = &res["sessions"][0];
                assert_eq!(d["course_run_id"], run);
                let resources = d["course_resources"]
                    .as_array()
                    .expect("course_resources array");
                assert_eq!(resources.len(), 10);
                assert_eq!(d["course_resource_count"], 12);
                assert!(resources.iter().all(|resource| resource["category"] == "material"));

                db.sql("update private.platform_lms_settings set enabled=false")
                    .await?;
                let paused_res = async {
                    let p = day(&teacher).await?;
                    let paused = &p["sessions"][0];
                    assert_eq!(paused["course_run_id"], run);
                    assert_eq!(paused["course_materials_available"], false);
                    assert_eq!(
                        paused["course_resources"]
                            .as_array()
                            .expect("course_resources array")
                            .len(),
                        0
                    );
                    Ok::<(), QaError>(())
                }
                .await;
                let restore_res = db
                    .sql("update private.platform_lms_settings set enabled=true")
                    .await;
                paused_res?;
                restore_res?;

                db.sql(&format!(
                    "insert into private.company_premium_settings(organisation_id,enabled,version)
            values({},true,1) on conflict(organisation_id) do update set enabled=true,version=1",
                    q(&org)
                ))
                .await?;
                Ok(())
            },
        )
        .await?;

        check_group(
            &mut count,
            "Exact reviewed versions, removal and preview counts preserve private document RLS",
            || async {
                let shared = random_uuid();
                let hidden = random_uuid();
                db.sql(&format!(
                    "insert into private.course_resources(id,run_id,version_id,audience,category,created_by,created_at,removed_at)values({shared},{run},{version},'staff','report',{peer},now()-interval '1 day',null),({hidden},{run},{later},'client','material',{peer},now(),now());",
                    shared = q(&shared),
                    run = q(&run),
                    version = q(&version),
                    peer = q(&peer),
                    hidden = q(&hidden),
                    later = q(&later),
                ))
                .await?;

                let res = day(&teacher).await?;
                let d = &res["sessions"][0];
                let resources = d["course_resources"]
                    .as_array()
                    .expect("course_resources array");
                assert_eq!(resources.len(), 10);
                assert_eq!(d["course_resource_count"], 13);
                assert_eq!(resources[0]["id"], shared);
                assert_eq!(resources[0]["version_id"], version);
                assert_eq!(resources[0]["name"], "Agreed old.pdf");
                let serialized_resources = serde_json::to_string(&d["course_resources"])?;
                assert!(!serialized_resources.contains("object_path"));
                assert!(!serialized_resources.contains("Private replacement"));
                assert_eq!(
                    db.actor(
                        &teacher,
                        &format!("select count(*) from public.documents where id={}", q(&doc))
                    )
                    .await?,
                    "0"
                );

                db.sql(&format!(
                    "update private.course_resources set removed_at=now() where id={}",
                    q(&shared)
                ))
                .await?;
                let res2 = day(&teacher).await?;
                let d2 = &res2["sessions"][0];
                assert_eq!(d2["course_resource_count"], 12);
                assert!(
                    d2["course_resources"]
                        .as_array()
                        .expect("course_resources array")
                        .iter()
                        .all(|r| r["id"] != shared)
                );
                Ok(())
            },
        )
        .await?;

        check_group(
            &mut count,
            "Archived course hides shared context and archived organisation supplies no contact",
            || async {
                db.sql(&format!(
                    "update public.course_runs set archived_at=now() where id={}",
                    q(&run)
                ))
                .await?;
                let res = day(&teacher).await?;
                let d = &res["sessions"][0];
                assert!(d["course_run_id"].is_null());
                assert!(d["course_contact"].is_null());
                assert!(d["shared_preparation"].is_null());
                assert_eq!(
                    d["course_resources"]
                        .as_array()
                        .expect("course_resources array")
                        .len(),
                    0
                );

                db.sql(&format!(
                    "update public.course_runs set archived_at=null where id={};update public.organisations set archived_at=now() where id={}",
                    q(&run),
                    q(&org)
                ))
                .await?;
                assert!(day(&teacher).await?["sessions"][0]["course_contact"].is_null());

                db.sql(&format!(
                    "update public.organisations set archived_at=null where id={}",
                    q(&org)
                ))
                .await?;
                Ok(())
            },
        )
        .await?;

        check_group(
            &mut count,
            "Role withdrawal and transferred/cancelled intervals cannot retain shared teaching-day context",
            || async {
                db.sql(&format!(
                    "delete from public.user_roles where user_id={}",
                    q(&teacher)
                ))
                .await?;
                let err = day(&teacher)
                    .await
                    .expect_err("expected Active account required");
                assert!(err.matches("Active account required"), "{err}");

                db.sql(&format!(
                    "insert into public.user_roles(user_id,role)values({teacher},'lecturer');update public.assignment_sessions set released_at=now() where id={session};update public.job_claims set status='cancelled' where id={claim}",
                    teacher = q(&teacher),
                    session = q(&session),
                    claim = q(&claim)
                ))
                .await?;
                assert_eq!(
                    day(&teacher).await?["sessions"]
                        .as_array()
                        .expect("sessions array")
                        .len(),
                    0
                );
                Ok(())
            },
        )
        .await?;

        println!("{count} real teaching-day course projection groups passed.");
        Ok(())
    })
    .await
    .expect("db_teaching_day_course failed");
}
