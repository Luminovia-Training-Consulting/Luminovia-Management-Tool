//! Ported from `scripts/emergency-assignment-days-db-tests.mjs`.
//! Exercise the native emergency roster transaction through ordinary job discovery and claim.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

struct DateFixture {
    id: String,
    course_session: String,
    start: &'static str,
    end: &'static str,
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn rpc(db: &TestDatabase, who: &str, call: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select to_jsonb(public.{call});"))
        .await
}

async fn report(
    db: &TestDatabase,
    who: &str,
    source_claim: &str,
    session: &str,
    key: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!(
            "report_assignment_sick_day({},{},{})",
            q(source_claim),
            q(session),
            q(key)
        ),
    )
    .await
}

async fn discover(
    db: &TestDatabase,
    who: &str,
    sort: &str,
    cursor: Option<&Value>,
) -> Result<Value, QaError> {
    let sort_json = json!({ "sort": sort }).to_string();
    let cursor_sql = match cursor {
        Some(c) => q(&c.to_string()),
        None => "null".to_owned(),
    };
    rpc(
        db,
        who,
        &format!("job_discovery({},{cursor_sql},1)", q(&sort_json)),
    )
    .await
}

async fn detail(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    rpc(db, who, &format!("job_detail({})", q(id))).await
}

async fn claim(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!("claim_job({},{},1)", q(id), q(&random_uuid())),
    )
    .await
}

