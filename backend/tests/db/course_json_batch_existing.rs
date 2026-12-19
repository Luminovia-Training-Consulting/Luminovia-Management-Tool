//! Ported from `scripts/course-json-batch-existing-db-tests.mjs`.
//! Check exact, paged-import duplicate discovery in an isolated database.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::format_utc_millis,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

async fn query_existing(db: &TestDatabase, who: &str, items: &Value) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.course_json_batch_existing({}::jsonb);",
            q(&items.to_string()),
        ),
    )
    .await
}

async fn import_batch_item(
    db: &TestDatabase,
    who: &str,
    key: &str,
    org: &str,
    payload: &Value,
    copy: bool,
    client: bool,
) -> Result<Value, QaError> {
    let prefix = if client { "company_" } else { "" };
    let extra_arg = if client { "" } else { "false," };
    db.actor_json(
        who,
        &format!(
            "select public.{prefix}import_course_json_batch_item(
        {},{},{}::jsonb,{extra_arg}{copy});",
            q(key),
            q(org),
            q(&payload.to_string()),
        ),
    )
    .await
}

fn with_field(base: &Value, field: &str, value: Value) -> Value {
    let mut clone = base.clone();
    clone[field] = value;
    clone
}

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let ts: jiff::Timestamp = raw
        .parse()
        .map_err(|err| QaError::new(format!("Invalid timestamp {raw}: {err}")))?;
    format_utc_millis((ts.as_nanosecond() / 1_000_000) as i64)
}

