//! Ported from `scripts/assignment-calendar-metadata-db-tests.mjs`.
//! Real PostgreSQL metadata selection, retained-role denial and reduced DTO boundaries.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, with_default_test_database};
use crate::qa::util::random_uuid;

struct CalendarMetadataFixture {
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
    db: &TestDatabase,
    teacher: &str,
    peer: &str,
) -> Result<CalendarMetadataFixture, QaError> {
    let f = CalendarMetadataFixture {
        organisation: random_uuid(),
        template: random_uuid(),
        run: random_uuid(),
        linked: random_uuid(),
        manual: random_uuid(),
        foreign: random_uuid(),
        required_topic: random_uuid(),
        template_topic: random_uuid(),
    };
    db.sql(&format!(
        "insert into public.organisations(id, name)
               values ('{organisation}', 'Fictional calendar company');
 insert into public.course_templates(id,title) values('{template}','Fictional course template');
 insert into public.course_runs(id,template_id,organisation_id) values('{run}','{template}','{organisation}');
 insert into public.topics(id,label_de,label_en,kind) values('{required_topic}','Kalendertechnik','Calendar technology','topic'),('{template_topic}','Kurswerkzeug','Course tool','tool');
 insert into public.course_template_topics(template_id,topic_id) values('{template}','{required_topic}'),('{template}','{template_topic}');
 insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,course_run_id)
 values('{linked}','Own linked assignment','Original customer','online','filled',10,10,'EUR','fixed_total','PRIVATE TERMS','{run}'),
 ('{manual}','Own manual assignment','Fictional manual customer','online','filled',20,20,'EUR','fixed_total','PRIVATE TERMS',null),
 ('{foreign}','Foreign assignment','Hidden foreign customer','online','filled',30,30,'EUR','fixed_total','PRIVATE TERMS','{run}');
 insert into public.job_requirements(job_id,topic_id) values('{linked}','{required_topic}');
 insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
 values('{linked}','{teacher}','{claim_linked}',10,10,'EUR','fixed_total','PRIVATE TERMS',1),('{manual}','{teacher}','{claim_manual}',20,20,'EUR','fixed_total','PRIVATE TERMS',1),('{foreign}','{peer}','{claim_foreign}',30,30,'EUR','fixed_total','PRIVATE TERMS',1);
 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
 select claim.id,claim.lecturer_id,slot.starts_at,slot.starts_at+interval '1 hour'
 from public.job_claims claim join (values
   ('{linked}'::uuid,now()+interval '3 days'),
   ('{manual}'::uuid,now()+interval '4 days'),
   ('{foreign}'::uuid,now()+interval '20 days')
 ) slot(job_id,starts_at) on slot.job_id=claim.job_id;",
        organisation = f.organisation,
        template = f.template,
        run = f.run,
        required_topic = f.required_topic,
        template_topic = f.template_topic,
        linked = f.linked,
        manual = f.manual,
        foreign = f.foreign,
        claim_linked = random_uuid(),
        claim_manual = random_uuid(),
        claim_foreign = random_uuid(),
    ))
    .await?;
    Ok(f)
}

#[tokio::test]
async fn db_assignment_calendar_metadata() {
    if !qa::require_portal_test_mode("db_assignment_calendar_metadata") {
        return;
    }

    with_default_test_database("assignment_calendar_metadata", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id)
             values ('{teacher}'),
                    ('{peer}'),
                    ('{admin}');
            insert into public.user_roles(user_id, role)
            values ('{teacher}', 'lecturer'),
                   ('{peer}', 'lecturer'),
                   ('{admin}', 'admin');"
        ))
        .await?;

        let f = seed_calendar_metadata(&db, &teacher, &peer).await?;
        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.assignment_calendar_metadata(array['{}','{}','{}','{}']::uuid[])",
                f.linked,
                f.manual,
                f.foreign,
                random_uuid(),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        let rows_val = read(&teacher).await?;
        let rows = rows_val.as_array().expect("metadata rows array");
        assert_eq!(rows.len(), 2);

        let linked = rows
            .iter()
            .find(|x| x["id"] == f.linked)
            .expect("linked metadata row");
        assert_eq!(linked["course_run_id"], f.run);
        assert_eq!(linked["organisation_id"], f.organisation);
        assert_eq!(linked["organisation_name"], "Fictional calendar company");

        let topic_ids: BTreeSet<&str> = linked["topics"]
            .as_array()
            .expect("linked topics array")
            .iter()
            .filter_map(|x| x["id"].as_str())
            .collect();
        assert_eq!(
            topic_ids,
            BTreeSet::from([f.required_topic.as_str(), f.template_topic.as_str()]),
        );

        let mut linked_keys: Vec<&str> = linked
            .as_object()
            .expect("linked object")
            .keys()
            .map(String::as_str)
            .collect();
        linked_keys.sort();
        assert_eq!(
            linked_keys,
            vec![
                "course_run_id",
                "id",
                "organisation_id",
                "organisation_name",
                "title",
                "topics",
            ]
        );

        let mut topic_keys: Vec<&str> = linked["topics"][0]
            .as_object()
            .expect("topic object")
            .keys()
            .map(String::as_str)
            .collect();
        topic_keys.sort();
        assert_eq!(topic_keys, vec!["id", "label_de", "label_en"]);

        let manual = rows
            .iter()
            .find(|x| x["id"] == f.manual)
            .expect("manual metadata row");
        assert_eq!(manual["organisation_id"], Value::Null);
        assert_eq!(manual["course_run_id"], Value::Null);
        assert_eq!(manual["organisation_name"], "Fictional manual customer");

        let peer_rows_val = read(&peer).await?;
        let peer_rows = peer_rows_val.as_array().expect("peer metadata rows");
        let peer_ids: Vec<&str> = peer_rows.iter().filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(peer_ids, vec![f.foreign.as_str()]);
        let preparing = &peer_rows[0];
        assert_eq!(preparing["course_run_id"], Value::Null);
        assert_eq!(preparing["organisation_id"], Value::Null);
        assert_eq!(preparing["organisation_name"], "");

        assert_eq!(read(&admin).await?, json!([]));
        assert_eq!(
            db.actor_json(
                &teacher,
                &format!(
                    "select public.assignment_job_titles(array['{}']::uuid[])",
                    f.linked
                ),
            )
            .await?,
            json!([{ "id": f.linked, "title": "Own linked assignment" }])
        );
        println!(
            "PASS own confirmed metadata, manual customer fallback, deduplicated requirement/template topics and unchanged title DTO"
        );

        db.sql(&format!(
            "update public.job_claims
             set status='cancelled'
             where lecturer_id = '{teacher}'"
        ))
        .await?;
        assert_eq!(read(&teacher).await?, json!([]));

        db.sql(&format!(
            "delete
                   from public.user_roles
                   where user_id = '{peer}'"
        ))
        .await?;
        let err = read(&peer)
            .await
            .expect_err("expected Account inactive error");
        assert!(err.matches("Account inactive"), "{err}");

        let err = db
            .actor_json(&admin, "select public.assignment_calendar_metadata(null)")
            .await
            .expect_err("expected Invalid assignment identities error");
        assert!(err.matches("Invalid assignment identities"), "{err}");

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.assignment_calendar_metadata(uuid[])','EXECUTE')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS cancelled assignments, retained-role revocation, bounded inputs and anonymous denial"
        );
        Ok(())
    })
    .await
    .expect("db_assignment_calendar_metadata failed");
}
