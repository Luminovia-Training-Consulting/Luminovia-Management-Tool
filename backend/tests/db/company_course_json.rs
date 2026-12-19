//! Ported from `scripts/company-course-json-db-tests.mjs`.
//! Exercise company JSON and spreadsheet intake and native draft boundaries on isolated PostgreSQL.

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::contracts::ecma_regex_matches;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_company_fixture;
use crate::qa::util::random_uuid;

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("Invalid RFC3339 timestamp '{raw}': {e}")))?;
    let ms = (dt.unix_timestamp_nanos() / 1_000_000) as i64;
    format_utc_millis(ms)
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<Value, QaError> {
    let value = db
        .actor(
            who,
            &format!(
                "
    set local request.path = {};
    set local request.method = 'POST';
    select public.require_portal_access();
    select to_jsonb(public.{name}({args}))
  ",
                q(&format!("/rpc/{name}")),
            ),
        )
        .await?;
    if value.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&value)?)
    }
}

async fn save(
    db: &TestDatabase,
    who: &str,
    org: &str,
    payload: &Value,
    request: &str,
) -> Result<Value, QaError> {
    let payload_str = serde_json::to_string(payload)?;
    rpc(
        db,
        who,
        "company_import_course_json",
        &format!("{},{},{}::jsonb", q(request), q(org), q(&payload_str)),
    )
    .await
}

async fn draft_access(
    db: &TestDatabase,
    who: &str,
    org: &str,
    run: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "company_course_draft_access",
        &format!("{},{}", q(org), q(run)),
    )
    .await
}

async fn draft_snapshot(
    db: &TestDatabase,
    who: &str,
    org: &str,
    run: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "company_course_draft_snapshot",
        &format!("{},{}", q(org), q(run)),
    )
    .await
}

