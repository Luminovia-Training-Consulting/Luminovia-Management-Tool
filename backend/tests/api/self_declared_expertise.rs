//! Ported from `scripts/self-declared-expertise-api-check.mjs`.
//! Native REST honours declared evidence separately from atomic complete-block eligibility.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use std::sync::Arc;

#[tokio::test]
async fn api_self_declared_expertise() {
    if !require_portal_test_mode("api_self_declared_expertise") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture
            .actor("declared-expertise-teacher", "lecturer")
            .await?;
        let peer = fixture
            .actor("declared-expertise-peer", "lecturer")
            .await?;
        let topic = random_uuid();
        let job = random_uuid();

        fixture.seed_active_contract(&teacher.id).await?;
        fixture.seed_clean_cv(&teacher.id).await?;

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_sql = format!(
                "delete from public.notifications where user_id in('{}','{}');\
                 delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id='{}');\
                 delete from public.chat_rooms where job_id='{}';\
                 delete from public.claim_events where claim_id in(select id from public.job_claims where job_id='{}');\
                 delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id='{}');\
                 delete from public.job_claims where job_id='{}';\
                 delete from public.job_requirements where job_id='{}';\
                 delete from public.job_sessions where job_id='{}';\
                 delete from public.jobs where id='{}';\
                 delete from public.lecturer_topics where topic_id='{}';\
                 delete from public.topics where id='{}';",
                teacher.id,
                peer.id,
                job,
                job,
                job,
                job,
                job,
                job,
                job,
                job,
                topic,
                topic,
            );
            fixture.defer(async move {
                cleanup_fixture.sql(&cleanup_sql).await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values('{}','Fiktive eigene Expertise','Fictional own expertise','topic');\
                 insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract) values('{}','Fictional self-declared claim','Fictional company','online','published',100,100,'EUR','fixed_total','Fictional accepted terms',false);\
                 insert into public.job_sessions(job_id,starts_at,ends_at) values('{}',timestamptz '2040-10-01 09:00Z',timestamptz '2040-10-01 10:00Z'),('{}',timestamptz '2040-10-02 09:00Z',timestamptz '2040-10-02 10:00Z');\
                 insert into public.job_requirements(job_id,topic_id) values('{}','{}')",
                topic, job, job, job, job, topic
            ))
            .await?;

        let missing = checked(
            peer.client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": 1,
                    }),
                )
                .await?,
            "Missing covering agreement denial",
        )?;
        assert_eq!(missing["status"], json!("prerequisite_missing"));

        checked(
            teacher
                .client
                .from("lecturer_topics")
                .insert(json!({ "user_id": teacher.id, "topic_id": topic }))
                .execute()
                .await?,
            "Declare own expertise without attestation",
        )?;

        let own = checked(
            teacher
                .client
                .from("lecturer_topics")
                .select("verified,valid_until")
                .eq("user_id", &teacher.id)
                .eq("topic_id", &topic)
                .single()
                .execute()
                .await?,
            "Read self-declaration",
        )?;
        assert_eq!(own["verified"], json!(false));
        assert_eq!(own["valid_until"], Value::Null);

        checked(
            teacher
                .client
                .from("lecturer_topics")
                .delete()
                .eq("user_id", &teacher.id)
                .eq("topic_id", &topic)
                .execute()
                .await?,
            "Remove optional declaration",
        )?;

        let accepted = checked(
            teacher
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": 1,
                    }),
                )
                .await?,
            "Atomic complete-block claim with an agreement and no matching profile",
        )?;
        assert_eq!(accepted["status"], json!("confirmed"));

        let claim_id = accepted["claim_id"]
            .as_str()
            .expect("accepted claim must include claim_id");
        let rows = checked(
            fixture
                .service
                .from("assignment_sessions")
                .select("id")
                .eq("claim_id", claim_id)
                .filter_null("released_at")
                .execute()
                .await?,
            "Every accepted session allocated",
        )?;
        assert_eq!(rows.as_array().map(Vec::len), Some(2));

        println!(
            "PASS native Auth/REST preserves self-declared expertise and confirms the entire block without a matching topic when an agreement and clean CV cover it"
        );
        Ok(())
    })
    .await
    .expect("api_self_declared_expertise failed");
}
