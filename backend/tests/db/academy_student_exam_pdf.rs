//! Ported from `scripts/academy-student-exam-pdf-db-tests.mjs`.
//! Confirms the licensed exam decision while both editions keep retained PDFs private.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, sha256_hex};

const ENDPOINT: &str = "set_course_exam_required";
const OPTIONS_PATH: &str = "academy_student_exam_pdf_options";
const RESERVE_NAME: &str = "reserve_academy_student_exam_pdf";
const STATUS_NAME: &str = "academy_course_material_status";
const SCAN_NAME: &str = "academy_course_material_scan";

fn gate(name: &str, method: &str) -> String {
    format!(
        "set local request.path={};set local request.method={};select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
    )
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

fn validate_academy_response(name: &str, value: Value) -> Result<Value, QaError> {
    ContractValidator::academy().validate_rpc_response(name, 200, &value)?;
    Ok(value)
}

struct HandlerRequest {
    headers: BTreeMap<String, String>,
    body: Value,
}

struct HandlerResponse {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl HandlerResponse {
    fn json_response(status: u16, extra_headers: &[(&str, &str)], payload: Value) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_owned(), "application/json".to_owned());
        for (k, v) in extra_headers {
            headers.insert(k.to_ascii_lowercase(), (*v).to_owned());
        }
        Self {
            status,
            headers,
            body: serde_json::to_vec(&payload).expect("serialize JSON response"),
        }
    }

    fn json_body(&self) -> Value {
        serde_json::from_slice(&self.body).expect("parse JSON response body")
    }
}

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Local test harness mirroring `backend/src/bin/worker/document_http.rs` pre/post-download rechecks.
async fn run_course_document_handler<Auth, Rpc, Download>(
    origins: &[&str],
    authenticate: Auth,
    rpc: Rpc,
    download: Download,
    request: HandlerRequest,
) -> Result<HandlerResponse, QaError>
where
    Auth: FnOnce(String) -> BoxFuture<'static, bool>,
    Rpc: Fn(String, String, Value) -> BoxFuture<'static, Result<Value, QaError>>,
    Download: FnOnce(String) -> BoxFuture<'static, Result<Vec<u8>, QaError>>,
{
    let allowed: BTreeSet<&str> = origins.iter().copied().collect();
    let origin = request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("origin"))
        .map(|(_, v)| v.as_str());
    let Some(origin) = origin.filter(|o| allowed.contains(*o)) else {
        return Ok(HandlerResponse::json_response(
            403,
            &[],
            json!({ "error": "origin_not_allowed" }),
        ));
    };
    let _ = origin;
    let auth = request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let token = auth.strip_prefix("Bearer ").unwrap_or("");
    if token.is_empty() || !authenticate(token.to_owned()).await {
        return Ok(HandlerResponse::json_response(
            401,
            &[],
            json!({ "error": "authentication_required" }),
        ));
    }
    let args = json!({
        "p_id": request.body["id"],
        "p_kind": request.body["kind"],
    });
    let before = match rpc(
        token.to_owned(),
        "course_document_access".to_owned(),
        args.clone(),
    )
    .await
    {
        Ok(data) if !data.is_null() => data,
        _ => {
            return Ok(HandlerResponse::json_response(
                403,
                &[],
                json!({ "error": "permission_required" }),
            ));
        }
    };
    let before_path = before["object_path"]
        .as_str()
        .ok_or_else(|| QaError::new("missing object_path in before response"))?
        .to_owned();
    let bytes = download(before_path.clone()).await?;
    let after = match rpc(token.to_owned(), "course_document_access".to_owned(), args).await {
        Ok(data) if !data.is_null() => data,
        _ => {
            return Ok(HandlerResponse::json_response(
                403,
                &[("Cache-Control", "no-store")],
                json!({ "error": "document_changed_or_revoked" }),
            ));
        }
    };
    if after["object_path"] != before["object_path"] || after["sha256"] != before["sha256"] {
        return Ok(HandlerResponse::json_response(
            403,
            &[("Cache-Control", "no-store")],
            json!({ "error": "document_changed_or_revoked" }),
        ));
    }
    let mut headers = BTreeMap::new();
    headers.insert("cache-control".to_owned(), "no-store".to_owned());
    headers.insert(
        "content-type".to_owned(),
        before["mime_type"]
            .as_str()
            .unwrap_or("application/octet-stream")
            .to_owned(),
    );
    headers.insert(
        "content-disposition".to_owned(),
        format!(
            "attachment; filename=\"{}\"",
            before["name"].as_str().unwrap_or("")
        ),
    );
    Ok(HandlerResponse {
        status: 200,
        headers,
        body: bytes,
    })
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition = edition.to_owned();
    with_default_test_database("academy_student_exam_pdf", move |db: Arc<TestDatabase>| async move {
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let client = random_uuid();
        let stranger = random_uuid();
        let learner = random_uuid();
        let outside = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let consent = random_uuid();
        let document = random_uuid();
        let answer = random_uuid();
        let paper = random_uuid();
        let answer_share = random_uuid();
        let paper_share = random_uuid();

        let key = AcademyKeyPair::generate()?;
        let now = now_ms();
        let date = |offset: i64| format_utc_millis(now + offset * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.clone(),
            release_commit: "ab".repeat(20),
            issued_at: date(-8)?,
            starts_at: date(-5)?,
            expires_at: date(20)?,
            grace_until: date(25)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 15,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 60,
            },
        };
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: sign_academy_licence(&terms, &key.signing_key)?,
                public_key: key.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        let users = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&client, "client"),
            (&stranger, "client"),
            (&learner, "participant"),
            (&outside, "lecturer"),
        ];
        let auth_values = users
            .iter()
            .map(|(id, _)| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {auth_values};
      insert into public.user_roles(user_id,role) values
      {role_values};
      insert into public.organisations(id,name) values
        ({org},'Fictional Academy'),({other_org},'Fictional Other Academy');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values({client},{org}),({stranger},{other_org});
      insert into public.course_templates(id,title) values({template},'Fictional exam course');
      insert into public.course_runs(id,template_id,organisation_id) values
        ({run},{template},{org}),({other_run},{template},{other_org});
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        ({run},now()+interval '1 day',now()+interval '25 hours');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {consent},{org},{manager},{req_id},luminovia_user_id,id,'accepted',now()+interval '2 days'
        from public.profiles where id={learner};
      insert into private.company_participant_memberships
        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values({org},{learner},'active',{consent},{manager},now());
      insert into public.course_enrolments(course_run_id,user_id,enrolled_by,status)
        values({run},{learner},{manager},'enrolled');
      insert into public.documents (id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values({document},{teacher},{teacher},'personal','material','fixture.pdf','application/pdf',24,'clean',{doc_client});
      insert into public.document_versions
        (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values ({answer},{document},{teacher},{ans_client},1,'fictional/answer.pdf','fictional answer key.pdf','application/pdf',24,'clean',{sha_a}),
          ({paper},{document},{teacher},{pap_client},2,'fictional/paper.pdf','fictional student paper.pdf','application/pdf',24,'clean',{sha_b});
      insert into private.course_exam_documents(id,run_id,version_id,audience,created_by)
        values({answer_share},{run},{answer},'exam_staff',{teacher}),
          ({paper_share},{run},{paper},'students',{teacher});",
            org = q(&org),
            other_org = q(&other_org),
            client = q(&client),
            stranger = q(&stranger),
            template = q(&template),
            run = q(&run),
            other_run = q(&other_run),
            consent = q(&consent),
            manager = q(&manager),
            req_id = q(&random_uuid()),
            learner = q(&learner),
            document = q(&document),
            teacher = q(&teacher),
            doc_client = q(&random_uuid()),
            answer = q(&answer),
            ans_client = q(&random_uuid()),
            sha_a = q(&"a".repeat(64)),
            paper = q(&paper),
            pap_client = q(&random_uuid()),
            sha_b = q(&"b".repeat(64)),
            answer_share = q(&answer_share),
            paper_share = q(&paper_share),
        ))
        .await?;

        let workspace = |who: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let raw = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.course_workspace({})",
                            gate("course_workspace", "GET"),
                            q(&course)
                        ),
                    )
                    .await?;
                validate_academy_response("course_workspace", raw)
            }
        };
        let set = |who: &str, required: bool, previous: i64, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let raw = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.set_course_exam_required({},{required},{previous})",
                            gate(ENDPOINT, "POST"),
                            q(&course)
                        ),
                    )
                    .await?;
                validate_academy_response(ENDPOINT, raw)
            }
        };
        let set_profile = |enabled: bool, release: &str| {
            let db = db.clone();
            let installation = installation.clone();
            let release = release.to_owned();
            async move {
                db.sql(&format!(
                    "select private.configure_academy_course_access({},{},{enabled})",
                    q(&installation),
                    q(&release)
                ))
                .await
            }
        };
        let terms_json = serde_json::to_value(&terms)?;
        let renew = |change: Value| {
            let db = db.clone();
            let mut merged = terms_json.clone();
            if let (Some(dst), Some(src)) = (merged.as_object_mut(), change.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
            async move {
                let serialized = serde_json::to_string(&merged)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&serialized)
                ))
                .await
            }
        };
        let projection = |required: bool, version: Option<i64>, can_edit: bool| {
            json!({
                "required": required,
                "version": version,
                "can_edit": can_edit,
                "documents": [],
            })
        };

        set_profile(true, &terms.release_commit).await?;
        db.actor(
            &manager,
            &format!(
                "{}select public.academy_assign_course_instructor({},{},{})",
                gate("academy_assign_course_instructor", "POST"),
                q(&run),
                q(&teacher),
                q(&random_uuid())
            ),
        )
        .await?;

        let list = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let raw = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.academy_student_exam_pdf_options({})",
                            gate(OPTIONS_PATH, "POST"),
                            q(&run)
                        ),
                    )
                    .await?;
                validate_academy_response(OPTIONS_PATH, raw)
            }
        };
        let share = |who: &str, version_id: &str, audience: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let version_id = version_id.to_owned();
            let audience = audience.to_owned();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.share_course_exam_pdf({},{},{})",
                            gate("share_course_exam_pdf", "POST"),
                            q(&run),
                            q(&version_id),
                            q(&audience)
                        ),
                    )
                    .await?;
                validate_academy_response("share_course_exam_pdf", Value::String(raw.clone()))?;
                Ok::<String, QaError>(raw)
            }
        };
        let facts = |who: &str, share_id: &str, kind: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let share_id = share_id.to_owned();
            let kind = kind.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_document_access({},{})",
                        gate("course_document_access", "POST"),
                        q(&kind),
                        q(&share_id)
                    ),
                )
                .await
            }
        };

        let bytes = b"%PDF-1.7 fictional scanned student paper";
        let digest = sha256_hex(bytes);
        let object_path = "fictional/student-exact-v1.pdf";
        let own = random_uuid();
        let version = random_uuid();
        let latest = random_uuid();
        let company_doc = random_uuid();
        let company_version = random_uuid();
        let generic_share = random_uuid();
        let unsafe_share = random_uuid();
        let scanner = "Luminovia file format validation v1";

        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values({own},{teacher},{teacher},'personal','material','latest.pdf','application/pdf',32,'clean',{c1}),
        ({company_doc},{client},{client},'personal','material','company.pdf','application/pdf',32,'clean',{c2});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
      values({version},{own},{teacher},{c3},1,{object_path},'exact first paper.pdf','application/pdf',{len},'clean',{digest},{scanner}),
        ({latest},{own},{teacher},{c4},2,'fictional/latest.pdf','latest.pdf','application/pdf',32,'clean',{sha_c},{scanner}),
        ({company_version},{company_doc},{client},{c5},1,'fictional/company.pdf','company.pdf','application/pdf',32,'clean',{sha_d},{scanner});
      update public.documents set current_version_id={latest} where id={own};
      update public.document_versions set scanner_version={scanner} where id={answer};
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
        values({generic_share},{run},{latest},'participants','material',{teacher});
      -- A conflicting historical link predating the dedicated exam fence.
      alter table private.course_resources disable trigger guard_course_dedicated_document;
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
        values({unsafe_share},{run},{answer},'participants','material',{teacher});
      alter table private.course_resources enable trigger guard_course_dedicated_document;",
            own = q(&own),
            teacher = q(&teacher),
            c1 = q(&random_uuid()),
            company_doc = q(&company_doc),
            client = q(&client),
            c2 = q(&random_uuid()),
            version = q(&version),
            c3 = q(&random_uuid()),
            object_path = q(object_path),
            len = bytes.len(),
            digest = q(&digest),
            scanner = q(scanner),
            latest = q(&latest),
            c4 = q(&random_uuid()),
            sha_c = q(&"c".repeat(64)),
            company_version = q(&company_version),
            c5 = q(&random_uuid()),
            sha_d = q(&"d".repeat(64)),
            answer = q(&answer),
            generic_share = q(&generic_share),
            run = q(&run),
            unsafe_share = q(&unsafe_share),
        ))
        .await?;

        let reserve = |who: &str,
                       key_opt: Option<&str>,
                       course: &str,
                       sha: &str,
                       name: &str,
                       reserve_endpoint: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let key_val = key_opt.map(str::to_owned).unwrap_or_else(random_uuid);
            let course = course.to_owned();
            let sha = sha.to_owned();
            let name = name.to_owned();
            let reserve_endpoint = reserve_endpoint.to_owned();
            let len = bytes.len();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.{reserve_endpoint}({},{},{len},{},{})",
                        gate(&reserve_endpoint, "POST"),
                        q(&course),
                        q(&name),
                        q(&key_val),
                        q(&sha)
                    ),
                )
                .await
            }
        };
        let reserve_key = |who: &str, key_opt: Option<&str>, course: &str| {
            reserve(
                who,
                key_opt,
                course,
                &digest,
                "Staff-only marking guide.pdf",
                "reserve_academy_answer_key_pdf",
            )
        };
        let withdraw = |who: &str, publication: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let publication = publication.to_owned();
            let course = course.to_owned();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{}select public.remove_course_exam_pdf({},{})",
                        gate("remove_course_exam_pdf", "POST"),
                        q(&course),
                        q(&publication)
                    ),
                )
                .await
            }
        };
        let release_teacher = |released: bool| {
            let db = db.clone();
            let run = run.clone();
            let teacher = teacher.clone();
            async move {
                db.sql(&format!(
                    "update private.academy_course_instructors set released_at={} where course_id={} and instructor_id={}",
                    if released { "now()" } else { "null" },
                    q(&run),
                    q(&teacher)
                ))
                .await
            }
        };
        let upload_status = |who: &str, file: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let course = run.clone();
            let doc_id = file["document_id"]
                .as_str()
                .expect("document_id")
                .to_owned();
            let ver_id = file["version_id"].as_str().expect("version_id").to_owned();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.academy_course_material_status({},{},{})",
                            gate(STATUS_NAME, "POST"),
                            q(&course),
                            q(&doc_id),
                            q(&ver_id)
                        ),
                    )
                    .await?;
                if raw.trim().is_empty() {
                    Ok::<Option<Value>, QaError>(None)
                } else {
                    Ok(Some(serde_json::from_str(&raw)?))
                }
            }
        };
        let scanner_call = |file: &Value,
                            action: &str,
                            lease: Option<&str>,
                            sha: Option<&str>,
                            receipt: Option<&str>| {
            let doc_id = file["document_id"].as_str().expect("document_id");
            let ver_id = file["version_id"].as_str().expect("version_id");
            let args = [
                Some(doc_id),
                Some(ver_id),
                Some(action),
                lease,
                sha,
                receipt,
            ]
            .into_iter()
            .map(|v| match v {
                None => "null".to_owned(),
                Some(s) => q(s),
            })
            .collect::<Vec<_>>()
            .join(",");
            format!("select public.academy_course_material_scan({args})")
        };
        let worker = |file: &Value,
                      action: &str,
                      lease: Option<&str>,
                      sha: Option<&str>,
                      receipt: Option<&str>| {
            let db = db.clone();
            let stmt = format!(
                "begin;set local role service_role;{}{};commit;",
                gate(SCAN_NAME, "POST"),
                scanner_call(file, action, lease, sha, receipt)
            );
            async move { db.sql(&stmt).await }
        };
        let material_share = |who: &str, file: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver_id = file["version_id"].as_str().expect("version_id").to_owned();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{}select public.academy_course_material_action({},'resource_share',{},'participants','material')",
                        gate("academy_course_material_action", "POST"),
                        q(&run),
                        q(&ver_id)
                    ),
                )
                .await
            }
        };

        assert_rejects(list(&teacher).await, "42501");
        assert_rejects(share(&teacher, &version, "students").await, "42501");
        assert_rejects(
            reserve(&teacher, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await,
            "42501",
        );
        assert_rejects(reserve_key(&teacher, None, &run).await, "42501");
        set(&teacher, true, 0, &run).await?;
        assert_eq!(list(&teacher).await?, json!([]));
        let client_list = list(&client).await?;
        let client_ids: Vec<&str> = client_list
            .as_array()
            .expect("client options array")
            .iter()
            .map(|e| e["id"].as_str().expect("option id"))
            .collect();
        assert_eq!(client_ids, vec![company_version.as_str()]);
        assert_rejects(share(&teacher, &version, "students").await, "42501");
        assert_rejects(share(&teacher, &answer, "students").await, "42501");
        assert_rejects(share(&teacher, &paper, "students").await, "42501");
        assert_rejects(share(&client, &version, "students").await, "42501");
        assert_rejects(share(&learner, &version, "students").await, "42501");
        assert_rejects(list(&learner).await, "42501");
        assert_rejects(list(&outside).await, "42501");
        assert_rejects(facts(&learner, &unsafe_share, "resource").await, "42501");
        assert!(
            !workspace(&learner, &run)
                .await?
                .to_string()
                .contains("fictional answer key")
        );
        assert_rejects(facts(&teacher, &answer_share, "exam").await, "42501");
        assert_rejects(facts(&learner, &paper_share, "exam").await, "42501");
        db.sql(&format!(
            "update private.course_resources set removed_at=now() where id={}",
            q(&generic_share)
        ))
        .await?;
        let teacher_list = list(&teacher).await?;
        let teacher_ids: BTreeSet<&str> = teacher_list
            .as_array()
            .expect("teacher options array")
            .iter()
            .map(|e| e["id"].as_str().expect("option id"))
            .collect();
        assert_eq!(
            teacher_ids,
            BTreeSet::from([version.as_str(), latest.as_str()])
        );
        assert_rejects(share(&teacher, &version, "exam_staff").await, "42501");
        assert_rejects(share(&teacher, &version, "students").await, "42501");
        // Represent an existing publication migrated from before timed exams.
        db.sql(&format!(
            "update private.course_exam_settings set allow_untimed_papers=true where run_id={}",
            q(&run)
        ))
        .await?;
        let published = share(&teacher, &version, "students").await?;
        assert_eq!(share(&teacher, &version, "students").await?, published);
        let company_legacy_share = share(&client, &company_version, "students").await?;
        assert!(!company_legacy_share.is_empty());
        assert_rejects(share(&stranger, &version, "students").await, "42501");
        let teacher_ids_after: Vec<String> = list(&teacher)
            .await?
            .as_array()
            .expect("teacher options array")
            .iter()
            .map(|e| e["id"].as_str().expect("option id").to_owned())
            .collect();
        assert_eq!(teacher_ids_after, vec![latest.clone()]);
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}select public.academy_course_material_action({},'resource_share',{},'participants','material')",
                    gate("academy_course_material_action", "POST"),
                    q(&run),
                    q(&latest)
                ),
            )
            .await,
            "42501",
        );
        assert_rejects(facts(&learner, &published, "resource").await, "42501");
        assert_rejects(facts(&outside, &published, "exam").await, "42501");
        assert_eq!(
            facts(&learner, &published, "exam").await?,
            json!({
                "id": version,
                "document_id": own,
                "name": "exact first paper.pdf",
                "mime_type": "application/pdf",
                "object_path": object_path,
                "sha256": digest,
            })
        );
        assert_eq!(
            workspace(&learner, &run).await?["exams"]["documents"]
                .as_array()
                .expect("exams documents")
                .iter()
                .find(|entry| entry["id"].as_str() == Some(published.as_str()))
                .expect("published entry")["version_id"],
            version
        );
        let learner_ws_str = workspace(&learner, &run).await?.to_string();
        assert!(!learner_ws_str.contains("latest.pdf"));
        assert!(!learner_ws_str.contains("fictional answer key"));

        // Scoped intake uses the same immutable native worker and clean-version lease.
        for who in [&learner, &stranger, &outside] {
            assert_rejects(
                reserve(who, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await,
                "42501",
            );
        }
        assert_rejects(
            reserve(&client, None, &other_run, &digest, "fresh paper.pdf", RESERVE_NAME).await,
            "42501",
        );
        assert_rejects(
            reserve(&teacher, None, &run, &digest, "exam.txt", RESERVE_NAME).await,
            "22023",
        );
        assert_rejects(db.actor(&teacher, &gate(RESERVE_NAME, "GET")).await, "42501");
        let upload_key = random_uuid();
        let new_paper = reserve(
            &teacher,
            Some(&upload_key),
            &run,
            &digest,
            "fresh paper.pdf",
            RESERVE_NAME,
        )
        .await?;
        assert_eq!(new_paper["status"], "quarantined");
        assert_eq!(
            reserve(
                &teacher,
                Some(&upload_key),
                &run,
                &digest,
                "fresh paper.pdf",
                RESERVE_NAME
            )
            .await?,
            new_paper
        );
        assert_rejects(
            reserve(
                &teacher,
                Some(&upload_key),
                &run,
                &"f".repeat(64),
                "fresh paper.pdf",
                RESERVE_NAME,
            )
            .await,
            "PT409",
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}select public.reserve_academy_course_material({},'fresh paper.pdf','application/pdf',{},{},{})",
                    gate("reserve_academy_course_material", "POST"),
                    q(&run),
                    bytes.len(),
                    q(&upload_key),
                    q(&digest)
                ),
            )
            .await,
            "PT409",
        );
        for who in [&manager, &client] {
            assert_eq!(
                reserve(who, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await?["status"],
                "quarantined"
            );
        }
        for who in [&learner, &client, &manager] {
            assert_eq!(upload_status(who, &new_paper).await?, None);
        }
        assert_rejects(
            share(
                &teacher,
                new_paper["version_id"].as_str().expect("version_id"),
                "students",
            )
            .await,
            "42501",
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}{}",
                    gate(SCAN_NAME, "POST"),
                    scanner_call(&new_paper, "begin", None, Some(&digest), None)
                ),
            )
            .await,
            "42501",
        );
        assert_rejects(
            worker(&new_paper, "begin", None, Some(&"e".repeat(64)), None).await,
            "42501",
        );
        let lease = worker(&new_paper, "begin", None, Some(&digest), None).await?;
        assert_rejects(
            worker(
                &new_paper,
                "clean",
                Some(&random_uuid()),
                Some(&digest),
                Some(scanner),
            )
            .await,
            "42501",
        );
        worker(
            &new_paper,
            "clean",
            Some(&lease),
            Some(&digest),
            Some(scanner),
        )
        .await?;
        worker(&new_paper, "end", Some(&lease), None, None).await?;
        let clean = upload_status(&teacher, &new_paper)
            .await?
            .expect("clean status");
        assert_eq!(clean["document"]["status"], "clean");
        assert_eq!(
            clean["document"]["current_version_id"],
            new_paper["version_id"]
        );
        assert_eq!(clean["sha256"], digest);
        assert_rejects(material_share(&teacher, &new_paper).await, "42501");
        assert_rejects(
            share(
                &teacher,
                new_paper["version_id"].as_str().expect("version_id"),
                "exam_staff",
            )
            .await,
            "42501",
        );
        let fresh_share = share(
            &teacher,
            new_paper["version_id"].as_str().expect("version_id"),
            "students",
        )
        .await?;
        assert_eq!(
            share(
                &teacher,
                new_paper["version_id"].as_str().expect("version_id"),
                "students"
            )
            .await?,
            fresh_share
        );
        assert_eq!(
            facts(&learner, &fresh_share, "exam").await?["id"],
            new_paper["version_id"]
        );
        assert_rejects(facts(&learner, &fresh_share, "resource").await, "42501");

        let company_paper =
            reserve(&client, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await?;
        let company_lease = worker(&company_paper, "begin", None, Some(&digest), None).await?;
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&client),
            q(&org)
        ))
        .await?;
        assert_eq!(upload_status(&client, &company_paper).await?, None);
        assert_rejects(
            worker(
                &company_paper,
                "clean",
                Some(&company_lease),
                Some(&digest),
                Some(scanner),
            )
            .await,
            "42501",
        );
        worker(&company_paper, "end", Some(&company_lease), None, None).await?;
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=null where user_id={} and organisation_id={}",
            q(&client),
            q(&org)
        ))
        .await?;
        assert_rejects(
            worker(
                &company_paper,
                "clean",
                Some(&company_lease),
                Some(&digest),
                Some(scanner),
            )
            .await,
            "42501",
        );
        let current_lease = worker(&company_paper, "begin", None, Some(&digest), None).await?;
        worker(
            &company_paper,
            "clean",
            Some(&current_lease),
            Some(&digest),
            Some(scanner),
        )
        .await?;
        worker(&company_paper, "end", Some(&current_lease), None, None).await?;
        let company_share = share(
            &client,
            company_paper["version_id"].as_str().expect("version_id"),
            "students",
        )
        .await?;
        assert_eq!(
            facts(&learner, &company_share, "exam").await?["id"],
            company_paper["version_id"]
        );

        for who in [&learner, &client, &stranger, &outside] {
            assert_rejects(reserve_key(who, None, &run).await, "42501");
        }
        assert_eq!(
            reserve_key(&manager, None, &run).await?["status"],
            "quarantined"
        );
        assert_rejects(
            reserve_key(&teacher, Some(&upload_key), &run).await,
            "PT409",
        );
        assert_rejects(
            reserve_key(&teacher, None, &other_run).await,
            "42501",
        );
        let answer_key = reserve_key(&teacher, None, &run).await?;
        let key_lease = worker(&answer_key, "begin", None, Some(&digest), None).await?;
        release_teacher(true).await?;
        assert_eq!(upload_status(&teacher, &answer_key).await?, None);
        assert_rejects(
            worker(
                &answer_key,
                "clean",
                Some(&key_lease),
                Some(&digest),
                Some(scanner),
            )
            .await,
            "42501",
        );
        worker(&answer_key, "end", Some(&key_lease), None, None).await?;
        release_teacher(false).await?;
        let authorized_lease = worker(&answer_key, "begin", None, Some(&digest), None).await?;
        worker(
            &answer_key,
            "clean",
            Some(&authorized_lease),
            Some(&digest),
            Some(scanner),
        )
        .await?;
        worker(&answer_key, "end", Some(&authorized_lease), None, None).await?;
        assert_eq!(
            upload_status(&teacher, &answer_key)
                .await?
                .expect("answer key status")["document"]["current_version_id"],
            answer_key["version_id"]
        );
        assert_eq!(upload_status(&manager, &answer_key).await?, None);
        assert_eq!(upload_status(&client, &answer_key).await?, None);
        assert!(
            !list(&teacher)
                .await?
                .as_array()
                .expect("teacher options array")
                .iter()
                .any(|entry| entry["id"] == answer_key["version_id"])
        );
        assert_rejects(
            share(
                &teacher,
                answer_key["version_id"].as_str().expect("version_id"),
                "students",
            )
            .await,
            "42501",
        );
        assert_rejects(material_share(&teacher, &answer_key).await, "42501");
        assert_rejects(
            share(
                &client,
                answer_key["version_id"].as_str().expect("version_id"),
                "exam_staff",
            )
            .await,
            "42501",
        );
        assert_rejects(
            share(
                &manager,
                answer_key["version_id"].as_str().expect("version_id"),
                "exam_staff",
            )
            .await,
            "42501",
        );
        let key_share = share(
            &teacher,
            answer_key["version_id"].as_str().expect("version_id"),
            "exam_staff",
        )
        .await?;
        assert_eq!(
            share(
                &teacher,
                answer_key["version_id"].as_str().expect("version_id"),
                "exam_staff"
            )
            .await?,
            key_share
        );
        for who in [&learner, &client, &stranger, &outside] {
            assert_rejects(facts(who, &key_share, "exam").await, "42501");
        }
        assert_eq!(
            facts(&manager, &key_share, "exam").await?["id"],
            answer_key["version_id"]
        );
        assert_eq!(
            facts(&teacher, &key_share, "exam").await?["id"],
            answer_key["version_id"]
        );
        assert_rejects(facts(&teacher, &key_share, "resource").await, "42501");
        let answer_key_ver_id = answer_key["version_id"]
            .as_str()
            .expect("version_id")
            .to_owned();
        for who in [&learner, &client] {
            let exams = serde_json::to_string(&workspace(who, &run).await?["exams"])?;
            for secret in [
                answer_key_ver_id.as_str(),
                key_share.as_str(),
                "Staff-only marking guide.pdf",
                "exam_staff",
            ] {
                assert!(
                    !exams.contains(secret),
                    "secret {secret:?} leaked to {who}"
                );
            }
        }
        assert_eq!(
            workspace(&teacher, &run).await?["exams"]["documents"]
                .as_array()
                .expect("exams documents")
                .iter()
                .find(|entry| entry["id"].as_str() == Some(key_share.as_str()))
                .expect("key_share entry")["can_remove"],
            true
        );
        assert_eq!(
            workspace(&manager, &run).await?["exams"]["documents"]
                .as_array()
                .expect("exams documents")
                .iter()
                .find(|entry| entry["id"].as_str() == Some(key_share.as_str()))
                .expect("key_share entry")["can_remove"],
            false
        );
        assert_rejects(withdraw(&manager, &key_share, &run).await, "42501");
        assert_rejects(withdraw(&teacher, &key_share, &other_run).await, "42501");
        release_teacher(true).await?;
        assert_rejects(facts(&teacher, &key_share, "exam").await, "42501");
        assert_rejects(withdraw(&teacher, &key_share, &run).await, "42501");
        assert_eq!(
            facts(&manager, &key_share, "exam").await?["id"],
            answer_key["version_id"]
        );
        release_teacher(false).await?;

        let raced = {
            let db = db.clone();
            let teacher = teacher.clone();
            let manager = manager.clone();
            let key_share = key_share.clone();
            let run = run.clone();
            let mut req_headers = BTreeMap::new();
            req_headers.insert(
                "Origin".to_owned(),
                "https://academy.example.invalid".to_owned(),
            );
            req_headers.insert(
                "Authorization".to_owned(),
                "Bearer fictional-teacher".to_owned(),
            );
            run_course_document_handler(
                &["https://academy.example.invalid"],
                |_token| Box::pin(async { true }),
                {
                    let db = db.clone();
                    let teacher = teacher.clone();
                    move |_token, _name, args| {
                        let db = db.clone();
                        let teacher = teacher.clone();
                        Box::pin(async move {
                            let kind = args["p_kind"].as_str().unwrap_or("");
                            let id = args["p_id"].as_str().unwrap_or("");
                            db.actor_json(
                                &teacher,
                                &format!(
                                    "{}select public.course_document_access({},{})",
                                    gate("course_document_access", "POST"),
                                    q(kind),
                                    q(id)
                                ),
                            )
                            .await
                        })
                    }
                },
                {
                    let db = db.clone();
                    let manager = manager.clone();
                    let key_share = key_share.clone();
                    let run = run.clone();
                    let teacher = teacher.clone();
                    move |path| {
                        let db = db.clone();
                        let manager = manager.clone();
                        let key_share = key_share.clone();
                        let run = run.clone();
                        let teacher = teacher.clone();
                        Box::pin(async move {
                            let expected = db
                                .actor_json(
                                    &manager,
                                    &format!(
                                        "{}select public.course_document_access('exam',{})",
                                        gate("course_document_access", "POST"),
                                        q(&key_share)
                                    ),
                                )
                                .await?;
                            assert_eq!(path, expected["object_path"].as_str().expect("object_path"));
                            db.sql(&format!(
                                "update private.academy_course_instructors set released_at=now() where course_id={} and instructor_id={}",
                                q(&run),
                                q(&teacher)
                            ))
                            .await?;
                            Ok(bytes.to_vec())
                        })
                    }
                },
                HandlerRequest {
                    headers: req_headers,
                    body: json!({ "kind": "exam", "id": key_share }),
                },
            )
            .await?
        };
        assert_eq!(raced.status, 403);
        assert_eq!(raced.json_body()["error"], "document_changed_or_revoked");
        assert!(!raced.headers.contains_key("content-disposition"));
        release_teacher(false).await?;
        withdraw(&teacher, &fresh_share, &run).await?;
        assert_rejects(facts(&learner, &fresh_share, "exam").await, "42501");

        let off_paper =
            reserve(&teacher, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await?;
        let off_lease = worker(&off_paper, "begin", None, Some(&digest), None).await?;
        let origin = "https://academy.example.invalid";
        let run_download = |switch_off: bool| {
            let db = db.clone();
            let learner = learner.clone();
            let teacher = teacher.clone();
            let run = run.clone();
            let published = published.clone();
            async move {
                let mut req_headers = BTreeMap::new();
                req_headers.insert("Origin".to_owned(), origin.to_owned());
                req_headers.insert(
                    "Authorization".to_owned(),
                    "Bearer fictional-learner".to_owned(),
                );
                run_course_document_handler(
                    &[origin],
                    |_token| Box::pin(async { true }),
                    {
                        let db = db.clone();
                        let learner = learner.clone();
                        move |_token, name, args| {
                            let db = db.clone();
                            let learner = learner.clone();
                            Box::pin(async move {
                                assert_eq!(name, "course_document_access");
                                let kind = args["p_kind"].as_str().unwrap_or("");
                                let id = args["p_id"].as_str().unwrap_or("");
                                db.actor_json(
                                    &learner,
                                    &format!(
                                        "{}select public.course_document_access({},{})",
                                        gate("course_document_access", "POST"),
                                        q(kind),
                                        q(id)
                                    ),
                                )
                                .await
                            })
                        }
                    },
                    {
                        let db = db.clone();
                        let teacher = teacher.clone();
                        let run = run.clone();
                        move |path| {
                            let db = db.clone();
                            let teacher = teacher.clone();
                            let run = run.clone();
                            Box::pin(async move {
                                assert_eq!(path, object_path);
                                if switch_off {
                                    let raw = db
                                        .actor_json(
                                            &teacher,
                                            &format!(
                                                "{}select public.set_course_exam_required({},false,1)",
                                                gate(ENDPOINT, "POST"),
                                                q(&run)
                                            ),
                                        )
                                        .await?;
                                    let res = validate_academy_response(ENDPOINT, raw)?;
                                    assert_eq!(res, json!({ "required": false, "version": 2 }));
                                }
                                Ok(bytes.to_vec())
                            })
                        }
                    },
                    HandlerRequest {
                        headers: req_headers,
                        body: json!({ "kind": "exam", "id": published }),
                    },
                )
                .await
            }
        };
        let first = run_download(false).await?;
        assert_eq!(first.status, 200);
        assert_eq!(first.body, bytes);
        let revoked = run_download(true).await?;
        assert_eq!(revoked.status, 403);
        assert_eq!(revoked.json_body()["error"], "document_changed_or_revoked");
        assert!(!revoked.headers.contains_key("content-disposition"));
        assert_eq!(
            workspace(&learner, &run).await?["exams"],
            projection(false, None, false)
        );
        assert_rejects(list(&teacher).await, "42501");
        assert_rejects(share(&teacher, &version, "students").await, "42501");
        assert_rejects(facts(&learner, &published, "exam").await, "42501");
        assert_eq!(upload_status(&teacher, &off_paper).await?, None);
        assert_rejects(
            worker(
                &off_paper,
                "clean",
                Some(&off_lease),
                Some(&digest),
                Some(scanner),
            )
            .await,
            "42501",
        );
        worker(&off_paper, "end", Some(&off_lease), None, None).await?;
        assert_eq!(
            facts(&teacher, &key_share, "exam").await?["id"],
            answer_key["version_id"]
        );
        assert!(
            workspace(&teacher, &run).await?["exams"]["documents"]
                .as_array()
                .expect("exams documents")
                .iter()
                .any(|entry| entry["id"].as_str() == Some(key_share.as_str()))
        );
        assert_rejects(facts(&learner, &key_share, "exam").await, "42501");
        withdraw(&teacher, &key_share, &run).await?;
        assert_rejects(facts(&teacher, &key_share, "exam").await, "42501");
        assert_rejects(facts(&manager, &key_share, "exam").await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select status from public.document_versions where id={}",
                q(&answer_key_ver_id)
            ))
            .await?,
            "clean"
        );
        set(&teacher, true, 2, &run).await?;
        assert_eq!(
            share(&teacher, &answer_key_ver_id, "exam_staff").await?,
            key_share
        );

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&run),
            q(&learner)
        ))
        .await?;
        assert_rejects(facts(&learner, &published, "exam").await, "42501");
        db.sql(&format!(
            "update public.course_enrolments set status='enrolled' where course_run_id={} and user_id={}",
            q(&run),
            q(&learner)
        ))
        .await?;
        assert_eq!(facts(&learner, &published, "exam").await?["id"], version);
        assert_rejects(
            db.actor(&teacher, &gate("remove_course_exam_pdf", "GET"))
                .await,
            "42501",
        );

        let updated_company_version = random_uuid();
        db.sql(&format!(
            "insert into public.document_versions
      (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
      values({updated_company_version},{company_doc},{client},{c_rand},
        2,'fictional/company-updated.pdf','company-updated.pdf','application/pdf',32,'clean',{sha_e},{scanner});
      update public.documents set current_version_id={updated_company_version} where id={company_doc};",
            updated_company_version = q(&updated_company_version),
            company_doc = q(&company_doc),
            client = q(&client),
            c_rand = q(&random_uuid()),
            sha_e = q(&"e".repeat(64)),
            scanner = q(scanner),
        ))
        .await?;
        let learner_publications = || {
            let ws_fut = workspace(&learner, &run);
            async move {
                let ws = ws_fut.await?;
                Ok::<Vec<String>, QaError>(
                    ws["exams"]["documents"]
                        .as_array()
                        .expect("exams documents")
                        .iter()
                        .map(|entry| entry["id"].as_str().expect("id").to_owned())
                        .collect(),
                )
            }
        };
        assert_eq!(
            facts(&learner, &company_legacy_share, "exam").await?["id"],
            company_version
        );
        let updated_company_share =
            share(&client, &updated_company_version, "students").await?;
        assert_eq!(
            facts(&learner, &updated_company_share, "exam").await?["id"],
            updated_company_version
        );
        assert_eq!(facts(&learner, &published, "exam").await?["id"], version);
        assert_eq!(
            facts(&client, &company_legacy_share, "exam").await?["id"],
            company_version
        );
        assert!(!learner_publications().await?.contains(&company_legacy_share));
        assert_rejects(
            facts(&learner, &company_legacy_share, "exam").await,
            "42501",
        );
        set(&client, false, 3, &run).await?;
        assert!(learner_publications().await?.is_empty());
        assert_rejects(
            facts(&learner, &updated_company_share, "exam").await,
            "42501",
        );
        set(&teacher, true, 4, &run).await?;
        let pubs_after = learner_publications().await?;
        assert!(pubs_after.contains(&updated_company_share));
        assert!(!pubs_after.contains(&company_legacy_share));
        withdraw(&client, &updated_company_share, &run).await?;
        assert_rejects(
            facts(&learner, &company_legacy_share, "exam").await,
            "42501",
        );
        assert_rejects(
            facts(&learner, &updated_company_share, "exam").await,
            "42501",
        );
        assert!(learner_publications().await?.contains(&published));
        assert_eq!(
            db.sql(&format!(
                "select status from public.document_versions where id={}",
                q(&company_version)
            ))
            .await?,
            "clean"
        );

        let next_release = "cd".repeat(20);
        renew(json!({ "release_commit": next_release, "issued_at": date(-7)? })).await?;
        assert_rejects(facts(&learner, &published, "exam").await, "42501");
        set_profile(true, &next_release).await?;
        renew(json!({
            "release_commit": next_release,
            "issued_at": date(-6)?,
            "expires_at": date(-2)?,
        }))
        .await?;
        assert_eq!(facts(&learner, &published, "exam").await?["id"], version);
        assert_eq!(
            workspace(&teacher, &run).await?["exams"]["can_edit"],
            false
        );
        assert_eq!(
            facts(&teacher, &key_share, "exam").await?["id"],
            answer_key["version_id"]
        );
        assert_eq!(
            workspace(&teacher, &run).await?["exams"]["documents"]
                .as_array()
                .expect("exams documents")
                .iter()
                .find(|entry| entry["id"].as_str() == Some(key_share.as_str()))
                .expect("key_share entry")["can_remove"],
            false
        );
        assert_rejects(facts(&learner, &key_share, "exam").await, "42501");
        assert_rejects(withdraw(&teacher, &key_share, &run).await, "42501");
        assert_rejects(reserve_key(&teacher, None, &run).await, "42501");
        assert_rejects(share(&teacher, &latest, "students").await, "42501");
        assert_rejects(list(&teacher).await, "42501");
        assert_rejects(
            reserve(&teacher, None, &run, &digest, "fresh paper.pdf", RESERVE_NAME).await,
            "42501",
        );
        renew(json!({
            "release_commit": next_release,
            "issued_at": date(-5)?,
            "expires_at": date(-2)?,
            "grace_until": date(-1)?,
        }))
        .await?;
        assert_rejects(facts(&learner, &published, "exam").await, "42501");
        assert_rejects(facts(&teacher, &key_share, "exam").await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_exam_documents where run_id={} and removed_at is null",
                q(&run)
            ))
            .await?,
            "6"
        );
        println!(
            "PASS {edition} exam intake and both audiences, lesson reassignment, scoped withdrawal, exact learner/staff downloads, retention and grace"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_student_exam_pdf() {
    if !require_portal_test_mode("db_academy_student_exam_pdf") {
        return;
    }
    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .expect("db_academy_student_exam_pdf failed");
    }
}
