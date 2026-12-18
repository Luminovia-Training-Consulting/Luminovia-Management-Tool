//! Ported from `scripts/assignment-calendar-metadata-api-check.mjs` and
//! `scripts/testing/calendar-metadata-fixture.mjs`.
//! Native Auth/REST calendar metadata has no manager-wide or retained-role bypass.

use crate::qa::api::{ApiFixture, checked, with_api_fixture};
use crate::qa::contracts::ContractValidator;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone)]
struct CalendarMetadataIds {
    organisation: String,
    template: String,
    run: String,
    linked: String,
    manual: String,
    foreign: String,
    required_topic: String,
    template_topic: String,
}

async fn seed_calendar_metadata(
    fixture: &ApiFixture,
    teacher: &str,
    peer: &str,
) -> Result<CalendarMetadataIds, QaError> {
    let ids = CalendarMetadataIds {
        organisation: random_uuid(),
        template: random_uuid(),
        run: random_uuid(),
        linked: random_uuid(),
        manual: random_uuid(),
        foreign: random_uuid(),
        required_topic: random_uuid(),
        template_topic: random_uuid(),
    };
    let key1 = random_uuid();
    let key2 = random_uuid();
    let key3 = random_uuid();

    fixture
        .sql(&format!(
            "insert into public.organisations(id, name)\n\
               values ('{}', 'Fictional calendar company');\n\
 insert into public.course_templates(id,title) values('{}','Fictional course template');\n\
 insert into public.course_runs(id,template_id,organisation_id) values('{}','{}','{}');\n\
 insert into public.topics(id,label_de,label_en,kind) values('{}','Kalendertechnik','Calendar technology','topic'),('{}','Kurswerkzeug','Course tool','tool');\n\
 insert into public.course_template_topics(template_id,topic_id) values('{}','{}'),('{}','{}');\n\
 insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,course_run_id)\n\
 values('{}','Own linked assignment','Original customer','online','filled',10,10,'EUR','fixed_total','PRIVATE TERMS','{}'),\n\
 ('{}','Own manual assignment','Fictional manual customer','online','filled',20,20,'EUR','fixed_total','PRIVATE TERMS',null),\n\
 ('{}','Foreign assignment','Hidden foreign customer','online','filled',30,30,'EUR','fixed_total','PRIVATE TERMS','{}');\n\
 insert into public.job_requirements(job_id,topic_id) values('{}','{}');\n\
 insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n\
 values('{}','{}','{}',10,10,'EUR','fixed_total','PRIVATE TERMS',1),('{}','{}','{}',20,20,'EUR','fixed_total','PRIVATE TERMS',1),('{}','{}','{}',30,30,'EUR','fixed_total','PRIVATE TERMS',1);\n\
 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n\
 select claim.id,claim.lecturer_id,slot.starts_at,slot.starts_at+interval '1 hour'\n\
 from public.job_claims claim join (values\n\
   ('{}'::uuid,now()+interval '3 days'),\n\
   ('{}'::uuid,now()+interval '4 days'),\n\
   ('{}'::uuid,now()+interval '20 days')\n\
 ) slot(job_id,starts_at) on slot.job_id=claim.job_id;",
            ids.organisation,
            ids.template,
            ids.run,
            ids.template,
            ids.organisation,
            ids.required_topic,
            ids.template_topic,
            ids.template,
            ids.required_topic,
            ids.template,
            ids.template_topic,
            ids.linked,
            ids.run,
            ids.manual,
            ids.foreign,
            ids.run,
            ids.linked,
            ids.required_topic,
            ids.linked,
            teacher,
            key1,
            ids.manual,
            teacher,
            key2,
            ids.foreign,
            peer,
            key3,
            ids.linked,
            ids.manual,
            ids.foreign,
        ))
        .await?;

    Ok(ids)
}