async fn save_run(
    db: &TestDatabase,
    who: &str,
    id: &str,
    fields: &Value,
    expected_revision: Option<&str>,
) -> Result<Value, QaError> {
    let revision = match expected_revision {
        Some(rev) => rev.to_owned(),
        None => {
            let org_id = fields["organisation_id"]
                .as_str()
                .ok_or_else(|| QaError::new("save_run missing organisation_id"))?;
            let snap = draft_snapshot(db, who, org_id, id).await?;
            snap["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("draft_snapshot missing revision"))?
                .to_owned()
        }
    };
    let mut merged = fields.clone();
    if let Some(obj) = merged.as_object_mut() {
        obj.insert("expected_revision".to_owned(), Value::String(revision));
    }
    let merged_str = serde_json::to_string(&merged)?;
    rpc(
        db,
        who,
        "save_course_run",
        &format!("{},{}::jsonb", q(id), q(&merged_str)),
    )
    .await
}

async fn import_spreadsheet(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    fields: &Value,
    row_key: &str,
) -> Result<Value, QaError> {
    let fields_str = serde_json::to_string(fields)?;
    rpc(
        db,
        who,
        "import_table_row",
        &format!("{},{},null,{}::jsonb", q(row_key), q(kind), q(&fields_str)),
    )
    .await
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_company_course_json() {
    if !crate::qa::require_portal_test_mode("db_company_course_json") {
        return;
    }

    with_default_test_database("company_course_json", |db| async move {
        let customer = random_uuid();
        let foreign = random_uuid();
        let admin = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let topic_id = random_uuid();
        let topic = json!({
            "kind": "topic",
            "label_de": "Fiktives Exportthema",
            "label_en": "Fictional export topic",
        });

        db.sql(&format!(
            "
    insert into auth.users(id) values ({}),({}),({}),({});
    insert into public.user_roles(user_id,role) values
      ({},'client'),({},'client'),({},'admin'),({},'participant');
    insert into public.organisations(id,name) values ({},'Fictional JSON company'),({},'Fictional second company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{}),({},{});
    insert into public.topics(id,kind,label_de,label_en)
      values ({},{},{},{});
  ",
            q(&customer),
            q(&foreign),
            q(&admin),
            q(&learner),
            q(&customer),
            q(&foreign),
            q(&admin),
            q(&learner),
            q(&company),
            q(&other_company),
            q(&customer),
            q(&company),
            q(&foreign),
            q(&other_company),
            q(&topic_id),
            q("topic"),
            q("Fiktives Exportthema"),
            q("Fictional export topic"),
        ))
        .await?;

        takeover_company_fixture(&db, &admin, &company).await?;
        takeover_company_fixture(&db, &admin, &other_company).await?;

        let session = json!({
            "starts_at": "2064-05-04T10:00:00+02:00",
            "ends_at": "2064-05-04T13:00:00+02:00",
        });
        let template = json!({
            "format": "luminovia.course",
            "version": 1,
            "organisation_name": "Fictional description only",
            "course": {
                "title": "Fictional portable course",
                "description": "Course teaching objectives",
                "exam_required": true,
                "topics": [topic],
                "planning_budget": {
                    "amount": 900,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                },
            },
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "onsite",
                "venue": "Fictional seminar centre",
                "sessions": [session],
                "teaching_language": "de",
                "exam_required": false,
            },
        });

        let request = random_uuid();
        assert_rejected(
            save(&db, &customer, &other_company, &template, &random_uuid()).await,
            "42501",
        );
        assert_rejected(
            save(&db, &learner, &company, &template, &random_uuid()).await,
            "42501",
        );
        let mut with_materials = template.clone();
        with_materials["materials"] = json!([{ "name": "File outside this import scope" }]);
        assert_rejected(
            save(&db, &customer, &company, &with_materials, &random_uuid()).await,
            "22023",
        );

        let created = save(&db, &customer, &company, &template, &request).await?;
        assert_eq!(
            save(&db, &customer, &company, &template, &request).await?,
            created
        );
        assert_eq!(created["client_request_id"], Value::Null);
        assert_eq!(created["job_id"], Value::Null);
        assert_eq!(created["published"], false);

        let created_run_id = created["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("created missing course_run_id"))?;
        let created_template_id = created["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("created missing template_id"))?;

        assert_eq!(
            db.sql(&format!(
                "select creation_origin from public.course_runs where id={}",
                q(created_run_id),
            ))
            .await?,
            "company",
        );
        assert_eq!(
            db.sql(&format!(
                "select owner_organisation_id from public.course_templates where id={}",
                q(created_template_id),
            ))
            .await?,
            company,
        );
        let budget = rpc(
            &db,
            &customer,
            "course_template_planning_budget",
            &q(created_template_id),
        )
        .await?;
        assert_eq!(budget["amount"].as_f64(), Some(900.0));
        assert!(budget.get("platform_percent").is_none());
        assert_eq!(
            draft_access(&db, &customer, &company, created_run_id).await?,
            true
        );
        assert_eq!(
            draft_access(&db, &foreign, &company, created_run_id).await?,
            false
        );
        assert_eq!(
            draft_access(&db, &customer, &other_company, created_run_id).await?,
            false
        );

        // The download composes a portable file from the exact published API
        // relations. Verify their current RLS tenant boundary and native reimport.
        let exact_run_package = |who: &str, org: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "
    select jsonb_build_object('format','luminovia.course','version',1,
      'course',jsonb_build_object('title',template.title,'description',template.description,
        'syllabus',template.syllabus,'prerequisites',template.prerequisites,
        'exam_required',template.exam_required,'topics',(
          select jsonb_agg(jsonb_build_object('kind',topic.kind,'label_de',topic.label_de,'label_en',topic.label_en))
          from public.course_template_topics links join public.topics topic on topic.id=links.topic_id
          where links.template_id=template.id)),
      'run',jsonb_build_object('time_zone',run.time_zone,'delivery_type',run.delivery_type,
        'teaching_language',run.teaching_language,'sessions',(
          select jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
            order by slot.starts_at)
          from public.course_sessions slot where slot.course_run_id=run.id)))
    from public.course_runs run join public.course_templates template on template.id=run.template_id
    where run.id={} and run.organisation_id={}
  ",
                q(created_run_id),
                q(org),
            );
            async move { db.actor(&who, &stmt).await }
        };

        assert_eq!(exact_run_package(&foreign, &company).await?, "");
        assert_eq!(exact_run_package(&customer, &other_company).await?, "");
        let portable_copy: Value =
            serde_json::from_str(&exact_run_package(&customer, &company).await?)?;
        assert_eq!(portable_copy["course"]["exam_required"], true);
        assert_eq!(portable_copy["course"]["topics"], json!([topic]));

        let copied = save(&db, &customer, &company, &portable_copy, &random_uuid()).await?;
        let copied_run_id = copied["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("copied missing course_run_id"))?;
        let copied_template_id = copied["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("copied missing template_id"))?;
        assert_ne!(copied_run_id, created_run_id);
        assert_ne!(copied_template_id, created_template_id);
        assert_eq!(copied["published"], false);
        assert_eq!(copied["job_id"], Value::Null);
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select exam_required from public.course_templates where id={}",
                    q(copied_template_id),
                ),
            )
            .await?,
            "t",
        );
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select count(*) from public.course_template_topics where template_id={} and topic_id={}",
                    q(copied_template_id),
                    q(&topic_id),
                ),
            )
            .await?,
            "1",
        );
        let copied_draft = draft_snapshot(&db, &customer, &company, copied_run_id).await?;
        let copied_sessions: Vec<Value> = copied_draft["run"]["course_sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("copied_draft course_sessions"))?
            .iter()
            .map(|s| json!({ "starts_at": s["starts_at"], "ends_at": s["ends_at"] }))
            .collect();
        assert_eq!(Value::Array(copied_sessions), portable_copy["run"]["sessions"]);

        let update = json!({
            "template_id": created_template_id,
            "organisation_id": company,
            "time_zone": "Europe/Berlin",
            "delivery_type": "onsite",
            "venue": "Updated fictional seminar centre",
            "sessions": [session],
            "teaching_language": "de",
        });
        let initially_read = draft_snapshot(&db, &customer, &company, created_run_id).await?;
        let initial_rev = initially_read["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("initially_read missing revision"))?;
        assert!(ecma_regex_matches("^[0-9a-f]{64}$", initial_rev)?);
        assert_eq!(
            to_utc_iso_millis(
                initially_read["run"]["course_sessions"][0]["starts_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("starts_at missing"))?
            )?,
            to_utc_iso_millis(
                session["starts_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("session starts_at missing"))?
            )?,
        );
        assert_rejected(
            draft_snapshot(&db, &foreign, &company, created_run_id).await,
            "42501",
        );
        // An unrelated company is denied even when its edit lacks a revision and
        // it supplies its own organisation in place of the draft's real owner.
        let mut foreign_update = update.clone();
        foreign_update["organisation_id"] = Value::String(other_company.clone());
        assert_rejected(
            rpc(
                &db,
                &foreign,
                "save_course_run",
                &format!(
                    "{},{}::jsonb",
                    q(created_run_id),
                    q(&serde_json::to_string(&foreign_update)?),
                ),
            )
            .await,
            "42501",
        );
        assert_rejected(
            rpc(
                &db,
                &customer,
                "save_course_run",
                &format!(
                    "{},{}::jsonb",
                    q(created_run_id),
                    q(&serde_json::to_string(&update)?),
                ),
            )
            .await,
            "22023",
        );

        let mut rescheduled = update.clone();
        let mut resched_session = session.clone();
        resched_session["starts_at"] = json!("2064-05-04T10:15:00+02:00");
        rescheduled["sessions"] = json!([resched_session]);

        assert_eq!(
            save_run(&db, &customer, created_run_id, &rescheduled, Some(initial_rev)).await?,
            created_run_id
        );
        assert_eq!(
            db.sql(&format!(
                "select venue from public.course_runs where id={}",
                q(created_run_id),
            ))
            .await?,
            "Updated fictional seminar centre",
        );
        assert_rejected(
            save_run(&db, &customer, created_run_id, &update, Some(initial_rev)).await,
            "PT409",
        );
        let current_draft = draft_snapshot(&db, &customer, &company, created_run_id).await?;
        let current_rev = current_draft["revision"]
            .as_str()
            .ok_or_else(|| QaError::new("current_draft missing revision"))?;
        assert_eq!(
            to_utc_iso_millis(
                current_draft["run"]["course_sessions"][0]["starts_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("current starts_at missing"))?
            )?,
            "2064-05-04T08:15:00.000Z",
        );
        assert_rejected(
            save_run(&db, &foreign, created_run_id, &update, Some(current_rev)).await,
            "42501",
        );
        let mut pub_update = update.clone();
        pub_update["published"] = json!(true);
        assert_rejected(
            save_run(&db, &customer, created_run_id, &pub_update, None).await,
            "42501",
        );
        let mut exam_update = update.clone();
        exam_update["exam_required"] = json!(true);
        assert_rejected(
            save_run(&db, &customer, created_run_id, &exam_update, None).await,
            "42501",
        );
        let mut arch_resched = rescheduled.clone();
        arch_resched["archived"] = json!(true);
        save_run(&db, &customer, created_run_id, &arch_resched, Some(current_rev)).await?;

        let mut unarch_resched = rescheduled.clone();
        unarch_resched["archived"] = json!(false);
        assert_rejected(
            save_run(&db, &customer, created_run_id, &unarch_resched, Some(current_rev)).await,
            "PT409",
        );
        assert_eq!(
            db.sql(&format!(
                "select archived_at is not null from public.course_runs where id={}",
                q(created_run_id),
            ))
            .await?,
            "t",
        );
        let mut unarch_update = update.clone();
        unarch_update["archived"] = json!(false);
        save_run(&db, &customer, created_run_id, &unarch_update, None).await?;
        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(created_run_id),
        ))
        .await?;
        assert_eq!(
            draft_access(&db, &customer, &company, created_run_id).await?,
            false
        );
        assert_rejected(
            save_run(&db, &customer, created_run_id, &update, None).await,
            "42501",
        );

        let offer_package = json!({
            "format": "luminovia.course",
            "version": 1,
            "organisation_name": "Fictional description only",
            "course": {
                "title": "Customer's fictional assignment",
                "description": "Exact objective for approval",
            },
            "run": {
                "time_zone": "Europe/Berlin",
                "delivery_type": "onsite",
                "venue": "Fictional seminar centre",
                "sessions": [session],
            },
            "offer": {
                "linked_course": false,
                "audience": "marketplace",
                "publication": "published",
                "terms": "Proposed company terms",
                "requires_contract": true,
                "claim_deadline": "2064-05-02T09:00:00+02:00",
                "pricing": {
                    "basis": "gross",
                    "amount": 800,
                    "total_amount": 800,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                },
            },
        });

        let mut bad_assignee = offer_package.clone();
        bad_assignee["offer"]["assignee"] = json!({ "display_name": "Any instructor" });
        assert_rejected(
            save(&db, &customer, &company, &bad_assignee, &random_uuid()).await,
            "22023",
        );
        let mut bad_pct = offer_package.clone();
        bad_pct["offer"]["pricing"]["platform_percent"] = json!(5);
        assert_rejected(
            save(&db, &customer, &company, &bad_pct, &random_uuid()).await,
            "22023",
        );
        let mut bad_linked = offer_package.clone();
        bad_linked["offer"]["linked_course"] = json!(true);
        assert_rejected(
            save(&db, &customer, &company, &bad_linked, &random_uuid()).await,
            "22023",
        );

        let order_request = random_uuid();
        let order = save(&db, &customer, &company, &offer_package, &order_request).await?;
        assert_eq!(order["course_run_id"], Value::Null);
        assert_eq!(order["template_id"], Value::Null);
        assert_eq!(order["job_id"], Value::Null);
        let order_client_request_id = order["client_request_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| QaError::new("order missing client_request_id"))?;
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");
        assert_eq!(
            db.sql(&format!(
                "select status from private.client_course_requests where id={}",
                q(order_client_request_id),
            ))
            .await?,
            "submitted",
        );
        let brief = rpc(
            &db,
            &customer,
            "client_request_brief",
            &q(order_client_request_id),
        )
        .await?;
        assert_eq!(
            brief["portable_offer"]["terms"],
            offer_package["offer"]["terms"]
        );
        assert_eq!(brief["portable_offer"]["requires_contract"], true);
        assert_rejected(
            rpc(
                &db,
                &foreign,
                "client_request_brief",
                &q(order_client_request_id),
            )
            .await,
            "42501",
        );
        assert_rejected(
            rpc(
                &db,
                &customer,
                "publish_client_request",
                &format!(
                    "{},null,'Final staff terms',false,null",
                    q(order_client_request_id)
                ),
            )
            .await,
            "42501",
        );
        rpc(
            &db,
            &customer,
            "cancel_client_request",
            &q(order_client_request_id),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from private.client_course_requests where id={}",
                q(order_client_request_id),
            ))
            .await?,
            "cancelled",
        );
        assert_eq!(
            save(&db, &customer, &company, &offer_package, &order_request).await?,
            order
        );

        let ready_for_approval =
            save(&db, &customer, &company, &offer_package, &random_uuid()).await?;
        let ready_request_id = ready_for_approval["client_request_id"]
            .as_str()
            .ok_or_else(|| QaError::new("ready_for_approval missing client_request_id"))?;
        let posted_job_val = rpc(
            &db,
            &admin,
            "publish_client_request",
            &format!("{},null,'Final staff terms',false,null", q(ready_request_id)),
        )
        .await?;
        let posted_job = posted_job_val
            .as_str()
            .ok_or_else(|| QaError::new("publish_client_request expected job id"))?;
        assert_eq!(
            db.sql(&format!(
                "select terms from public.jobs where id={} and status='published'",
                q(posted_job),
            ))
            .await?,
            "Final staff terms",
        );
        let cancel_err = rpc(
            &db,
            &customer,
            "cancel_client_request",
            &q(ready_request_id),
        )
        .await
        .expect_err("expected rejection cancelling published request");
        assert!(
            cancel_err.matches("42501")
                || cancel_err.matches("22023")
                || cancel_err.matches("55000"),
            "expected 42501|22023|55000, got {cancel_err}"
        );

        // A company import still shares the standard customer quota. Replays return the original receipt.
        db.sql(&format!(
            "insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
    select organisation_id, requested_by, gen_random_uuid(), payload
    from private.client_course_requests cross join generate_series(1, 18)
    where id={}",
            q(order_client_request_id),
        ))
        .await?;
        assert_rejected(
            save(&db, &customer, &company, &offer_package, &random_uuid()).await,
            "54000",
        );
        assert_eq!(
            save(&db, &customer, &company, &offer_package, &order_request).await?,
            order
        );

        // The permanent deletion path remains the reviewed native workflow. An
        // unrelated company cannot preview it, and publication excludes the run.
        rpc(
            &db,
            &admin,
            "set_company_premium",
            &format!("{},true,0,{}", q(&company), q(&random_uuid())),
        )
        .await?;
        let operational = save(&db, &customer, &company, &template, &random_uuid()).await?;
        let operational_run_id = operational["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("operational missing course_run_id"))?;
        let operational_template_id = operational["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("operational missing template_id"))?;

        let early_preview = rpc(
            &db,
            &customer,
            "deletion_preview",
            &format!("'course_run',{}", q(operational_run_id)),
        )
        .await?;
        assert_eq!(early_preview["can_confirm"], true);
        let early_plan_id = early_preview["plan_id"]
            .as_str()
            .ok_or_else(|| QaError::new("early_preview missing plan_id"))?;

        let staff_content = json!({
            "modules": [
                {
                    "id": random_uuid(),
                    "title": "Private staff module",
                    "description": "Prepared course content",
                    "lessons": [
                        {
                            "id": random_uuid(),
                            "title": "Private staff lesson",
                            "objectives": "Prepare the first exercise",
                            "duration_minutes": 15,
                            "body": {
                                "type": "doc",
                                "content": [
                                    {
                                        "type": "paragraph",
                                        "content": [
                                            { "type": "text", "text": "Unreleased instructor material." },
                                        ],
                                    },
                                ],
                            },
                        },
                    ],
                },
            ],
        });
        let draft_input = json!({
            "published_version": 0,
            "draft_version": 0,
            "content": staff_content,
        });
        rpc(
            &db,
            &admin,
            "course_content_action",
            &format!(
                "{},'save_draft',{}::jsonb",
                q(operational_run_id),
                q(&serde_json::to_string(&draft_input)?),
            ),
        )
        .await?;
        assert_rejected(
            rpc(
                &db,
                &customer,
                "deletion_confirm",
                &format!("{},{},'DELETE'", q(early_plan_id), q(&random_uuid())),
            )
            .await,
            "42501",
        );
        assert_rejected(
            rpc(
                &db,
                &customer,
                "deletion_preview",
                &format!("'course_run',{}", q(operational_run_id)),
            )
            .await,
            "42501",
        );

        let mut operational_arch = update.clone();
        operational_arch["template_id"] = json!(operational_template_id);
        operational_arch["archived"] = json!(true);
        save_run(&db, &customer, operational_run_id, &operational_arch, None).await?;
        assert_eq!(
            db.sql(&format!(
                "select archived_at is not null from public.course_runs where id={}",
                q(operational_run_id),
            ))
            .await?,
            "t",
        );
        assert_eq!(
            db.sql_json(&format!(
                "select content from private.course_content_drafts
    where course_run_id={}",
                q(operational_run_id),
            ))
            .await?,
            staff_content,
        );

        assert_rejected(
            rpc(
                &db,
                &customer,
                "deletion_preview",
                &format!("'course_run',{}", q(created_run_id)),
            )
            .await,
            "42501",
        );
        let deletable = save(&db, &customer, &company, &template, &random_uuid()).await?;
        let deletable_run_id = deletable["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("deletable missing course_run_id"))?;
        let deletable_template_id = deletable["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("deletable missing template_id"))?;

        assert_rejected(
            rpc(
                &db,
                &foreign,
                "deletion_preview",
                &format!("'course_run',{}", q(deletable_run_id)),
            )
            .await,
            "42501",
        );
        assert_rejected(
            rpc(
                &db,
                &customer,
                "deletion_preview",
                &format!("'course_template',{}", q(deletable_template_id)),
            )
            .await,
            "42501",
        );

        let perform_deletion = |kind: &str, id: &str| {
            let db = &db;
            let customer = &customer;
            let kind = kind.to_owned();
            let id = id.to_owned();
            async move {
                let preview = rpc(
                    db,
                    customer,
                    "deletion_preview",
                    &format!("{},{}", q(&kind), q(&id)),
                )
                .await?;
                assert_eq!(preview["can_confirm"], true);
                let plan_id = preview["plan_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("preview missing plan_id"))?;
                let operation = rpc(
                    db,
                    customer,
                    "deletion_confirm",
                    &format!("{},{},'DELETE'", q(plan_id), q(&random_uuid())),
                )
                .await?;
                let operation_id = operation["operation_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("operation missing operation_id"))?;
                let permit = rpc(db, customer, "deletion_execution", &q(operation_id)).await?;
                let permit_id = permit["permit_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("permit missing permit_id"))?;
                let worker = |statement: &str| {
                    let stmt = format!(
                        "begin;set local role service_role;
      set local request.jwt.claims='{{\"role\":\"service_role\"}}';{statement};commit;"
                    );
                    async move { db.sql(&stmt).await }
                };
                let args = format!("{},{}", q(operation_id), q(permit_id));
                let scoped: Value =
                    serde_json::from_str(&worker(&format!("select public._deletion_work({args})")).await?)?;
                assert_eq!(scoped["objects"], json!([]));
                worker(&format!("select public._deletion_apply({args})")).await?;
                let finished: Value = serde_json::from_str(
                    &worker(&format!("select public._deletion_complete({args},true,true)")).await?,
                )?;
                assert_eq!(finished["status"], "completed");
                Ok::<(), QaError>(())
            }
        };

        perform_deletion("course_run", deletable_run_id).await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs where id={}",
                q(deletable_run_id),
            ))
            .await?,
            "0",
        );
        perform_deletion("course_template", deletable_template_id).await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where id={}",
                q(deletable_template_id),
            ))
            .await?,
            "0",
        );

        // Spreadsheet imports use the same scoped native creation authority. The
        // receipt confirms one creation without permitting edits or publication.
        let spreadsheet_title = "Fictional spreadsheet template";
        let template_row = json!({
            "title": spreadsheet_title,
            "owner_organisation_id": company,
        });
        let template_key = random_uuid();
        let (r1, r2) = tokio::join!(
            import_spreadsheet(&db, &customer, "course-template", &template_row, &template_key),
            import_spreadsheet(&db, &customer, "course-template", &template_row, &template_key),
        );
        assert_eq!(r1?, json!(true));
        assert_eq!(r2?, json!(true));

        let mut changed_template_row = template_row.clone();
        changed_template_row["title"] = json!("Changed title");
        assert_rejected(
            import_spreadsheet(
                &db,
                &customer,
                "course-template",
                &changed_template_row,
                &template_key,
            )
            .await,
            "PT409",
        );
        assert_rejected(
            import_spreadsheet(
                &db,
                &foreign,
                "course-template",
                &template_row,
                &random_uuid(),
            )
            .await,
            "42501",
        );

        let course_template_id = db
            .sql(&format!(
                "select id from public.course_templates where title={} and owner_organisation_id={}",
                q(spreadsheet_title),
                q(&company),
            ))
            .await?;
        assert!(ecma_regex_matches("^[0-9a-f-]{36}$", &course_template_id)?);

        let mut foreign_template_row = template_row.clone();
        foreign_template_row["owner_organisation_id"] = json!(other_company);
        import_spreadsheet(
            &db,
            &foreign,
            "course-template",
            &foreign_template_row,
            &random_uuid(),
        )
        .await?;
        let foreign_template_id = db
            .sql(&format!(
                "select id from public.course_templates where title={} and owner_organisation_id={}",
                q(spreadsheet_title),
                q(&other_company),
            ))
            .await?;

        let draft_row = json!({
            "template_id": course_template_id,
            "organisation_id": company,
            "time_zone": "Europe/Berlin",
            "delivery_type": "onsite",
            "venue": "Fictional spreadsheet venue",
            "published": false,
            "archived": false,
            "sessions": [session],
        });
        let mut wrong_template_draft = draft_row.clone();
        wrong_template_draft["template_id"] = json!(foreign_template_id);
        assert_rejected(
            import_spreadsheet(
                &db,
                &customer,
                "course-draft",
                &wrong_template_draft,
                &random_uuid(),
            )
            .await,
            "42501",
        );
        assert_rejected(
            import_spreadsheet(&db, &foreign, "course-draft", &draft_row, &random_uuid()).await,
            "42501",
        );
        let mut pub_draft = draft_row.clone();
        pub_draft["published"] = json!(true);
        assert_rejected(
            import_spreadsheet(&db, &customer, "course-draft", &pub_draft, &random_uuid()).await,
            "42501",
        );

        let draft_key = random_uuid();
        assert_eq!(
            import_spreadsheet(&db, &customer, "course-draft", &draft_row, &draft_key).await?,
            json!(true)
        );
        assert_eq!(
            import_spreadsheet(&db, &customer, "course-draft", &draft_row, &draft_key).await?,
            json!(true)
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs run
    where run.template_id={} and run.organisation_id={}
      and not run.published and run.creation_origin='company' and run.archived_at is null
      and not exists (select 1 from public.jobs job where job.course_run_id=run.id)",
                q(&course_template_id),
                q(&company),
            ))
            .await?,
            "1",
        );

        let removable_request = random_uuid();
        let revocable = save(&db, &customer, &company, &template, &removable_request).await?;
        let revocable_run_id = revocable["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("revocable missing course_run_id"))?;
        let revocable_preview = rpc(
            &db,
            &customer,
            "deletion_preview",
            &format!("'course_run',{}", q(revocable_run_id)),
        )
        .await?;
        assert_eq!(revocable_preview["can_confirm"], true);
        let revocable_plan_id = revocable_preview["plan_id"]
            .as_str()
            .ok_or_else(|| QaError::new("revocable_preview missing plan_id"))?;

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()
    where user_id={} and organisation_id={}",
            q(&customer),
            q(&company),
        ))
        .await?;
        assert_rejected(
            rpc(
                &db,
                &customer,
                "deletion_confirm",
                &format!("{},{},'DELETE'", q(revocable_plan_id), q(&random_uuid())),
            )
            .await,
            "42501",
        );
        assert_rejected(
            save(&db, &customer, &company, &template, &removable_request).await,
            "42501",
        );
        assert_rejected(
            import_spreadsheet(&db, &customer, "course-draft", &draft_row, &random_uuid()).await,
            "42501",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs where id={}",
                q(revocable_run_id),
            ))
            .await?,
            "1",
        );

        Ok(())
    })
    .await
    .expect("db_company_course_json failed");
}