#[tokio::test]
async fn db_course_json_batch_existing() {
    if !qa::require_portal_test_mode("db_course_json_batch_existing") {
        return;
    }

    with_default_test_database("course_batch_existing", |db| async move {
        let manager = random_uuid();
        let company = random_uuid();
        let lecturer = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let other_template = random_uuid();
        let imported = random_uuid();
        let parallel = random_uuid();
        let elsewhere = random_uuid();
        let job = random_uuid();
        let request = random_uuid();

        let title = "Fictional imported block";
        let sessions = json!([
            {"starts_at": "2029-03-26T09:00:00+02:00", "ends_at": "2029-03-26T12:00:00+02:00"},
            {"starts_at": "2029-03-27T09:00:00+02:00", "ends_at": "2029-03-27T12:00:00+02:00"},
        ]);
        let sessions_json = sessions.to_string();

        db.sql(&format!(
            "insert into auth.users(id,email_confirmed_at) values ({},now()),({},now()),({},now());
      insert into public.user_roles(user_id,role) values ({},'management'),({},'client'),({},'lecturer');
      insert into public.organisations(id,name) values ({},'Fictional first company'),({},'Fictional second company');
      insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});
      insert into public.course_templates(id,title,owner_organisation_id) values ({},{},{}),({},{},{});
      insert into public.course_runs(id,template_id,organisation_id) values ({},{},{}),({},{},{}),({},{},{});
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      select ids.id, slots.starts_at, slots.ends_at from unnest(array[{}::uuid,{}::uuid,{}::uuid]) ids(id)
        cross join jsonb_to_recordset({}::jsonb) slots(starts_at timestamptz,ends_at timestamptz);
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,amount,total_amount,currency,rate_unit,terms)
        values ({},{},{},'Fictional first company','online',500,500,'EUR','fixed_total','Fictional terms');
      insert into public.job_sessions(job_id,starts_at,ends_at)
        select {}, starts_at,ends_at from jsonb_to_recordset({}::jsonb) slots(starts_at timestamptz,ends_at timestamptz);
      insert into private.client_course_requests(id,organisation_id,requested_by,client_id,payload,creation_options)
        values ({},{},{},gen_random_uuid(),{}::jsonb,'{{}}');",
            q(&manager),
            q(&company),
            q(&lecturer),
            q(&manager),
            q(&company),
            q(&lecturer),
            q(&org),
            q(&other_org),
            q(&company),
            q(&org),
            q(&template),
            q(title),
            q(&org),
            q(&other_template),
            q(title),
            q(&other_org),
            q(&imported),
            q(&template),
            q(&org),
            q(&parallel),
            q(&template),
            q(&org),
            q(&elsewhere),
            q(&other_template),
            q(&other_org),
            q(&imported),
            q(&parallel),
            q(&elsewhere),
            q(&sessions_json),
            q(&job),
            q(&imported),
            q(title),
            q(&job),
            q(&sessions_json),
            q(&request),
            q(&org),
            q(&company),
            q(&json!({"title": title, "sessions": sessions}).to_string()),
        ))
        .await?;
        let doc_id = random_uuid();
        let ver_id = random_uuid();
        let client_id = random_uuid();
        let digest = "a".repeat(64);
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values ({0},{1},{1},'personal','organisation_contract','Fictional company agreement.pdf','application/pdf',1,'clean',{2});
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version) values ({3},{0},{1},{2},1,{4},'Fictional company agreement.pdf','application/pdf',1,'clean',{5},'Luminovia file format validation v1');
             update public.documents set current_version_id={3} where id={0};
             insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at) values ({0},{3},{6},{5},clock_timestamp());",
            q(&doc_id),
            q(&company),
            q(&client_id),
            q(&ver_id),
            q(&format!("{company}/{ver_id}")),
            q(&digest),
            q(&org),
        ))
        .await?;

        let reversed_sessions = json!([sessions[1], sessions[0]]);
        let run = json!({
            "key": "1:course_run",
            "kind": "course_run",
            "organisation_id": org,
            "title": title.to_uppercase(),
            "sessions": reversed_sessions,
        });
        let mut offer = run.clone();
        offer["key"] = json!("1:job");
        offer["kind"] = json!("job");

        let mut source = run.clone();
        source["key"] = json!("2:course_template");
        source["kind"] = json!("course_template");
        source["sessions"] = json!([]);

        let staff = query_existing(&db, &manager, &json!([run, offer, source])).await?;
        let mut expected_run_ids = [imported.as_str(), parallel.as_str()];
        expected_run_ids.sort();
        let staff_run_ids: Vec<&str> = staff["1:course_run"]
            .as_array()
            .expect("1:course_run array")
            .iter()
            .map(|entry| entry["id"].as_str().expect("id"))
            .collect();
        assert_eq!(staff_run_ids, expected_run_ids);
        assert_eq!(
            staff["1:job"],
            json!([{"id": job, "label": title, "kind": "job"}])
        );
        assert_eq!(
            staff["2:course_template"],
            json!([{"id": template, "label": title, "kind": "course_template"}])
        );

        let other_org_run = with_field(&run, "organisation_id", json!(other_org));
        let other_org_resp = query_existing(&db, &manager, &json!([other_org_run])).await?;
        assert_eq!(
            other_org_resp["1:course_run"],
            json!([{"id": elsewhere, "label": title, "kind": "course_run"}])
        );

        let own_company = query_existing(&db, &company, &json!([run, offer, source])).await?;
        assert_eq!(
            own_company["1:course_run"]
                .as_array()
                .expect("1:course_run array")
                .len(),
            2
        );
        assert!(
            own_company["1:job"]
                .as_array()
                .expect("1:job array")
                .iter()
                .any(|item| item["id"] == request && item["kind"] == "client_request")
        );
        assert_eq!(own_company["2:course_template"][0]["id"], template);

        assert_rejects_code(
            query_existing(&db, &company, &json!([other_org_run])).await,
            "42501",
        );
        assert_rejects_code(
            query_existing(&db, &lecturer, &json!([run])).await,
            "42501",
        );

        let unmatched = with_field(&run, "sessions", json!([sessions[0]]));
        assert_eq!(
            query_existing(&db, &manager, &json!([unmatched])).await?,
            json!({"1:course_run": []})
        );

        let equivalent_sessions: Vec<Value> = sessions
            .as_array()
            .expect("sessions array")
            .iter()
            .map(|slot| {
                Ok(json!({
                    "starts_at": to_utc_iso_millis(slot["starts_at"].as_str().expect("starts_at"))?,
                    "ends_at": to_utc_iso_millis(slot["ends_at"].as_str().expect("ends_at"))?,
                }))
            })
            .collect::<Result<Vec<_>, QaError>>()?;
        let equivalent = with_field(&run, "sessions", Value::Array(equivalent_sessions));
        assert_eq!(
            query_existing(&db, &manager, &json!([equivalent])).await?["1:course_run"],
            staff["1:course_run"]
        );

        assert_rejects_code(
            query_existing(&db, &manager, &json!([run, run])).await,
            "22023",
        );
        let mut naive_slot = sessions[0].clone();
        naive_slot["starts_at"] = json!("2029-03-26T09:00:00");
        assert_rejects_code(
            query_existing(
                &db,
                &manager,
                &json!([with_field(&run, "sessions", json!([naive_slot]))]),
            )
            .await,
            "22023",
        );
        let too_many: Vec<Value> = (0..241)
            .map(|i| with_field(&run, "key", json!(format!("item-{i}"))))
            .collect();
        assert_rejects_code(
            query_existing(&db, &manager, &Value::Array(too_many)).await,
            "22023",
        );

        let single_run_lit = q(&json!([run]).to_string());
        assert_rejects_code(
            db.actor(
                &manager,
                &format!(
                    "set local request.method='GET';
        select public.course_json_batch_existing({single_run_lit}::jsonb);"
                ),
            )
            .await,
            "PT405",
        );
        assert_eq!(
            db.actor_json(
                &manager,
                &format!(
                    "set local request.method='POST';
        select public.course_json_batch_existing({single_run_lit}::jsonb);"
                ),
            )
            .await?,
            json!({"1:course_run": staff["1:course_run"]})
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.course_json_batch_existing(jsonb)','EXECUTE')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS Batch preview matches complete schedules and retains parallel groups while enforcing current company/role isolation"
        );

        let new_package = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": {"title": "Fictional concurrent batch", "description": "A reviewed new course"},
            "run": {"time_zone": "Europe/Berlin", "delivery_type": "online", "sessions": sessions},
            "materials": [],
        });
        let manager_key = random_uuid();
        let company_key = random_uuid();

        let (manager_outcome, company_outcome) = tokio::join!(
            import_batch_item(&db, &manager, &manager_key, &org, &new_package, false, false),
            import_batch_item(&db, &company, &company_key, &org, &new_package, false, true),
        );

        let (preferred, committed_value, rejected_err) = match (manager_outcome, company_outcome) {
            (Ok(val), Err(err)) => (true, val, err),
            (Err(err), Ok(val)) => (false, val, err),
            (Ok(_), Ok(_)) => panic!("expected exactly one committed concurrent import, got two"),
            (Err(e1), Err(e2)) => {
                panic!("expected one committed concurrent import, got two errors: {e1}; {e2}")
            }
        };
        let rejected_msg = rejected_err.to_string();
        let pt409_idx = rejected_msg
            .find("PT409")
            .unwrap_or_else(|| panic!("expected PT409 in rejection, got: {rejected_msg}"));
        assert!(
            rejected_msg[pt409_idx..].contains("course_json_existing_match"),
            "expected PT409.*course_json_existing_match, got: {rejected_msg}"
        );

        let retried = import_batch_item(
            &db,
            if preferred { &manager } else { &company },
            if preferred {
                &manager_key
            } else {
                &company_key
            },
            &org,
            &new_package,
            false,
            !preferred,
        )
        .await?;
        assert_eq!(retried, committed_value);

        let copy = import_batch_item(
            &db,
            &manager,
            &random_uuid(),
            &org,
            &new_package,
            true,
            false,
        )
        .await?;
        assert_ne!(copy["course_run_id"], committed_value["course_run_id"]);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs run join public.course_templates template on template.id=run.template_id
        where template.title='Fictional concurrent batch' and run.organisation_id={}",
                q(&org),
            ))
            .await?,
            "2"
        );
        assert_rejects_code(
            import_batch_item(
                &db,
                &lecturer,
                &random_uuid(),
                &org,
                &new_package,
                true,
                false,
            )
            .await,
            "42501",
        );
        println!(
            "PASS Concurrent guarded import creates one record, exact retries replay, and a reviewed additional copy requires a positive choice"
        );

        Ok(())
    })
    .await
    .expect("db_course_json_batch_existing failed");
}