#[tokio::test]
async fn db_emergency_assignment_days() {
    if !qa::require_portal_test_mode("db_emergency_assignment_days") {
        return;
    }

    with_default_test_database("emergency_assignment_days", |db| async move {
        let owner = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let blocked = random_uuid();
        let finance = random_uuid();
        let company = random_uuid();
        let learner = random_uuid();
        let org = random_uuid();
        let course = random_uuid();
        let template = random_uuid();
        let source_job = random_uuid();
        let normal_job = random_uuid();
        let source_claim = random_uuid();
        let topic = random_uuid();

        let identities = [
            (&owner, "lecturer"),
            (&first, "lecturer"),
            (&second, "lecturer"),
            (&blocked, "lecturer"),
            (&finance, "admin"),
            (&company, "client"),
            (&learner, "participant"),
        ];

        let dates: Vec<DateFixture> = [
            ("2020-01-01T02:00:00Z", "2020-01-01T04:00:00Z"),
            ("2090-04-11T15:00:00Z", "2090-04-11T16:00:00Z"),
            ("2090-04-12T01:00:00Z", "2090-04-12T02:00:00Z"),
            ("2090-04-13T01:00:00Z", "2090-04-13T03:00:00Z"),
        ]
        .into_iter()
        .map(|(start, end)| DateFixture {
            id: random_uuid(),
            course_session: random_uuid(),
            start,
            end,
        })
        .collect();

        let auth_users_vals = identities
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let user_roles_vals = identities
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let course_sessions_vals = dates
            .iter()
            .map(|d| {
                format!(
                    "({},{},{},{})",
                    q(&d.course_session),
                    q(&course),
                    q(d.start),
                    q(d.end)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let job_sessions_vals = dates
            .iter()
            .map(|d| {
                format!(
                    "({},{},{},{})",
                    q(&source_job),
                    q(&d.course_session),
                    q(d.start),
                    q(d.end)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let assignment_sessions_vals = dates
            .iter()
            .map(|d| {
                format!(
                    "({},{},{},{},{})",
                    q(&d.id),
                    q(&source_claim),
                    q(&owner),
                    q(d.start),
                    q(d.end)
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        {auth_users_vals};
      insert into public.user_roles(user_id,role) values
        {user_roles_vals};
      insert into public.organisations(id,name) values({org_q},'Fictional Emergency Training');
      insert into public.client_organisation_memberships(user_id,organisation_id) values({company_q},{org_q});
      insert into public.course_templates(id,title) values({template_q},'Fictional Emergency Course');
      insert into public.course_runs(id,template_id,organisation_id,published,time_zone)
        values({course_q},{template_q},{org_q},true,'Asia/Tokyo');
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        {course_sessions_vals};
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,currency,rate_unit,total_amount,terms)
        values({source_job_q},{course_q},'Zebra Fictional Course','Fictional Emergency Training','online','Asia/Tokyo','filled',420,'EUR','fixed_total',420,'Original fixture terms'),
              ({normal_job_q},{course_q},'Alpha Ordinary Offer','Fictional Emergency Training','online','Asia/Tokyo','published',100,'EUR','fixed_total',100,'Ordinary fixture terms');
      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at) values
        {job_sessions_vals};
      insert into public.job_sessions(job_id,starts_at,ends_at)
        values({normal_job_q},'2090-04-10T08:00:00Z','2090-04-10T10:00:00Z');
      insert into private.job_commission_offers(
        job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,
        lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode)
        values({source_job_q},{org_q},600,600,30,180,420,420,'EUR','legacy');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)
        values({source_claim_q},{source_job_q},{owner_q},{claim_idem},'confirmed',420,'EUR','fixed_total',420,'Original fixture terms',1);
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
        {assignment_sessions_vals};
      insert into public.topics(id,label_de,label_en,kind) values({topic_q},'Emergency fixture topic','Emergency fixture topic','topic');
      insert into public.job_requirements(job_id,topic_id) values({source_job_q},{topic_q}),({normal_job_q},{topic_q});
      insert into public.lecturer_topics(user_id,topic_id)
        values({owner_q},{topic_q}),({second_q},{topic_q}),({blocked_q},{topic_q});
      insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
        values({org_q},{blocked_q},true,1);
    ",
            org_q = q(&org),
            company_q = q(&company),
            template_q = q(&template),
            course_q = q(&course),
            source_job_q = q(&source_job),
            normal_job_q = q(&normal_job),
            source_claim_q = q(&source_claim),
            owner_q = q(&owner),
            claim_idem = q(&random_uuid()),
            topic_q = q(&topic),
            second_q = q(&second),
            blocked_q = q(&blocked),
        ))
        .await?;

        let key = random_uuid();
        assert_rejected(
            report(&db, &first, &source_claim, &dates[1].id, &random_uuid()).await,
            "42501",
        );
        assert_rejected(
            report(&db, &learner, &source_claim, &dates[1].id, &random_uuid()).await,
            "42501",
        );
        assert_rejected(
            report(&db, &owner, &source_claim, &dates[0].id, &random_uuid()).await,
            "No future sessions",
        );

        let (published_res, retry_res) = tokio::join!(
            report(&db, &owner, &source_claim, &dates[1].id, &key),
            report(&db, &owner, &source_claim, &dates[2].id, &key),
        );
        let published = published_res?;
        let retry = retry_res?;
        assert_eq!(retry, published);
        assert_eq!(
            report(&db, &owner, &source_claim, &dates[2].id, &random_uuid()).await?,
            published
        );
        assert_rejected(
            report(&db, &owner, &source_claim, &dates[3].id, &key).await,
            "idempotency conflict",
        );
        assert_eq!(published["released_sessions"], 2);
        assert_eq!(published["teaching_date"], "2090-04-12");

        let urgent = published["job_id"]
            .as_str()
            .expect("published.job_id")
            .to_owned();
        assert_eq!(
            discover(&db, &blocked, "title", None).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            discover(&db, &owner, "title", None).await?["items"][0]["id"],
            normal_job
        );
        assert_rejected(detail(&db, &blocked, &urgent).await, "42501");
        assert_rejected(detail(&db, &owner, &urgent).await, "42501");
        assert_eq!(
            claim(&db, &blocked, &urgent).await?["status"],
            "not_eligible"
        );
        assert_eq!(claim(&db, &owner, &urgent).await?["status"], "not_eligible");
        assert_eq!(
            claim(&db, &first, &normal_job).await?["status"],
            "prerequisite_missing"
        );
        assert_eq!(
            claim(&db, &first, &urgent).await?["status"],
            "prerequisite_missing"
        );

        let first_unmatched_page = discover(&db, &first, "title", None).await?;
        let first_unmatched_ids: Vec<&str> = first_unmatched_page["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|x| x["id"].as_str())
            .collect();
        assert_eq!(first_unmatched_ids, vec![urgent.as_str()]);
        assert!(!first_unmatched_page["next_cursor"].is_null());

        let next_unmatched_page =
            discover(&db, &first, "title", Some(&first_unmatched_page["next_cursor"])).await?;
        let next_unmatched_ids: Vec<&str> = next_unmatched_page["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|x| x["id"].as_str())
            .collect();
        assert_eq!(next_unmatched_ids, vec![normal_job.as_str()]);
        assert!(next_unmatched_page["next_cursor"].is_null());

        for sort in ["title", "soonest", "newest"] {
            let first_page = discover(&db, &second, sort, None).await?;
            assert_eq!(first_page["items"][0]["id"], urgent);
            assert!(
                first_page["items"][0]["urgent_reopened_at"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            assert_eq!(first_page["next_cursor"]["urgent"], true);
            let second_page =
                discover(&db, &second, sort, Some(&first_page["next_cursor"])).await?;
            assert_eq!(second_page["items"][0]["id"], normal_job);
            assert!(second_page["items"][0]["urgent_reopened_at"].is_null());
        }

        let public_offer = detail(&db, &first, &urgent).await?;
        assert_eq!(public_offer["terms"], "Original fixture terms");
        assert_eq!(public_offer["total_amount"].as_f64(), Some(140.0));
        assert_eq!(
            public_offer["job_requirements"],
            json!([{ "topic_id": topic }])
        );
        assert_eq!(
            public_offer["job_sessions"].as_array().map(Vec::len),
            Some(2)
        );
        let offer_serialized = public_offer.to_string();
        assert!(!offer_serialized.contains(&owner));
        assert!(!offer_serialized.contains(&source_claim));

        let state = db
            .sql_json(&format!(
                "select jsonb_build_object(
      'original', (select row_to_json(c) from (select c.status, c.total_amount, l.gross_total_amount
        from public.job_claims c join private.claim_revenue_ledger l on l.claim_id = c.id where c.id = {source_claim_q}) c),
      'released', (select jsonb_agg(s.id order by s.starts_at) from public.assignment_sessions s
        where s.claim_id = {source_claim_q} and s.released_at is not null),
      'course', (select j.course_run_id from public.jobs j where j.id = {urgent_q}),
      'course_sessions', (select jsonb_agg(s.course_session_id order by s.starts_at)
        from public.job_sessions s where s.job_id = {urgent_q})
    );",
                source_claim_q = q(&source_claim),
                urgent_q = q(&urgent),
            ))
            .await?;
        assert_eq!(state["original"]["status"], "confirmed");
        assert_eq!(state["original"]["total_amount"].as_f64(), Some(420.0));
        assert_eq!(state["original"]["gross_total_amount"].as_f64(), Some(600.0));
        assert_eq!(
            state["released"],
            json!(dates[1..3].iter().map(|d| &d.id).collect::<Vec<_>>())
        );
        assert_eq!(
            state["course_sessions"],
            json!(
                dates[1..3]
                    .iter()
                    .map(|d| &d.course_session)
                    .collect::<Vec<_>>()
            )
        );
        assert_eq!(state["course"], course);

        takeover_lecturer_fixtures(&db, &[&first, &second], true).await?;
        assert_eq!(
            claim(&db, &first, &normal_job).await?["status"],
            "confirmed"
        );
        let (comp_a, comp_b) =
            tokio::join!(claim(&db, &first, &urgent), claim(&db, &second, &urgent));
        let competing = [comp_a?, comp_b?];
        let mut statuses: Vec<&str> = competing
            .iter()
            .filter_map(|x| x["status"].as_str())
            .collect();
        statuses.sort_unstable();
        assert_eq!(statuses, vec!["confirmed", "filled"]);

        let accepted = competing
            .iter()
            .find(|x| x["status"] == "confirmed")
            .expect("accepted claim");
        let accepted_claim_id = accepted["claim_id"].as_str().expect("claim_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id = {}",
                q(accepted_claim_id)
            ))
            .await?,
            "2"
        );

        let review_res = rpc(
            &db,
            &owner,
            &format!(
                "request_invoice_review({},{})",
                q(&source_claim),
                q(&random_uuid())
            ),
        )
        .await?;
        assert!(review_res != Value::Null && review_res != Value::Bool(false));

        let full_customer_bill = json!({
            "claim_ids": [source_claim],
            "number": "QA emergency invoice",
            "issued_on": "2090-04-15",
            "due_on": "2090-05-15",
            "currency": "EUR",
            "total_amount": "600.00",
            "document_version_id": random_uuid(),
            "difference_reason": "Fictional correction",
        })
        .to_string();
        assert_rejected(
            rpc(
                &db,
                &finance,
                &format!(
                    "register_customer_invoice({},{})",
                    q(&full_customer_bill),
                    q(&random_uuid())
                ),
            )
            .await,
            "emergency_financial_review_required",
        );
        println!(
            "PASS Local-day emergency publication, idempotent retries, urgency pagination, lecturer blocks, ordinary atomic claim and invoice review."
        );

        let legacy_job = random_uuid();
        let legacy_claim = random_uuid();
        let legacy_day = random_uuid();
        let remaining_day = random_uuid();
        let withdrawal = random_uuid();
        db.sql(&format!(
            "
    insert into public.jobs(id,title,customer_name,delivery_type,time_zone,status,amount,currency,rate_unit,total_amount,terms)
    values ({legacy_job_q},'Fictional request-only offer','Fictional Emergency Training','online','UTC','filled',100,'EUR','fixed_total',100,'Fixture terms');
    insert into private.client_course_requests(organisation_id,requested_by,client_id,payload,status,job_id)
    values ({org_q},{company_q},{req_client_q},'{{}}','published',{legacy_job_q});
    insert into public.job_sessions(job_id,starts_at,ends_at)
    values ({legacy_job_q},'2090-06-01T09:00Z','2090-06-01T10:00Z'),
      ({legacy_job_q},'2090-06-02T09:00Z','2090-06-02T10:00Z');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)
    values ({legacy_claim_q},{legacy_job_q},{owner_q},{claim_idem_q},'confirmed',100,'EUR','fixed_total',100,'Fixture terms',1);
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
    values ({legacy_day_q},{legacy_claim_q},{owner_q},'2090-06-01T09:00Z','2090-06-01T10:00Z'),
      ({remaining_day_q},{legacy_claim_q},{owner_q},'2090-06-02T09:00Z','2090-06-02T10:00Z');
    insert into private.assignment_withdrawals(id,claim_id,lecturer_id,status,reason)
    values ({withdrawal_q},{legacy_claim_q},{owner_q},'pending','Earlier fixture withdrawal');
  ",
            legacy_job_q = q(&legacy_job),
            org_q = q(&org),
            company_q = q(&company),
            req_client_q = q(&random_uuid()),
            legacy_claim_q = q(&legacy_claim),
            owner_q = q(&owner),
            claim_idem_q = q(&random_uuid()),
            legacy_day_q = q(&legacy_day),
            remaining_day_q = q(&remaining_day),
            withdrawal_q = q(&withdrawal),
        ))
        .await?;

        let request_replacement = |request_id: String| {
            let db = db.clone();
            let owner = owner.clone();
            let legacy_claim = legacy_claim.clone();
            async move {
                rpc(
                    &db,
                    &owner,
                    &format!(
                        "request_replacement({},'Earlier fixture replacement','open','{{}}',false,{})",
                        q(&legacy_claim),
                        q(&request_id)
                    ),
                )
                .await
            }
        };
        let partial_report = |session: String| {
            let db = db.clone();
            let owner = owner.clone();
            let legacy_claim = legacy_claim.clone();
            async move {
                rpc(
                    &db,
                    &owner,
                    &format!(
                        "report_assignment_sick_day({},{},{})",
                        q(&legacy_claim),
                        q(&session),
                        q(&random_uuid())
                    ),
                )
                .await
            }
        };

        let legacy_request = random_uuid();
        let replacement_val = request_replacement(legacy_request.clone()).await?;
        let replacement = replacement_val
            .as_str()
            .expect("replacement uuid")
            .to_owned();
        let substitution_val = rpc(
            &db,
            &owner,
            &format!(
                "propose_job_substitution({},{},'Earlier fixture substitution',{})",
                q(&legacy_claim),
                q(&first),
                q(&random_uuid())
            ),
        )
        .await?;
        let substitution = substitution_val
            .as_str()
            .expect("substitution uuid")
            .to_owned();

        let marketplace = rpc(&db, &first, "replacement_marketplace()").await?;
        let previous = marketplace
            .as_array()
            .expect("marketplace array")
            .iter()
            .find(|item| item["id"] == replacement)
            .expect("previous replacement entry")
            .clone();
        assert_eq!(previous["can_claim"], true);
        assert_rejected(detail(&db, &blocked, &legacy_job).await, "42501");

        let reopened_val = partial_report(legacy_day.clone()).await?;
        let reopened = reopened_val["job_id"]
            .as_str()
            .expect("reopened job_id")
            .to_owned();
        assert_rejected(detail(&db, &blocked, &reopened).await, "42501");
        assert_eq!(
            claim(&db, &blocked, &reopened).await?["status"],
            "not_eligible"
        );
        assert_eq!(
            detail(&db, &first, &reopened).await?["job_sessions"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(request_replacement(legacy_request).await?, replacement_val);
        assert_rejected(
            request_replacement(random_uuid()).await,
            "emergency_whole_block_unavailable",
        );
        assert_rejected(
            rpc(
                &db,
                &owner,
                &format!(
                    "request_assignment_withdrawal({},'Legacy whole block',{})",
                    q(&legacy_claim),
                    q(&random_uuid())
                ),
            )
            .await,
            "emergency_whole_block_unavailable",
        );

        let statuses_json = db
            .sql_json(&format!(
                "select jsonb_build_object(
      'replacement',(select status from private.replacement_offers where id={replacement_q}),
      'substitution',(select status from private.job_substitutions where id={substitution_q}),
      'withdrawal',(select status from private.assignment_withdrawals where id={withdrawal_q}),
      'retained',(select released_at is null from public.assignment_sessions where id={remaining_day_q})
    );",
                replacement_q = q(&replacement),
                substitution_q = q(&substitution),
                withdrawal_q = q(&withdrawal),
                remaining_day_q = q(&remaining_day),
            ))
            .await?;
        assert_eq!(
            statuses_json,
            json!({
                "replacement": "cancelled",
                "substitution": "superseded",
                "withdrawal": "superseded",
                "retained": true,
            })
        );

        let prev_version = previous["version"].as_i64().expect("previous.version");
        let prev_terms_version = previous["quote"]["terms_version"]
            .as_i64()
            .expect("previous.quote.terms_version");
        let stale_claim = |version: i64| {
            let db = db.clone();
            let first = first.clone();
            let replacement = replacement.clone();
            async move {
                rpc(
                    &db,
                    &first,
                    &format!(
                        "claim_replacement({},{version},{prev_terms_version},{})",
                        q(&replacement),
                        q(&random_uuid())
                    ),
                )
                .await
            }
        };
        assert_eq!(stale_claim(prev_version).await?["status"], "unavailable");

        // Even a legacy row retained as open cannot bypass the new eligibility check.
        db.sql(&format!(
            "update private.replacement_offers set status='open' where id={};",
            q(&replacement)
        ))
        .await?;
        assert_eq!(
            stale_claim(prev_version + 1).await?["status"],
            "not_eligible"
        );
        assert_rejected(
            db.actor_with_aal(
                &finance,
                "aal2",
                &format!(
                    "select public.cancel_job_assignment({},'Legacy whole block',{})",
                    q(&legacy_claim),
                    q(&random_uuid())
                ),
            )
            .await,
            "emergency_whole_block_unavailable",
        );
        assert_eq!(
            db.sql(&format!(
                "select released_at is null from public.assignment_sessions where id={};",
                q(&remaining_day)
            ))
            .await?,
            "t"
        );
        assert_eq!(claim(&db, &first, &reopened).await?["status"], "confirmed");

        let second_day_offer_val = partial_report(remaining_day.clone()).await?;
        let second_day_offer = second_day_offer_val["job_id"]
            .as_str()
            .expect("second_day_offer")
            .to_owned();
        assert_eq!(
            detail(&db, &second, &second_day_offer).await?["job_sessions"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        let old_version: i64 = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id={};",
                q(&legacy_job)
            ))
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("parse lifecycle_version: {e}")))?;
        assert_rejected(
            db.actor_with_aal(
                &finance,
                "aal2",
                &format!(
                    "select public.manage_job_offer({},'reopen',{old_version},{},'{{\"reason\":\"Legacy whole block\"}}')",
                    q(&legacy_job),
                    q(&random_uuid())
                ),
            )
            .await,
            "emergency_whole_block_unavailable",
        );
        println!(
            "PASS Partial emergency days fence stale whole-block offers, preserve remaining sessions and inherit request-only company blocks."
        );
        Ok(())
    })
    .await
    .expect("db_emergency_assignment_days failed");
}
