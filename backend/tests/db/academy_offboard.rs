//! Ported from `scripts/academy-offboard-db-tests.mjs`.
//! Validate the portable export's native operator and export filter against a disposable migration replay.

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::{random_uuid, sha256_hex};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn resolve_academy_operator_bin() -> Result<PathBuf, QaError> {
    if let Ok(configured) = std::env::var("PORTAL_ACADEMY_OPERATOR_BIN")
        && !configured.trim().is_empty()
    {
        return Ok(PathBuf::from(configured));
    }

    let exe_name = if cfg!(windows) {
        "luminovia-academy.exe"
    } else {
        "luminovia-academy"
    };
    if let Ok(current) = std::env::current_exe() {
        for ancestor in current.ancestors().skip(1).take(6) {
            let candidate = ancestor.join(exe_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = Command::new("cargo")
        .args([
            "run",
            "--quiet",
            "--locked",
            "--manifest-path",
            manifest.to_string_lossy().as_ref(),
            "--features",
            "finance-db",
            "--bin",
            "luminovia-ops",
            "--",
            "--academy-operator-bin",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        return Err(QaError::new("Academy operator unavailable"));
    }
    let resolved = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if resolved.is_empty() {
        return Err(QaError::new("Academy operator unavailable"));
    }
    Ok(PathBuf::from(resolved))
}

fn operator(binary: &Path, mode: &str, input: Option<&str>) -> Result<String, QaError> {
    let mut cmd = Command::new(binary);
    cmd.arg(mode)
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| QaError::new("Academy operator unavailable"))?;
    if let Some(data) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin.write_all(data.as_bytes())?;
    }
    let out = child
        .wait_with_output()
        .map_err(|_| QaError::new("Academy operator unavailable"))?;
    let stdout = String::from_utf8(out.stdout)
        .map_err(|_| QaError::new("Academy operator output was not UTF-8"))?;
    if !out.status.success() {
        // Invalid metadata can leave partial frames, never a completed export.
        assert!(!stdout.split('\n').any(|line| line == "@complete"));
        return Err(QaError::new("Academy operator rejected snapshot"));
    }
    Ok(stdout)
}

// containerSql trims psql output. The filter requires a final newline and EOF.
fn filter(binary: &Path, facts: &str) -> Result<String, QaError> {
    let mut input = String::with_capacity(facts.len() + 1);
    input.push_str(facts);
    input.push('\n');
    let output = operator(binary, "--offboard-filter", Some(&input))?;
    assert!(output.ends_with("@complete\n"));
    Ok(output[..output.len() - 1].to_owned())
}

fn sections(output: &str) -> BTreeMap<String, Vec<Value>> {
    let mut result: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut key: Option<String> = None;
    for line in output.split('\n') {
        if let Some(k) = line.strip_prefix('@') {
            assert!(!result.contains_key(k), "duplicate section @{k}");
            result.insert(k.to_owned(), Vec::new());
            key = Some(k.to_owned());
        } else {
            let current = key.as_deref().expect("section header before row");
            let parsed: Value = serde_json::from_str(line).expect("valid JSON line");
            result.get_mut(current).unwrap().push(parsed);
        }
    }
    result
}

#[tokio::test]
async fn db_academy_offboard() {
    if !crate::qa::require_portal_test_mode("db_academy_offboard") {
        return;
    }

    with_default_test_database("academy_offboard", |db| async move {
        let binary = resolve_academy_operator_bin()?;
        let export_sql = operator(&binary, "--offboard-read", None)?;

        let instance = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let session = random_uuid();
        let admin = random_uuid();
        let participant = random_uuid();
        let unrelated = random_uuid();
        let share = random_uuid();
        let clean_file = random_uuid();
        let personal_file = random_uuid();
        let quarantine_file = random_uuid();
        let clean_version = random_uuid();
        let personal_version = random_uuid();
        let quarantine_version = random_uuid();
        let evidence_file = random_uuid();
        let evidence_version = random_uuid();
        let evidence_id = random_uuid();
        let cohort = random_uuid();
        let submission_document = random_uuid();
        let submission_version = random_uuid();
        let withdrawn_document = random_uuid();
        let withdrawn_version = random_uuid();
        let onsite_course = random_uuid();

        let roster = "%PDF-1.4\nFictional roster\x00\u{00ff}\n".as_bytes();
        let roster_hash = sha256_hex(roster);
        let edition = "customer-managed";
        let commit = "ab".repeat(20);
        let now = now_ms();
        let date = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = json!({
            "installation_id": instance,
            "edition": edition,
            "release_commit": commit,
            "issued_at": date(-30)?,
            "starts_at": date(-25)?,
            "expires_at": date(-7)?,
            "grace_until": date(-1)?,
            "modules": ["lms"],
            "limits": {
                "seat_count": 20,
                "storage_bytes": 20_000_000,
                "api_requests_per_minute": 60,
            },
        });

        let unprovisioned = db.psql(&export_sql).await?;
        assert_eq!(
            sections(&unprovisioned).get("metadata").map(Vec::as_slice),
            Some(&[][..])
        );
        let err = filter(&binary, &unprovisioned).expect_err("expected operator rejection");
        assert!(
            err.matches("operator rejected snapshot"),
            "unexpected error: {err}"
        );

        let clean_path = format!("{admin}/{clean_file}/{clean_version}");
        let personal_path = format!("{admin}/{personal_file}/{personal_version}");
        let quarantine_path = format!("{admin}/{quarantine_file}/{quarantine_version}");
        let evidence_path = format!("{admin}/{evidence_file}/{evidence_version}");
        let submission_path = format!("{participant}/{submission_document}/{submission_version}");
        let withdrawn_path = format!("{participant}/{withdrawn_document}/{withdrawn_version}");

        db.sql(&format!(
            "
    select private.provision_customer_installation({},{});
    select private.apply_verified_installation_licence({}::jsonb);
    alter table auth.users add encrypted_password text;
    insert into auth.users(id,email,email_confirmed_at,encrypted_password) values
      ({},'admin@example.invalid',now(),'fixture-password-hash'),
      ({},'learner@example.invalid',now(),'fixture-password-hash'),
      ({},'unrelated@example.invalid',now(),'fixture-password-hash');
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'participant'),({},'lecturer');
    insert into public.organisations(id,name) values({},'Fictional academy');
    insert into public.course_templates(id,title,syllabus)
      values({},'Practical fixture','Line 1 & Ä\nLine 2');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,venue)
      values({},{},{},'online','https://meeting.example.invalid/fictional-test'),
        ({},{},{},'onsite','Fictional classroom 3');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values({},{},now()-interval '24 hours',now()-interval '23 hours');
    insert into private.course_classes(id,organisation_id,name)
      values({},{},'Fictional group');
    insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
      values({},{},{},1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values({},{},'completed',{});
    insert into private.course_attendance(session_id,user_id,state,minutes,register_status,staff_note)
      values({},{},'attended',60,'present','fixture-staff-internal-note');
    insert into private.course_notebooks(run_id,user_id,body)
      values({},{},'fixture-private-notebook');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values
        ({},{},{},'personal','material','Shared.pdf','application/pdf',25,'clean',gen_random_uuid()),
        ({},{},{},'personal','material','Unshared.pdf','application/pdf',25,'clean',gen_random_uuid()),
        ({},{},{},'personal','material','Held.pdf','application/pdf',25,'quarantined',gen_random_uuid());
    insert into public.document_versions(
      id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status
    )
    values
      ({},{},{},gen_random_uuid(),1,{},'Shared.pdf','application/pdf',25,repeat('a',64),'clean'),
      ({},{},{},gen_random_uuid(),1,{},'Unshared.pdf','application/pdf',25,repeat('b',64),'clean'),
      ({},{},{},gen_random_uuid(),1,{},'Held.pdf','application/pdf',25,null,'quarantined');
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values({},{},{},'participants','material',{});
    insert into private.course_resources(run_id,version_id,audience,category,created_by,removed_at)
      values({},{},'participants','material',{},now());
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values({},{},{},'personal','material','Direct roster.pdf','application/pdf',{},'clean',gen_random_uuid());
    insert into public.document_versions(
      id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status,scanner_version
    ) values (
      {},{},{},gen_random_uuid(),1,
      {},'Direct roster.pdf','application/pdf',{},
      {},'clean','Luminovia file format validation v1'
    );
    update public.documents set current_version_id={} where id={};
    insert into private.academy_course_material_intake(version_id,run_id,release_commit,expected_sha256,purpose,session_id)
      values({},{},{},{},'attendance_evidence',{});
    insert into private.course_attendance_evidence(id,session_id,version_id,attached_by,source)
      values({},{},{},{},'academy_scan');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
    values
      ({},{},{},'personal','participant_submission','Private-lab.txt','text/plain',12,'clean',{}),
      ({},{},{},'personal','participant_submission','Withdrawn-lab.txt','text/plain',12,'clean',{});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
    values
      ({},{},{},{},1,{},'Private-lab.txt','text/plain',12,'clean',repeat('a',64),'Luminovia file format validation v1'),
      ({},{},{},{},1,{},'Withdrawn-lab.txt','text/plain',12,'clean',repeat('b',64),'Luminovia file format validation v1');
    update public.documents set current_version_id={} where id={};
    update public.documents set current_version_id={} where id={};
    insert into private.course_submissions(version_id, run_id, expected_sha256, withdrawn_at)
    values ({},{},repeat('a',64),null),({},{},repeat('b',64),now());
  ",
            q(&instance),
            q(edition),
            q(&terms.to_string()),
            q(&admin),
            q(&participant),
            q(&unrelated),
            q(&admin),
            q(&participant),
            q(&unrelated),
            q(&organisation),
            q(&template),
            q(&course),
            q(&template),
            q(&organisation),
            q(&onsite_course),
            q(&template),
            q(&organisation),
            q(&session),
            q(&course),
            q(&cohort),
            q(&organisation),
            q(&course),
            q(&organisation),
            q(&cohort),
            q(&course),
            q(&participant),
            q(&admin),
            q(&session),
            q(&participant),
            q(&course),
            q(&participant),
            q(&clean_file),
            q(&admin),
            q(&admin),
            q(&personal_file),
            q(&admin),
            q(&admin),
            q(&quarantine_file),
            q(&admin),
            q(&admin),
            q(&clean_version),
            q(&clean_file),
            q(&admin),
            q(&clean_path),
            q(&personal_version),
            q(&personal_file),
            q(&admin),
            q(&personal_path),
            q(&quarantine_version),
            q(&quarantine_file),
            q(&admin),
            q(&quarantine_path),
            q(&share),
            q(&course),
            q(&clean_version),
            q(&admin),
            q(&course),
            q(&personal_version),
            q(&admin),
            q(&evidence_file),
            q(&admin),
            q(&admin),
            roster.len(),
            q(&evidence_version),
            q(&evidence_file),
            q(&admin),
            q(&evidence_path),
            roster.len(),
            q(&roster_hash),
            q(&evidence_version),
            q(&evidence_file),
            q(&evidence_version),
            q(&course),
            q(&commit),
            q(&roster_hash),
            q(&session),
            q(&evidence_id),
            q(&session),
            q(&evidence_version),
            q(&admin),
            q(&submission_document),
            q(&participant),
            q(&participant),
            q(&random_uuid()),
            q(&withdrawn_document),
            q(&participant),
            q(&participant),
            q(&random_uuid()),
            q(&submission_version),
            q(&submission_document),
            q(&participant),
            q(&random_uuid()),
            q(&submission_path),
            q(&withdrawn_version),
            q(&withdrawn_document),
            q(&participant),
            q(&random_uuid()),
            q(&withdrawn_path),
            q(&submission_version),
            q(&submission_document),
            q(&withdrawn_version),
            q(&withdrawn_document),
            q(&submission_version),
            q(&course),
            q(&withdrawn_version),
            q(&course),
        ))
        .await?;

        assert_eq!(
            db.sql_json("select public.installation_capabilities()").await?["licence_status"],
            "expired"
        );
        let err = db
            .psql(&format!("set role authenticated;\n{export_sql}"))
            .await
            .expect_err("expected 42501");
        assert!(
            err.matches("42501") || err.matches("permission denied"),
            "unexpected error: {err}"
        );
        let err = db
            .psql(&format!("set role service_role;\n{export_sql}"))
            .await
            .expect_err("expected 42501");
        assert!(
            err.matches("42501") || err.matches("permission denied"),
            "unexpected error: {err}"
        );

        let operation = random_uuid();
        db.sql(&format!(
            "insert into private.deletion_operations(id,actor_id,request_id,plan_id,kind,target_id,scope,authority)
    values({},{},{},{},'document',{},
      jsonb_build_array(jsonb_build_object('table','public.documents','predicate',format('x.id=%L::uuid',{}))),'owner')",
            q(&operation),
            q(&admin),
            q(&random_uuid()),
            q(&random_uuid()),
            q(&clean_file),
            q(&clean_file),
        ))
        .await?;

        let pending = db.psql(&export_sql).await?;
        assert_eq!(sections(&pending)["metadata"][0]["pending"], true);
        let err = filter(&binary, &pending).expect_err("expected operator rejection");
        assert!(
            err.matches("operator rejected snapshot"),
            "unexpected error: {err}"
        );
        db.sql(&format!(
            "delete from private.deletion_operations where id={}",
            q(&operation)
        ))
        .await?;

        let facts = db.psql(&export_sql).await?;
        assert_eq!(sections(&facts)["metadata"][0]["pending"], false);
        let output = filter(&binary, &facts)?;
        let records = sections(&output);

        let metadata = &records["metadata"][0];
        assert!(metadata.as_object().unwrap().get("pending").is_none());
        assert_eq!(metadata["installation_id"], instance);
        assert_eq!(metadata["edition"], edition);
        assert_eq!(metadata["release"], commit);

        let participants: Vec<Value> = records["participants"]
            .iter()
            .map(|p| json!({ "id": p["id"], "email": p["email"] }))
            .collect();
        assert_eq!(
            participants,
            vec![json!({ "id": participant, "email": "learner@example.invalid" })]
        );

        let course_row = records["courses"]
            .iter()
            .find(|r| r["id"].as_str() == Some(&course))
            .expect("online course row");
        assert_eq!(course_row["venue"], "");
        let onsite_row = records["courses"]
            .iter()
            .find(|r| r["id"].as_str() == Some(&onsite_course))
            .expect("onsite course row");
        assert_eq!(onsite_row["venue"], "Fictional classroom 3");

        let templates: Vec<Value> = records["templates"]
            .iter()
            .map(|t| json!({ "id": t["id"], "syllabus": t["syllabus"] }))
            .collect();
        assert_eq!(
            templates,
            vec![json!({ "id": template, "syllabus": "Line 1 & Ä\nLine 2" })]
        );

        assert_eq!(records["enrolments"][0]["status"], "completed");
        assert_eq!(records["attendance"][0]["session_id"], session);
        assert_eq!(records["classes"][0]["id"], cohort);
        assert_eq!(records["class_assignments"][0]["class_id"], cohort);

        let file_ids: BTreeSet<String> = records["files"]
            .iter()
            .map(|f| f["id"].as_str().unwrap().to_owned())
            .collect();
        let expected_files: BTreeSet<String> =
            [clean_version.clone(), evidence_version.clone(), submission_version.clone()]
                .into_iter()
                .collect();
        assert_eq!(file_ids, expected_files);

        let evidence = &records["attendance_evidence"][0];
        assert_eq!(evidence["id"], evidence_id);
        assert_eq!(evidence["version_id"], evidence_version);
        assert!(evidence["resource_id"].is_null());
        assert_eq!(evidence["source"], "academy_scan");

        let direct_file = records["files"]
            .iter()
            .find(|f| f["id"].as_str() == Some(&evidence_version))
            .expect("direct evidence file");
        assert_eq!(direct_file["sha256"], roster_hash);
        assert_eq!(direct_file["size_bytes"], roster.len() as u64);

        let file_links = &records["file_links"];
        assert_eq!(file_links.len(), 2);
        assert!(
            file_links
                .iter()
                .find(|l| l["version_id"].as_str() == Some(&clean_version))
                .expect("clean file link")["removed_at"]
                .is_null()
        );
        assert!(
            !file_links
                .iter()
                .find(|l| l["version_id"].as_str() == Some(&personal_version))
                .expect("personal file link")["removed_at"]
                .is_null()
        );

        let submission_links: Vec<Value> = records["course_submission_links"]
            .iter()
            .map(|l| {
                json!({
                    "run_id": l["run_id"],
                    "owner_id": l["owner_id"],
                    "version_id": l["version_id"],
                })
            })
            .collect();
        assert_eq!(
            submission_links,
            vec![json!({
                "run_id": course,
                "owner_id": participant,
                "version_id": submission_version,
            })]
        );
        assert!(records["complete"].is_empty());

        for excluded in [
            "https://meeting.example.invalid/fictional-test",
            "fixture-password-hash",
            "fixture-private-notebook",
            "fixture-staff-internal-note",
            "Unshared.pdf",
            "Held.pdf",
            "Withdrawn-lab.txt",
            "admin@example.invalid",
            "unrelated@example.invalid",
        ] {
            assert!(
                !output.contains(excluded),
                "output unexpectedly contained {excluded}"
            );
        }

        assert_eq!(
            db.sql("select count(*) from public.document_versions").await?,
            "6"
        );
        println!(
            "PASS expired Academy retains a database-operator export of scoped records and approved files"
        );
        Ok(())
    })
    .await
    .expect("db_academy_offboard failed");
}