async fn cleanup_calendar_metadata(
    fixture: &ApiFixture,
    ids: &CalendarMetadataIds,
) -> Result<(), QaError> {
    fixture
        .sql(&format!(
            "delete\n         from public.assignment_sessions\n         where claim_id in (\n             select id\n             from public.job_claims\n             where job_id in ('{}', '{}', '{}')\n         );\n        delete\n         from public.job_claims\n         where job_id in ('{}', '{}', '{}');\n        delete\n        from public.job_requirements\n        where job_id = '{}';\n        delete\n        from public.jobs\n        where id in ('{}', '{}', '{}');\n        delete\n        from public.course_runs\n        where id = '{}';\n        delete\n        from public.course_template_topics\n        where template_id = '{}';\n        delete\n        from public.course_templates\n        where id = '{}';\n        delete\n        from public.organisations\n        where id = '{}';\n        delete\n        from public.topics\n        where id in ('{}', '{}');",
            ids.linked,
            ids.manual,
            ids.foreign,
            ids.linked,
            ids.manual,
            ids.foreign,
            ids.linked,
            ids.linked,
            ids.manual,
            ids.foreign,
            ids.run,
            ids.template,
            ids.template,
            ids.organisation,
            ids.required_topic,
            ids.template_topic,
        ))
        .await?;
    Ok(())
}

#[tokio::test]
async fn api_assignment_calendar_metadata() {
    if !require_portal_test_mode("api_assignment_calendar_metadata") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture
            .actor("calendar-metadata-teacher", "lecturer")
            .await?;
        let peer = fixture.actor("calendar-metadata-peer", "lecturer").await?;
        let admin = fixture.actor("calendar-metadata-admin", "admin").await?;

        let f = seed_calendar_metadata(&fixture, &teacher.id, &peer.id).await?;
        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_ids = f.clone();
            fixture.defer(async move { cleanup_calendar_metadata(&cleanup_fixture, &cleanup_ids).await });
        }

        let args = json!({ "p_job_ids": [&f.linked, &f.manual, &f.foreign] });
        let rows = checked(
            teacher
                .client
                .rpc("assignment_calendar_metadata", args.clone())
                .await?,
            "Read own calendar metadata",
        )?;

        ContractValidator::portal().validate_rpc_response(
            "assignment_calendar_metadata",
            200,
            &rows,
        )?;

        let row_arr = rows
            .as_array()
            .expect("assignment_calendar_metadata must return a JSON array");
        let got_ids: BTreeSet<&str> = row_arr
            .iter()
            .map(|x| x["id"].as_str().expect("row id"))
            .collect();
        let expected_ids: BTreeSet<&str> = [f.linked.as_str(), f.manual.as_str()].into_iter().collect();
        assert_eq!(got_ids, expected_ids);

        let linked_row = row_arr
            .iter()
            .find(|x| x["id"].as_str() == Some(f.linked.as_str()))
            .expect("linked row present");
        let manual_row = row_arr
            .iter()
            .find(|x| x["id"].as_str() == Some(f.manual.as_str()))
            .expect("manual row present");

        assert_eq!(linked_row["topics"].as_array().map(Vec::len), Some(2));
        assert_eq!(linked_row["course_run_id"], json!(f.run));
        assert_eq!(manual_row["course_run_id"], Value::Null);

        let mut keys: Vec<&str> = row_arr[0]
            .as_object()
            .expect("row object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "course_run_id",
                "id",
                "organisation_id",
                "organisation_name",
                "title",
                "topics",
            ]
        );

        let restricted = checked(
            peer.client
                .rpc("assignment_calendar_metadata", args.clone())
                .await?,
            "Read own upcoming assignment with restricted course details",
        )?;
        let restricted_summary: Vec<Value> = restricted
            .as_array()
            .expect("restricted array")
            .iter()
            .map(|row| json!({ "id": row["id"], "course_run_id": row["course_run_id"] }))
            .collect();
        assert_eq!(
            restricted_summary,
            vec![json!({ "id": f.foreign, "course_run_id": Value::Null })]
        );

        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("assignment_calendar_metadata", args.clone())
                    .await?,
                "No administrator assignment bypass",
            )?,
            json!([])
        );

        checked(
            fixture
                .service
                .from("job_claims")
                .update(json!({ "status": "cancelled" }))
                .eq("lecturer_id", &teacher.id)
                .execute()
                .await?,
            "Cancel own fixture assignments",
        )?;

        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("assignment_calendar_metadata", args.clone())
                    .await?,
                "Current confirmed allocations only",
            )?,
            json!([])
        );

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &peer.id)
                .execute()
                .await?,
            "Revoke peer role",
        )?;

        assert_eq!(
            peer.client
                .rpc("assignment_calendar_metadata", args)
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS native Auth/REST own calendar descriptions, cancelled claims, current-role denial and manager privacy"
        );
        Ok(())
    })
    .await
    .expect("api_assignment_calendar_metadata failed");
}
