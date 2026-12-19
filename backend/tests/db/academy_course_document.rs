//! Ported from `scripts/academy-course-document-db-tests.mjs`.
//! Tests scoped course resources, gradebook access, and licence changes in both dedicated editions.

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

const PATH: &str = "/rpc/course_document_access";
const COMMAND_PATH: &str = "/rpc/academy_course_material_action";
const RESERVE_PATH: &str = "/rpc/reserve_academy_course_material";
const STATUS_PATH: &str = "/rpc/academy_course_material_status";
const SCAN_PATH: &str = "/rpc/academy_course_material_scan";

fn gate(target: &str, method: &str) -> String {
    format!(
        "set local request.path={};set local request.method={};select public.require_portal_access();",
        q(target),
        q(method),
    )
}

fn read_sql(share: &str, kind: &str) -> String {
    format!(
        "select public.course_document_access({},{})",
        q(kind),
        q(share)
    )
}

fn hash_text(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn is_uuid_lower_hyphen(s: &str) -> bool {
    s.len() == 36
        && s.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

fn check_response(path: &str, response: &Value) -> Result<(), QaError> {
    ContractValidator::academy().validate_path_response(path, "post", 200, response)
}

async fn run_academy_course_document_edition(edition: &str) -> Result<(), QaError> {
    let edition = edition.to_owned();
    with_default_test_database("academy_course_document", move |db: std::sync::Arc<TestDatabase>| async move {
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let outside = random_uuid();
        let client = random_uuid();
        let other_client = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let consent = random_uuid();
        let document = random_uuid();
        let shared_version = random_uuid();
        let newer_version = random_uuid();
        let unhashed_version = random_uuid();
        let share = random_uuid();
        let staff_share = random_uuid();
        let client_share = random_uuid();
        let other_share = random_uuid();
        let unscanned_share = random_uuid();
        let foreign_document = random_uuid();
        let foreign_version = random_uuid();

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
                seat_count: 20,
                storage_bytes: 2_000_000,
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

        let v1 = "Fictional first scanned handout.";
        let v2 = "Fictional updated scanned handout.";
        let object_path = format!("fictional/{shared_version}");
        let users = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&learner, "participant"),
            (&outside, "lecturer"),
            (&client, "client"),
            (&other_client, "client"),
        ];
        let users_values = users
            .iter()
            .map(|(id, _)| format!("({}, {},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        // The trusted fixture represents retained scanner output and prior shares.
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {users_values};
      insert into public.user_roles(user_id,role) values
      {role_values};
      insert into public.organisations(id,name) values
        ({org},'Fictional Academy'),({other_org},'Fictional Other Academy');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values ({client},{org}),({other_client},{other_org});
      insert into public.course_templates(id,title) values({template},'Fictional Workshop');
      insert into public.course_runs(id,template_id,organisation_id)
        values ({run},{template},{org}),({other_run},{template},{other_org});
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({run},now()+interval '1 day',now()+interval '25 hours'),
          ({other_run},now()+interval '3 days',now()+interval '73 hours');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {consent},{org},{manager},{req_id},luminovia_user_id,id,'accepted',now()+interval '1 day'
        from public.profiles where id={learner};
      insert into private.company_participant_memberships
        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({org},{learner},'active',{consent},{manager},now());
      insert into public.course_enrolments(course_run_id,user_id,enrolled_by,status)
        values ({run},{learner},{manager},'enrolled');
      insert into public.documents
        (id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values ({document},{teacher},{teacher},'personal','material','current.txt','text/plain',
          {v2_len},'clean',{doc_cid}),
          ({foreign_document},{outside},{outside},'personal','material','outside.txt','text/plain',
            {v1_len},'clean',{fdoc_cid});
      insert into public.document_versions
        (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
        values ({shared_version},{document},{teacher},{sv_cid},1,{object_path},
            'first.txt','text/plain',{v1_len},'clean',{v1_hash},'Fictional scanner receipt'),
          ({newer_version},{document},{teacher},{nv_cid},2,{nv_path},
            'current.txt','text/plain',{v2_len},'clean',{v2_hash},null),
          ({unhashed_version},{document},{teacher},{uv_cid},3,{uv_path},
            'unscanned.txt','text/plain',20,'clean',null,'Fictional scanner receipt'),
          ({foreign_version},{foreign_document},{outside},{fv_cid},1,{fv_path},
            'outside.txt','text/plain',{v1_len},'clean',{v1_hash},'Fictional scanner receipt');
      update public.documents set current_version_id={newer_version} where id={document};
      update public.documents set current_version_id={foreign_version} where id={foreign_document};
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by,ownership_kind)
        values ({share},{run},{shared_version},'participants','material',{teacher},'lecturer'),
          ({staff_share},{run},{shared_version},'staff','material',{teacher},'lecturer'),
          ({client_share},{run},{shared_version},'client','material',{teacher},'lecturer'),
          ({other_share},{other_run},{shared_version},'all','material',{manager},'staff'),
          ({unscanned_share},{run},{unhashed_version},'all','material',{teacher},'lecturer');",
            org = q(&org),
            other_org = q(&other_org),
            client = q(&client),
            other_client = q(&other_client),
            template = q(&template),
            run = q(&run),
            other_run = q(&other_run),
            consent = q(&consent),
            manager = q(&manager),
            req_id = q(&random_uuid()),
            learner = q(&learner),
            document = q(&document),
            teacher = q(&teacher),
            v2_len = v2.len(),
            doc_cid = q(&random_uuid()),
            foreign_document = q(&foreign_document),
            outside = q(&outside),
            v1_len = v1.len(),
            fdoc_cid = q(&random_uuid()),
            shared_version = q(&shared_version),
            sv_cid = q(&random_uuid()),
            object_path = q(&object_path),
            v1_hash = q(&hash_text(v1)),
            newer_version = q(&newer_version),
            nv_cid = q(&random_uuid()),
            nv_path = q(&format!("fictional/{newer_version}")),
            v2_hash = q(&hash_text(v2)),
            unhashed_version = q(&unhashed_version),
            uv_cid = q(&random_uuid()),
            uv_path = q(&format!("fictional/{unhashed_version}")),
            foreign_version = q(&foreign_version),
            fv_cid = q(&random_uuid()),
            fv_path = q(&format!("fictional/{foreign_version}")),
            share = q(&share),
            staff_share = q(&staff_share),
            client_share = q(&client_share),
            other_share = q(&other_share),
            unscanned_share = q(&unscanned_share),
        ))
        .await?;

        let access = |who: &str, selected: &str, kind: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let selected = selected.to_owned();
            let kind = kind.to_owned();
            async move {
                db.actor_json(&who, &format!("{}{}", gate(PATH, "POST"), read_sql(&selected, &kind)))
                    .await
            }
        };
        let search_path = "/rpc/search_course_materials";
        let metadata_path = "/rpc/set_course_material_metadata";
        let metadata = json!({
            "title": "Fictional catalogue title",
            "description": "",
            "subject": "",
            "licence": "",
            "language": "",
            "tags": ["catalogue-fixture"]
        });
        let revise = |who: &str, id: &str, through_gate: bool, content: &Value, revision: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let id = id.to_owned();
            let content = content.clone();
            async move {
                let prefix = if through_gate {
                    gate(metadata_path, "POST")
                } else {
                    String::new()
                };
                db.actor_json(
                    &who,
                    &format!(
                        "{prefix}select public.set_course_material_metadata({},{revision},{}::jsonb)",
                        q(&id),
                        q(&content.to_string()),
                    ),
                )
                .await
            }
        };
        let import_path = "/rpc/import_table_row";
        let search = |who: &str, filter: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let filter = filter.to_owned();
            let run = run.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.search_course_materials({},null,{},0)",
                        gate(search_path, "POST"),
                        q(&run),
                        q(&filter),
                    ),
                )
                .await
            }
        };
        let enrolment_gate = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move { db.actor(&who, &gate(import_path, "POST")).await }
        };
        let share_call = |id: &str, course: &str, audience: &str| {
            format!(
                "select public.academy_course_material_action({},'resource_share',{},{},'material')",
                q(course),
                q(id),
                q(audience),
            )
        };
        let command = |who: &str, write: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let write = write.to_owned();
            async move {
                db.actor_json(&who, &format!("{}{write}", gate(COMMAND_PATH, "POST")))
                    .await
            }
        };
        let remove_call = |id: &str| {
            format!(
                "select public.academy_course_material_action({},'resource_remove',{})",
                q(&run),
                q(id),
            )
        };
        let configure = |enabled: bool, release: &str| {
            let db = db.clone();
            let installation = installation.clone();
            let release = release.to_owned();
            async move {
                db.sql(&format!(
                    "select private.configure_academy_course_access({},{},{enabled})",
                    q(&installation),
                    q(&release),
                ))
                .await
            }
        };
        let renew = |next_terms: AcademyTerms| {
            let db = db.clone();
            async move {
                let json_str = serde_json::to_string(&next_terms)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&json_str),
                ))
                .await
            }
        };

        assert_rejects(access(&manager, &share, "resource").await, "42501");
        assert_rejects(db.actor(&manager, &read_sql(&share, "resource")).await, "42501");
        assert_rejects(
            command(&teacher, &share_call(&shared_version, &run, "all")).await,
            "42501",
        );
        assert_rejects(
            db.actor(&teacher, &share_call(&shared_version, &run, "all"))
                .await,
            "42501",
        );
        assert_rejects(search(&learner, "material").await, "42501");

        configure(true, &terms.release_commit).await?;
        let learner_search = search(&learner, "material").await?;
        let learner_pairs: Vec<(&str, bool)> = learner_search
            .as_array()
            .expect("learner search array")
            .iter()
            .map(|r| {
                (
                    r["id"].as_str().expect("id"),
                    r["can_upload"].as_bool().expect("can_upload"),
                )
            })
            .collect();
        assert_eq!(learner_pairs, vec![(share.as_str(), false)]);

        let client_search = search(&client, "material").await?;
        let client_pairs: Vec<(&str, bool)> = client_search
            .as_array()
            .expect("client search array")
            .iter()
            .map(|r| {
                (
                    r["id"].as_str().expect("id"),
                    r["can_upload"].as_bool().expect("can_upload"),
                )
            })
            .collect();
        assert_eq!(client_pairs, vec![(client_share.as_str(), true)]);
        assert_eq!(search(&other_client, "material").await?, json!([]));

        enrolment_gate(&manager).await?;
        assert_rejects(
            db.actor(&manager, &gate(search_path, "GET")).await,
            "42501",
        );
        for (target, method) in [
            (PATH, "GET"),
            (PATH, "HEAD"),
            (COMMAND_PATH, "GET"),
            (COMMAND_PATH, "HEAD"),
            ("/documents", "GET"),
            ("/document_versions", "GET"),
            ("/rpc/course_workspace_action", "POST"),
            ("/rpc/reserve_document", "POST"),
            ("/rpc/course_chat_attachment_access", "GET"),
        ] {
            assert_rejects(db.actor(&manager, &gate(target, method)).await, "42501");
        }
        assert_rejects(
            db.sql(&format!("set role anon; {}", read_sql(&share, "resource")))
                .await,
            "42501",
        );
        assert_rejects(
            db.sql(&format!(
                "set role service_role; {}{}",
                gate(PATH, "POST"),
                read_sql(&share, "resource")
            ))
            .await,
            "42501",
        );
        for kind in [
            "exam",
            "completion",
            "attendance",
            "wiki_resource",
            "course_chat_attachment",
        ] {
            assert_rejects(access(&manager, &share, kind).await, "42501");
            assert_rejects(db.actor(&manager, &read_sql(&share, kind)).await, "42501");
        }

        let assignment = db
            .actor_json(
                &manager,
                &format!(
                    "{}select public.academy_assign_course_instructor({},{},{})",
                    gate("/rpc/academy_assign_course_instructor", "POST"),
                    q(&run),
                    q(&teacher),
                    q(&random_uuid()),
                ),
            )
            .await?;
        assert_eq!(assignment["status"], "confirmed");
        let teacher_search = search(&teacher, "material").await?;
        let share_entry = teacher_search
            .as_array()
            .expect("teacher search array")
            .iter()
            .find(|r| r["id"] == share)
            .expect("share entry");
        assert_eq!(share_entry["can_edit_metadata"], true);
        for who in [&learner, &manager, &client, &outside] {
            assert_rejects(revise(who, &share, true, &metadata, 0).await, "42501");
        }
        assert_rejects(
            revise(&teacher, &unscanned_share, true, &metadata, 0).await,
            "42501",
        );
        assert_eq!(revise(&teacher, &share, true, &metadata, 0).await?, 1);
        assert_eq!(search(&learner, "material").await?[0]["metadata"], metadata);
        let staff_entry = search(&teacher, "material")
            .await?
            .as_array()
            .expect("teacher search array")
            .iter()
            .find(|r| r["id"] == staff_share)
            .expect("staffShare entry")
            .clone();
        assert_eq!(staff_entry["metadata"], Value::Null);

        let mut master = metadata.clone();
        master["library_master"] = json!(true);
        assert_eq!(revise(&teacher, &share, true, &master, 1).await?, 2);
        assert_eq!(search(&teacher, "master").await?[0]["id"], share);
        assert_eq!(search(&learner, "master").await?, json!([]));

        let mut archive = metadata.clone();
        archive["library_archived"] = json!(true);
        assert_rejects(
            revise(&manager, &share, true, &archive, 2).await,
            "42501",
        );
        assert_eq!(revise(&teacher, &share, true, &archive, 2).await?, 3);
        assert_eq!(search(&learner, "material").await?, json!([]));
        assert_eq!(search(&learner, "archived").await?, json!([]));
        assert_eq!(search(&teacher, "archived").await?[0]["id"], share);
        let archived_access = access(&learner, &share, "resource").await?;
        assert_eq!(archived_access["id"], shared_version);

        let mut unarchive = metadata.clone();
        unarchive["library_archived"] = json!(false);
        assert_eq!(revise(&teacher, &share, true, &unarchive, 3).await?, 4);
        assert_eq!(search(&teacher, "archived").await?, json!([]));
        assert_eq!(search(&learner, "material").await?[0]["id"], share);

        let incoming = "Fictional newly scanned teaching material";
        let digest = hash_text(incoming);
        let upload_id = random_uuid();
        let reserve = |who: &str, id: &str, expected: &str, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let id = id.to_owned();
            let expected = expected.to_owned();
            let target = target.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.reserve_academy_course_material({},'new.txt','text/plain',{},{},{})",
                        gate(RESERVE_PATH, "POST"),
                        q(&target),
                        incoming.len(),
                        q(&id),
                        q(&expected),
                    ),
                )
                .await
            }
        };
        let upload_status = |who: &str, reservation: &Value, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let doc_id = reservation["document_id"]
                .as_str()
                .expect("document_id")
                .to_owned();
            let ver_id = reservation["version_id"]
                .as_str()
                .expect("version_id")
                .to_owned();
            let target = target.to_owned();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.academy_course_material_status({},{},{})",
                            gate(STATUS_PATH, "POST"),
                            q(&target),
                            q(&doc_id),
                            q(&ver_id),
                        ),
                    )
                    .await?;
                if raw.trim().is_empty() {
                    Ok::<Value, QaError>(Value::Null)
                } else {
                    Ok(serde_json::from_str(&raw)?)
                }
            }
        };
        let scan_call = |reservation: &Value,
                         action: &str,
                         lease: Option<&str>,
                         sha256: Option<&str>,
                         scanner: Option<&str>| {
            let doc_id = reservation["document_id"].as_str().expect("document_id");
            let ver_id = reservation["version_id"].as_str().expect("version_id");
            let tail = [lease, sha256, scanner]
                .into_iter()
                .map(|v| v.map(q).unwrap_or_else(|| "null".to_owned()))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "select public.academy_course_material_scan({},{},{},{tail})",
                q(doc_id),
                q(ver_id),
                q(action),
            )
        };
        let worker = |reservation: &Value,
                      action: &str,
                      lease: Option<&str>,
                      sha256: Option<&str>,
                      scanner: Option<&str>| {
            let db = db.clone();
            let stmt = format!(
                "begin;set local role service_role;{}{};commit;",
                gate(SCAN_PATH, "POST"),
                scan_call(reservation, action, lease, sha256, scanner),
            );
            async move { db.sql(&stmt).await }
        };

        for who in [&learner, &other_client, &outside] {
            assert_rejects(reserve(who, &upload_id, &digest, &run).await, "42501");
        }
        assert_rejects(
            reserve(&client, &random_uuid(), &digest, &other_run).await,
            "42501",
        );
        let staging = reserve(&teacher, &upload_id, &digest, &run).await?;
        assert_eq!(staging["status"], "quarantined");
        assert_eq!(reserve(&teacher, &upload_id, &digest, &run).await?, staging);
        assert_rejects(
            reserve(&teacher, &upload_id, &hash_text("different"), &run).await,
            "PT409",
        );
        assert_rejects(
            reserve(&teacher, &upload_id, &digest, &other_run).await,
            "42501",
        );
        assert_eq!(upload_status(&outside, &staging, &run).await?, Value::Null);
        assert_eq!(
            upload_status(&teacher, &staging, &other_run).await?,
            Value::Null
        );
        assert_eq!(
            upload_status(&teacher, &staging, &run).await?["document"]["status"],
            "quarantined"
        );
        let staging_ver_id = staging["version_id"].as_str().expect("staging version_id");
        let staging_doc_id = staging["document_id"]
            .as_str()
            .expect("staging document_id");
        assert_rejects(
            command(&teacher, &share_call(staging_ver_id, &run, "all")).await,
            "42501",
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}{}",
                    gate(SCAN_PATH, "POST"),
                    scan_call(&staging, "begin", None, Some(&digest), None)
                ),
            )
            .await,
            "42501",
        );
        for endpoint in [
            "/documents",
            "/document_versions",
            "/audit_events",
            "/rpc/deletion_upload_begin",
        ] {
            assert_rejects(
                db.sql(&format!("set role service_role;{}", gate(endpoint, "POST")))
                    .await,
                "42501",
            );
        }
        assert_rejects(
            worker(
                &staging,
                "begin",
                None,
                Some(&hash_text("different")),
                None,
            )
            .await,
            "42501",
        );
        let fresh = "Academy file validation v1 (no malware scan)";
        let lease = worker(&staging, "begin", None, Some(&digest), None).await?;
        assert!(is_uuid_lower_hyphen(&lease), "unexpected lease: {lease}");
        assert_rejects(
            worker(&staging, "begin", None, Some(&digest), None).await,
            "55000",
        );
        assert_eq!(
            upload_status(&teacher, &staging, &run).await?["document"]["status"],
            "scanning"
        );
        assert_rejects(
            worker(
                &staging,
                "clean",
                Some(&random_uuid()),
                Some(&digest),
                Some(fresh),
            )
            .await,
            "42501",
        );
        assert_rejects(
            worker(
                &staging,
                "clean",
                Some(&lease),
                Some(&hash_text("different")),
                Some(fresh),
            )
            .await,
            "42501",
        );
        assert_rejects(
            worker(
                &staging,
                "clean",
                Some(&lease),
                Some(&digest),
                Some("untrusted"),
            )
            .await,
            "42501",
        );
        // A format-only receipt cannot be used to report a malware finding.
        assert_rejects(
            worker(&staging, "rejected", Some(&lease), Some(&digest), Some(fresh)).await,
            "42501",
        );
        worker(&staging, "scan_error", Some(&lease), None, None).await?;
        worker(&staging, "end", Some(&lease), None, None).await?;
        assert_eq!(
            upload_status(&teacher, &staging, &run).await?["document"]["status"],
            "scan_error"
        );
        let resumed = worker(&staging, "begin", None, Some(&digest), None).await?;
        worker(
            &staging,
            "clean",
            Some(&resumed),
            Some(&digest),
            Some(fresh),
        )
        .await?;
        worker(&staging, "end", Some(&resumed), None, None).await?;
        let confirmed = upload_status(&teacher, &staging, &run).await?;
        assert_eq!(confirmed["document"]["status"], "clean");
        assert_eq!(confirmed["sha256"], digest);
        assert_eq!(
            db.sql(&format!(
                "select scanner_version from public.document_versions where id={}",
                q(staging_ver_id)
            ))
            .await?,
            fresh
        );
        assert_eq!(
            db.sql(&format!(
                "select action from public.audit_events where resource_id={} and action in ('document.scan_clean', 'document.format_validated')",
                q(staging_doc_id)
            ))
            .await?,
            "document.format_validated"
        );

        check_response(
            "/functions/v1/files",
            &json!({ "document": confirmed["document"] }),
        )?;

        let submissions = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_submissions({})",
                        gate("/rpc/course_submissions", "POST"),
                        q(&run)
                    ),
                )
                .await
            }
        };
        let set_submissions = |who: &str, enabled: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select to_jsonb(public.set_course_submissions({},{enabled}))",
                        gate("/rpc/set_course_submissions", "POST"),
                        q(&run)
                    ),
                )
                .await
            }
        };
        let reserve_submission = |who: &str, bytes: usize| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let digest = digest.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.reserve_course_submission({},'fictional-lab.txt','text/plain',{bytes},{},{})",
                        gate("/rpc/reserve_course_submission", "POST"),
                        q(&run),
                        q(&random_uuid()),
                        q(&digest),
                    ),
                )
                .await
            }
        };
        let submission_access = |who: &str, draft: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver_id = draft["version_id"].as_str().expect("version_id").to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_submission_access({},{})",
                        gate("/rpc/course_submission_access", "POST"),
                        q(&run),
                        q(&ver_id),
                    ),
                )
                .await
            }
        };
        let withdraw_submission = |who: &str, draft: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let ver_id = draft["version_id"].as_str().expect("version_id").to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select to_jsonb(public.withdraw_course_submission({},{}))",
                        gate("/rpc/withdraw_course_submission", "POST"),
                        q(&run),
                        q(&ver_id),
                    ),
                )
                .await
            }
        };
        let submission_worker = |draft: &Value,
                                 action: &str,
                                 lease: Option<&str>,
                                 sha: Option<&str>,
                                 scanner: Option<&str>| {
            let db = db.clone();
            let doc_id = draft["document_id"].as_str().expect("document_id");
            let ver_id = draft["version_id"].as_str().expect("version_id");
            let args = [Some(doc_id), Some(ver_id), Some(action), lease, sha, scanner]
                .into_iter()
                .map(|item| item.map(q).unwrap_or_else(|| "null".to_owned()))
                .collect::<Vec<_>>()
                .join(",");
            let stmt = format!(
                "begin;set local role service_role;{}select public.course_submission_scan({args});commit;",
                gate("/rpc/course_submission_scan", "POST"),
            );
            async move { db.sql(&stmt).await }
        };
        let storage_path = |draft: &Value| {
            let db = db.clone();
            let run = run.clone();
            let ver_id = draft["version_id"].as_str().expect("version_id").to_owned();
            async move {
                db.sql(&format!(
                    "begin;set local role service_role;{}select public.course_submission_storage_path({},{});commit;",
                    gate("/rpc/course_submission_storage_path", "POST"),
                    q(&run),
                    q(&ver_id),
                ))
                .await
            }
        };

        assert_eq!(submissions(&learner).await?["enabled"], false);
        assert_rejects(reserve_submission(&learner, incoming.len()).await, "42501");
        assert_rejects(set_submissions(&other_client, true).await, "42501");
        assert_rejects(set_submissions(&teacher, true).await, "42501");
        let enabled = set_submissions(&client, true).await?;
        check_response("/rest/v1/rpc/set_course_submissions", &enabled)?;
        assert_eq!(enabled, true);
        assert_rejects(reserve_submission(&client, incoming.len()).await, "42501");
        assert_rejects(reserve_submission(&learner, 2_000_000).await, "54000");

        let learner_draft = reserve_submission(&learner, incoming.len()).await?;
        let learner_lease =
            submission_worker(&learner_draft, "begin", None, Some(&digest), None).await?;
        submission_worker(
            &learner_draft,
            "clean",
            Some(&learner_lease),
            Some(&digest),
            Some(fresh),
        )
        .await?;
        submission_worker(&learner_draft, "end", Some(&learner_lease), None, None).await?;
        let learner_page = submissions(&learner).await?;
        check_response("/rest/v1/rpc/course_submissions", &learner_page)?;
        assert_eq!(
            learner_page["entries"][0]["version_id"],
            learner_draft["version_id"]
        );
        assert_eq!(learner_page["entries"][0]["participant"], Value::Null);
        assert_eq!(
            submissions(&teacher).await?["entries"][0]["version_id"],
            learner_draft["version_id"]
        );
        assert_eq!(
            submissions(&client).await?["entries"][0]["version_id"],
            learner_draft["version_id"]
        );
        assert_rejects(submission_access(&outside, &learner_draft).await, "42501");
        assert_rejects(
            submission_access(&other_client, &learner_draft).await,
            "42501",
        );
        let expected_path = format!(
            "{learner}/{}/{}",
            learner_draft["document_id"]
                .as_str()
                .expect("document_id"),
            learner_draft["version_id"].as_str().expect("version_id"),
        );
        assert_eq!(storage_path(&learner_draft).await?, expected_path);
        assert!(
            submission_access(&learner, &learner_draft)
                .await?
                .get("object_path")
                .is_none()
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}select public.course_submission_storage_path({},{})",
                    gate("/rpc/course_submission_storage_path", "POST"),
                    q(&run),
                    q(learner_draft["version_id"].as_str().expect("version_id")),
                ),
            )
            .await,
            "42501",
        );
        let scanned_submission = db
            .actor_json(
                &learner,
                &format!(
                    "{}select public.course_submission_status({},{},{})",
                    gate("/rpc/course_submission_status", "POST"),
                    q(&run),
                    q(learner_draft["document_id"].as_str().expect("document_id")),
                    q(learner_draft["version_id"].as_str().expect("version_id")),
                ),
            )
            .await?;
        check_response(
            "/functions/v1/files",
            &json!({ "document": scanned_submission["document"] }),
        )?;

        let second_submission = reserve_submission(&learner, incoming.len()).await?;
        let second_lease =
            submission_worker(&second_submission, "begin", None, Some(&digest), None).await?;
        submission_worker(
            &second_submission,
            "clean",
            Some(&second_lease),
            Some(&digest),
            Some(fresh),
        )
        .await?;
        submission_worker(&second_submission, "end", Some(&second_lease), None, None).await?;
        assert_rejects(
            withdraw_submission(&other_client, &second_submission).await,
            "42501",
        );
        assert_rejects(
            withdraw_submission(&teacher, &second_submission).await,
            "42501",
        );
        let withdrawn = withdraw_submission(&learner, &second_submission).await?;
        check_response("/rest/v1/rpc/withdraw_course_submission", &withdrawn)?;
        assert_eq!(withdrawn, true);
        assert_rejects(
            submission_access(&learner, &second_submission).await,
            "42501",
        );
        let teacher_entry_ids: Vec<Value> = submissions(&teacher)
            .await?["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .map(|e| e["version_id"].clone())
            .collect();
        assert_eq!(teacher_entry_ids, vec![learner_draft["version_id"].clone()]);

        let newly_shared = command(&teacher, &share_call(staging_ver_id, &run, "all")).await?;
        check_response("/rest/v1/rpc/academy_course_material_action", &newly_shared)?;
        let newly_shared_id = newly_shared["id"].as_str().expect("newly_shared id");
        assert_eq!(
            access(&learner, newly_shared_id, "resource").await?["sha256"],
            digest
        );
        assert_eq!(
            access(&learner, newly_shared_id, "resource").await?["id"],
            staging["version_id"]
        );

        for (publisher, owner_kind) in [(&manager, "staff"), (&client, "company")] {
            let draft = reserve(publisher, &random_uuid(), &digest, &run).await?;
            assert_eq!(
                upload_status(publisher, &draft, &run).await?["document"]["status"],
                "quarantined"
            );
            assert_eq!(upload_status(&teacher, &draft, &run).await?, Value::Null);
            let scan = worker(&draft, "begin", None, Some(&digest), None).await?;
            worker(&draft, "clean", Some(&scan), Some(&digest), Some(fresh)).await?;
            worker(&draft, "end", Some(&scan), None, None).await?;
            let exact_status = upload_status(publisher, &draft, &run).await?;
            assert_eq!(
                exact_status["document"]["current_version_id"],
                draft["version_id"]
            );
            let draft_ver_id = draft["version_id"].as_str().expect("draft version_id");
            assert_rejects(
                command(publisher, &share_call(draft_ver_id, &other_run, "all")).await,
                "42501",
            );
            let created_share =
                command(publisher, &share_call(draft_ver_id, &run, "all")).await?;
            let created_share_id = created_share["id"].as_str().expect("share id");
            let ownership = db
                .sql(&format!(
                    "select ownership_kind from private.course_resources where id={}",
                    q(created_share_id)
                ))
                .await?;
            assert_eq!(ownership, owner_kind);
            assert_eq!(
                access(&learner, created_share_id, "resource").await?["id"],
                draft["version_id"]
            );
            assert_rejects(
                command(&teacher, &remove_call(created_share_id)).await,
                "42501",
            );
            if publisher == &client {
                assert_rejects(
                    command(&manager, &remove_call(created_share_id)).await,
                    "42501",
                );
            }
            command(publisher, &remove_call(created_share_id)).await?;
            assert_rejects(
                access(&learner, created_share_id, "resource").await,
                "42501",
            );
        }

        let from_former_contact = reserve(&client, &random_uuid(), &digest, &run).await?;
        let contact_lease =
            worker(&from_former_contact, "begin", None, Some(&digest), None).await?;
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&client),
            q(&org),
        ))
        .await?;
        assert_rejects(
            worker(
                &from_former_contact,
                "clean",
                Some(&contact_lease),
                Some(&digest),
                Some(fresh),
            )
            .await,
            "42501",
        );
        worker(&from_former_contact, "end", Some(&contact_lease), None, None).await?;
        assert_eq!(
            upload_status(&client, &from_former_contact, &run).await?,
            Value::Null
        );
        assert_rejects(
            command(
                &client,
                &share_call(
                    from_former_contact["version_id"]
                        .as_str()
                        .expect("version_id"),
                    &run,
                    "all",
                ),
            )
            .await,
            "42501",
        );
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=null where user_id={} and organisation_id={}",
            q(&client),
            q(&org),
        ))
        .await?;

        let rejected = reserve(&teacher, &random_uuid(), &digest, &run).await?;
        let rejected_lease = worker(&rejected, "begin", None, Some(&digest), None).await?;
        assert_rejects(
            worker(
                &rejected,
                "rejected",
                Some(&rejected_lease),
                Some(&digest),
                Some("Luminovia file format validation v1"),
            )
            .await,
            "42501",
        );
        worker(
            &rejected,
            "rejected",
            Some(&rejected_lease),
            Some(&digest),
            Some("ClamAV 1.5.5/28196/Sun Nov 29 06:25:42 2026"),
        )
        .await?;
        worker(&rejected, "end", Some(&rejected_lease), None, None).await?;
        assert_eq!(
            upload_status(&teacher, &rejected, &run).await?["document"]["status"],
            "rejected"
        );
        assert_rejects(
            command(
                &teacher,
                &share_call(
                    rejected["version_id"].as_str().expect("version_id"),
                    &run,
                    "all",
                ),
            )
            .await,
            "42501",
        );

        let pending = reserve(&teacher, &random_uuid(), &digest, &run).await?;
        let pending_lease = worker(&pending, "begin", None, Some(&digest), None).await?;
        configure(false, &terms.release_commit).await?;
        assert_rejects(
            worker(
                &pending,
                "clean",
                Some(&pending_lease),
                Some(&digest),
                Some(fresh),
            )
            .await,
            "42501",
        );
        worker(&pending, "end", Some(&pending_lease), None, None).await?;
        configure(true, &terms.release_commit).await?;
        assert_eq!(
            upload_status(&teacher, &pending, &run).await?["document"]["status"],
            "scanning"
        );

        for who in [&manager, &learner, &outside, &client] {
            assert_rejects(
                command(who, &share_call(&shared_version, &run, "all")).await,
                "42501",
            );
        }
        assert_rejects(
            db.sql(&format!(
                "set role anon; {}",
                share_call(&shared_version, &run, "all")
            ))
            .await,
            "42501",
        );
        assert_rejects(
            db.sql(&format!(
                "set role service_role; {}",
                share_call(&shared_version, &run, "all")
            ))
            .await,
            "42501",
        );
        for invalid_version in [&foreign_version, &newer_version, &unhashed_version] {
            assert_rejects(
                command(&teacher, &share_call(invalid_version, &run, "all")).await,
                "42501",
            );
        }
        assert_rejects(
            command(&teacher, &share_call(&shared_version, &other_run, "all")).await,
            "42501",
        );
        assert_rejects(
            command(&teacher, &share_call(&shared_version, &run, "public")).await,
            "22023",
        );
        assert_rejects(
            command(
                &teacher,
                &format!(
                    "select public.academy_course_material_action({},'attendance_verify',{})",
                    q(&run),
                    q(&shared_version)
                ),
            )
            .await,
            "22023",
        );

        let published = command(&teacher, &share_call(&shared_version, &run, "all")).await?;
        let published_id = published["id"].as_str().expect("published id");
        assert!(
            is_uuid_lower_hyphen(published_id),
            "unexpected published.id: {published_id}"
        );
        assert_eq!(
            command(&teacher, &share_call(&shared_version, &run, "all")).await?,
            published
        );
        let other_assignment = db
            .actor_json(
                &manager,
                &format!(
                    "{}select public.academy_assign_course_instructor({},{},{})",
                    gate("/rpc/academy_assign_course_instructor", "POST"),
                    q(&other_run),
                    q(&teacher),
                    q(&random_uuid()),
                ),
            )
            .await?;
        assert_eq!(other_assignment["status"], "confirmed");
        assert_rejects(
            reserve(&teacher, &upload_id, &digest, &other_run).await,
            "PT409",
        );
        assert_rejects(
            command(&teacher, &share_call(staging_ver_id, &other_run, "all")).await,
            "42501",
        );
        assert_rejects(
            db.actor(
                &teacher,
                &format!(
                    "{}select public.reserve_academy_course_material({},'oversized.txt','text/plain',2000001,{},{})",
                    gate(RESERVE_PATH, "POST"),
                    q(&run),
                    q(&random_uuid()),
                    q(&digest),
                ),
            )
            .await,
            "54000",
        );

        let exact = json!({
            "id": shared_version,
            "document_id": document,
            "object_path": object_path,
            "name": "first.txt",
            "mime_type": "text/plain",
            "sha256": hash_text(v1),
        });
        for who in [&manager, &teacher, &learner] {
            assert_eq!(access(who, &share, "resource").await?, exact);
        }
        assert_eq!(access(&teacher, &staff_share, "resource").await?, exact);
        assert_eq!(access(&client, &client_share, "resource").await?, exact);
        assert_eq!(access(&learner, published_id, "resource").await?, exact);
        assert_rejects(
            command(&manager, &remove_call(published_id)).await,
            "42501",
        );
        assert_rejects(
            command(&teacher, &remove_call(&other_share)).await,
            "42501",
        );
        assert_eq!(
            command(&teacher, &remove_call(published_id)).await?,
            published
        );
        assert_rejects(access(&learner, published_id, "resource").await, "42501");
        assert_eq!(
            command(&teacher, &share_call(&shared_version, &run, "all")).await?,
            published
        );
        assert_eq!(access(&learner, published_id, "resource").await?, exact);
        assert_rejects(access(&learner, &staff_share, "resource").await, "42501");
        assert_rejects(access(&learner, &client_share, "resource").await, "42501");
        assert_rejects(
            access(&other_client, &client_share, "resource").await,
            "42501",
        );
        assert_rejects(access(&client, &share, "resource").await, "42501");
        assert_rejects(access(&outside, &share, "resource").await, "42501");
        assert_rejects(access(&learner, &other_share, "resource").await, "42501");
        assert_rejects(access(&manager, &newer_version, "resource").await, "42501");
        assert_rejects(
            access(&manager, &unscanned_share, "resource").await,
            "42501",
        );

        db.sql(&format!(
            "update private.course_resources set removed_at=now() where id={}",
            q(&share)
        ))
        .await?;
        assert_rejects(access(&learner, &share, "resource").await, "42501");
        db.sql(&format!(
            "update private.course_resources set removed_at=null where id={}",
            q(&share)
        ))
        .await?;
        db.sql(&format!(
            "update public.documents set deleted_at=now() where id={}",
            q(&document)
        ))
        .await?;
        assert_rejects(access(&manager, &share, "resource").await, "42501");
        db.sql(&format!(
            "update public.documents set deleted_at=null where id={}",
            q(&document)
        ))
        .await?;

        db.actor(
            &manager,
            &format!(
                "{}select public.academy_release_course_instructor({},{},'Fictional assignment release',{})",
                gate("/rpc/academy_release_course_instructor", "POST"),
                q(&run),
                q(assignment["claim_id"].as_str().expect("claim_id")),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_rejects(access(&teacher, &share, "resource").await, "42501");
        assert_rejects(submission_access(&teacher, &learner_draft).await, "42501");
        assert_rejects(
            command(&teacher, &share_call(&shared_version, &run, "all")).await,
            "42501",
        );
        assert_rejects(
            command(&teacher, &remove_call(published_id)).await,
            "42501",
        );
        assert_eq!(access(&learner, &share, "resource").await?, exact);

        let next_release = "cd".repeat(20);
        let mut renewed_terms = terms.clone();
        renewed_terms.release_commit = next_release.clone();
        renewed_terms.issued_at = date(-7)?;
        renew(renewed_terms).await?;
        assert_rejects(db.actor(&manager, &read_sql(&share, "resource")).await, "42501");
        configure(true, &next_release).await?;
        let replacement = db
            .actor_json(
                &manager,
                &format!(
                    "{}select public.academy_assign_course_instructor({},{},{})",
                    gate("/rpc/academy_assign_course_instructor", "POST"),
                    q(&run),
                    q(&teacher),
                    q(&random_uuid()),
                ),
            )
            .await?;
        assert_eq!(replacement["status"], "confirmed");
        assert_eq!(
            command(&teacher, &share_call(&shared_version, &run, "all")).await?,
            published
        );
        let next_submission = reserve_submission(&learner, incoming.len()).await?;
        let next_submission_lease =
            submission_worker(&next_submission, "begin", None, Some(&digest), None).await?;
        let grace_reservation = reserve(&teacher, &random_uuid(), &digest, &run).await?;
        let grace_lease = worker(&grace_reservation, "begin", None, Some(&digest), None).await?;

        // Establish a published grade through the dedicated RPC while the licence is active.
        let gradebook = |who: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_gradebook({},0,20)",
                        gate("/rpc/course_gradebook", "POST"),
                        q(&course),
                    ),
                )
                .await
            }
        };
        let gradebook_history = |who: &str, target: Option<&str>, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.map(str::to_owned);
            let run = run.clone();
            async move {
                let prefix = if with_gate {
                    gate("/rpc/course_gradebook_history", "POST")
                } else {
                    String::new()
                };
                let target_sql = target.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
                db.actor_json(
                    &who,
                    &format!("{prefix}select public.course_gradebook_history({},{target_sql})", q(&run)),
                )
                .await
            }
        };
        let gradebook_export = |who: &str, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let prefix = if with_gate {
                    gate("/rpc/course_gradebook_export", "POST")
                } else {
                    String::new()
                };
                db.actor_json(
                    &who,
                    &format!("{prefix}select public.course_gradebook_export({})", q(&run)),
                )
                .await
            }
        };
        let completion_status = |who: &str, target: Option<&str>, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.map(str::to_owned);
            let run = run.clone();
            async move {
                let prefix = if with_gate {
                    gate("/rpc/course_completion_status", "POST")
                } else {
                    String::new()
                };
                let target_sql = target.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
                db.actor_json(
                    &who,
                    &format!("{prefix}select public.course_completion_status({},{target_sql})", q(&run)),
                )
                .await
            }
        };
        let learning_path = "/rpc/academy_learning_action";
        let learning_call = |name: &str, payload: &Value, version: i64| {
            format!(
                "select public.academy_learning_action({},{},{},{version})",
                q(&run),
                q(name),
                q(&payload.to_string()),
            )
        };
        let learning_action = |who: &str, name: &str, payload: &Value, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let call = learning_call(name, payload, version);
            async move {
                db.actor_json(&who, &format!("{}{call}", gate(learning_path, "POST")))
                    .await
            }
        };

        // The dedicated assignment fixture needs a future session; quiz submissions need a started one.
        db.sql(&format!(
            "update public.course_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour'
      where course_run_id={}",
            q(&run),
        ))
        .await?;
        learning_action(
            &teacher,
            "quiz_config",
            &json!({
                "questions": [{ "prompt": "Which choice matches the lesson?", "options": ["Choice A", "Choice B"], "correct": 0 }],
                "pass_percent": 80,
                "max_attempts": 2,
                "published": true,
            }),
            0,
        )
        .await?;
        let attempt = learning_action(
            &learner,
            "quiz_attempt",
            &json!({ "answers": [0], "request_id": random_uuid() }),
            1,
        )
        .await?;
        assert_eq!(attempt["score"], 100);
        let completion = completion_status(&learner, None, true).await?;
        assert_eq!(completion["quiz_version"], 1);
        assert_eq!(completion["quiz_passed"], true);
        assert_eq!(completion["state"], "pending");
        assert_eq!(completion["verified_count"], 0);
        assert_eq!(
            completion_status(&teacher, Some(&learner), true).await?,
            completion
        );
        assert_rejects(completion_status(&learner, Some(&outside), true).await, "42501");
        assert_rejects(completion_status(&client, Some(&learner), true).await, "42501");

        let policy = json!({ "scheme": "percentage", "bands": [] });
        assert_eq!(
            learning_action(&teacher, "gradebook_policy", &policy, 0).await?["version"],
            1
        );
        let active_gradebook = gradebook(&teacher, &run).await?;
        assert_eq!(active_gradebook["can_manage"], true);
        assert_eq!(active_gradebook["policy"]["version"], 1);
        let active_learner_ids: Vec<Value> = active_gradebook["learners"]
            .as_array()
            .expect("learners")
            .iter()
            .map(|l| l["user_id"].clone())
            .collect();
        assert_eq!(active_learner_ids, vec![json!(learner)]);
        let row = &active_gradebook["learners"][0];
        assert_eq!(row["best_attempt"]["id"], attempt["id"]);
        assert_eq!(
            row["preview"],
            json!({ "grade_percent": 100, "grade_label": null })
        );
        assert_eq!(row["grade"], Value::Null);
        assert_eq!(gradebook(&learner, &run).await?["own_grade"], Value::Null);
        for who in [&client, &outside] {
            assert_rejects(gradebook(who, &run).await, "42501");
        }
        assert_eq!(gradebook(&teacher, &other_run).await?["learners"], json!([]));
        assert_rejects(gradebook(&learner, &other_run).await, "42501");

        let publish = json!({
            "user_id": learner,
            "attempt_id": row["best_attempt"]["id"],
            "expected_revision": 0,
            "reason": "",
        });
        assert_rejects(
            learning_action(&learner, "gradebook_publish", &publish, 1).await,
            "42501",
        );
        assert_rejects(
            learning_action(&teacher, "gradebook_publish", &publish, 0).await,
            "PT409",
        );
        assert_eq!(
            learning_action(&teacher, "gradebook_publish", &publish, 1).await?["revision"],
            1
        );
        let correct = json!({
            "user_id": learner,
            "grade_value": "90",
            "expected_revision": 1,
            "reason": "Fictional reviewed mark",
        });
        assert_eq!(
            learning_action(&teacher, "gradebook_correct", &correct, 1).await?["revision"],
            2
        );
        let published_gradebook = gradebook(&teacher, &run).await?;
        let learner_gradebook = gradebook(&learner, &run).await?;
        let mut mark = published_gradebook["learners"][0]["grade"].clone();
        let correction_reason = mark
            .as_object_mut()
            .expect("grade object")
            .remove("reason")
            .expect("reason");
        assert_eq!(correction_reason, correct["reason"]);
        assert_eq!(mark["revision"], 2);
        assert_eq!(mark["attempt_id"], publish["attempt_id"]);
        assert_eq!(mark["grade_percent"], 90);
        assert_eq!(
            learner_gradebook,
            json!({
                "can_manage": false,
                "policy": null,
                "learners": [],
                "own_grade": mark,
                "total": 0,
                "offset": 0,
                "limit": 20,
            })
        );

        let staff_history = gradebook_history(&teacher, Some(&learner), true).await?;
        let learner_history = gradebook_history(&learner, None, true).await?;
        assert_eq!(staff_history["revisions"][0]["reason"], correct["reason"]);
        let learner_revisions: Vec<Value> = learner_history["revisions"]
            .as_array()
            .expect("revisions")
            .iter()
            .map(|r| r["revision"].clone())
            .collect();
        assert_eq!(learner_revisions, vec![json!(2), json!(1)]);
        assert!(
            learner_history["revisions"]
                .as_array()
                .expect("revisions")
                .iter()
                .all(|rev| rev.as_object().is_some_and(|o| !o.contains_key("reason")))
        );
        assert_rejects(
            gradebook_history(&learner, Some(&outside), true).await,
            "42501",
        );
        assert_rejects(
            gradebook_history(&client, Some(&learner), true).await,
            "42501",
        );
        let staff_export = gradebook_export(&teacher, true).await?;
        let exported_rows: Vec<Value> = staff_export
            .as_array()
            .expect("staff export array")
            .iter()
            .map(|r| json!({ "user_id": r["user_id"], "grade": r["grade"] }))
            .collect();
        assert_eq!(
            exported_rows,
            vec![json!({ "user_id": learner, "grade": mark })]
        );
        assert_rejects(gradebook_export(&learner, true).await, "42501");

        // The portfolio recipient is one named current instructor; licence grace is read-only.
        let portfolio_entry = random_uuid();
        let portfolio = |who: &str, course: Option<&str>, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.map(str::to_owned);
            async move {
                let prefix = if with_gate {
                    gate("/rpc/learning_portfolio", "POST")
                } else {
                    String::new()
                };
                let course_sql = course.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
                db.actor_json(
                    &who,
                    &format!("{prefix}select public.learning_portfolio({course_sql})"),
                )
                .await
            }
        };
        let portfolio_edit = |who: &str, operation: &str, payload: &Value, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let operation = operation.to_owned();
            let payload = payload.clone();
            let portfolio_entry = portfolio_entry.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.learning_portfolio_command({},{},{},{version})",
                        gate("/rpc/learning_portfolio_command", "POST"),
                        q(&portfolio_entry),
                        q(&operation),
                        q(&payload.to_string()),
                    ),
                )
                .await
            }
        };
        let note = json!({
            "title": "Fictional private learning notes",
            "body": "Reviewed practice exercise"
        });
        portfolio_edit(&learner, "save", &note, 0).await?;
        let evidence_digest = "c".repeat(64);
        let reserve_evidence = |with_gate: bool| {
            let db = db.clone();
            let learner = learner.clone();
            let evidence_digest = evidence_digest.clone();
            async move {
                let prefix = if with_gate {
                    gate("/rpc/reserve_learning_portfolio_evidence", "POST")
                } else {
                    String::new()
                };
                db.actor_json(
                    &learner,
                    &format!(
                        "{prefix}select public.reserve_learning_portfolio_evidence('academy-portfolio.txt','text/plain',12,{},{})",
                        q(&random_uuid()),
                        q(&evidence_digest),
                    ),
                )
                .await
            }
        };
        let evidence = reserve_evidence(true).await?;
        let evidence_doc_id = evidence["document_id"]
            .as_str()
            .expect("evidence document_id");
        let evidence_ver_id = evidence["version_id"]
            .as_str()
            .expect("evidence version_id");
        let evidence_status = || {
            let db = db.clone();
            let learner = learner.clone();
            let doc_id = evidence_doc_id.to_owned();
            let ver_id = evidence_ver_id.to_owned();
            async move {
                db.actor_json(
                    &learner,
                    &format!(
                        "{}select public.learning_portfolio_evidence_upload_status({},{})",
                        gate("/rpc/learning_portfolio_evidence_upload_status", "POST"),
                        q(&doc_id),
                        q(&ver_id),
                    ),
                )
                .await
            }
        };
        assert_eq!(evidence_status().await?["document"]["status"], "quarantined");
        assert_rejects(
            portfolio_edit(
                &learner,
                "link",
                &json!({ "version_id": evidence["version_id"] }),
                1,
            )
            .await,
            "42501",
        );
        db.sql(&format!(
            "update public.documents set status='clean' where id={};
      update public.document_versions set status='clean', sha256={},
        scanner_version='Luminovia file format validation v1' where id={};",
            q(evidence_doc_id),
            q(&evidence_digest),
            q(evidence_ver_id),
        ))
        .await?;
        portfolio_edit(
            &learner,
            "link",
            &json!({ "version_id": evidence["version_id"] }),
            1,
        )
        .await?;
        let receipt = portfolio_edit(
            &learner,
            "share",
            &json!({ "course_id": run, "teacher_id": teacher }),
            2,
        )
        .await?;
        let receipt_share_id = receipt["share_id"].as_str().expect("share_id");
        let academy_evidence = |who: &str, target: &str, shared: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.to_owned();
            let ver_id = evidence_ver_id.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.learning_portfolio_evidence_access({},2,{shared},{})",
                        gate("/rpc/learning_portfolio_evidence_access", "POST"),
                        q(&target),
                        q(&ver_id),
                    ),
                )
                .await
            }
        };
        assert_eq!(
            academy_evidence(&teacher, receipt_share_id, true).await?["name"],
            "academy-portfolio.txt"
        );
        assert_eq!(
            academy_evidence(&learner, &portfolio_entry, false).await?["sha256"],
            evidence_digest
        );
        assert_rejects(
            academy_evidence(&manager, receipt_share_id, true).await,
            "42501",
        );
        let shared_portfolio = portfolio(&teacher, Some(&run), true).await?;
        assert_eq!(shared_portfolio["shares"][0]["id"], receipt["share_id"]);
        assert_eq!(shared_portfolio["shares"][0]["body"], note["body"]);
        assert_rejects(portfolio(&manager, Some(&run), true).await, "42501");
        assert_eq!(portfolio(&teacher, None, true).await?["entries"], json!([]));
        let personal_portfolio = portfolio(&learner, None, true).await?;

        let weighted = |who: &str, target: Option<&str>, with_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let target = target.map(str::to_owned);
            let run = run.clone();
            async move {
                let prefix = if with_gate {
                    gate("/rpc/course_weighted_gradebook", "POST")
                } else {
                    String::new()
                };
                let target_sql = target.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
                db.actor_json(
                    &who,
                    &format!("{prefix}select public.course_weighted_gradebook({},{target_sql})", q(&run)),
                )
                .await
            }
        };
        let weighted_write = |who: &str, action_name: &str, version: i64, payload: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let action_name = action_name.to_owned();
            let payload = payload.clone();
            let run = run.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_weighted_gradebook_command({},{},{},{version})",
                        gate("/rpc/course_weighted_gradebook_command", "POST"),
                        q(&run),
                        q(&action_name),
                        q(&payload.to_string()),
                    ),
                )
                .await
            }
        };
        let grade_inbox = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                let inbox = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.notification_inbox()",
                            gate("/rpc/notification_inbox", "POST")
                        ),
                    )
                    .await?;
                let items = inbox["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .filter(|item| item["kind"] == "course_weighted_grade_released")
                    .cloned()
                    .collect::<Vec<_>>();
                Ok::<Vec<Value>, QaError>(items)
            }
        };

        let cat0_id = random_uuid();
        let cat1_id = random_uuid();
        let weighted_policy = json!({
            "threshold": 80,
            "missing_required": "block",
            "separate_reviewer": false,
            "categories": [
                { "id": cat0_id, "label": "Programme marks" },
                { "id": cat1_id, "label": "Assessment", "parent_id": cat0_id },
            ],
            "items": [{ "key": "quiz", "weight": 100, "treatment": "required", "category_id": cat1_id }],
        });
        let mut reversed_policy = weighted_policy.clone();
        let reversed_cats: Vec<Value> = weighted_policy["categories"]
            .as_array()
            .expect("categories")
            .iter()
            .rev()
            .cloned()
            .collect();
        reversed_policy["categories"] = Value::Array(reversed_cats);
        assert_rejects(
            weighted_write(&teacher, "policy", 0, &reversed_policy).await,
            "22023",
        );
        assert_rejects(
            weighted_write(&learner, "policy", 0, &weighted_policy).await,
            "42501",
        );
        weighted_write(&teacher, "policy", 0, &weighted_policy).await?;
        let weighted_preview = weighted(&teacher, Some(&learner), true).await?;
        assert_eq!(weighted_preview["preview"]["percent"].as_f64(), Some(90.0));
        let weighted_learner = json!({
            "user_id": learner,
            "expected_review": 0,
            "expected_release": 0,
        });
        let mut review_payload = weighted_learner.clone();
        review_payload["reason"] = json!("");
        review_payload["fingerprint"] = weighted_preview["fingerprint"].clone();
        weighted_write(&teacher, "review", 1, &review_payload).await?;
        assert_eq!(weighted(&learner, None, true).await?["history"], json!([]));
        assert_eq!(grade_inbox(&learner).await?, Vec::<Value>::new());
        let mut release_payload = weighted_learner.clone();
        release_payload["expected_review"] = json!(1);
        weighted_write(&teacher, "release", 1, &release_payload).await?;
        let weighted_released = weighted(&learner, None, true).await?;
        assert_eq!(
            weighted_released["history"][0]["result"]["percent"].as_f64(),
            Some(90.0)
        );
        assert_eq!(
            weighted_released["history"][0]["result"]["categories"],
            weighted_policy["categories"]
        );
        assert_eq!(
            weighted_released["history"][0]["result"]["components"][0]["category_id"],
            weighted_policy["categories"][1]["id"]
        );
        let released_receipt = grade_inbox(&learner).await?;
        assert_eq!(released_receipt.len(), 1);
        assert_eq!(
            released_receipt[0]["href"],
            format!("/courses/{run}/workspace#course-weighted-gradebook")
        );
        assert_eq!(grade_inbox(&teacher).await?, Vec::<Value>::new());
        assert_rejects(weighted(&client, Some(&learner), true).await, "42501");

        // Use a retained ended exam to exercise the dedicated import licence and
        // its current teacher and learner scope without waiting on wall time.
        db.sql(&format!(
            "insert into private.course_exam_settings(run_id,required,version,updated_by)
      values ({run},true,1,{manager}) on conflict (run_id) do update set required=true;
      insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)
      values ({run},'Fictional exam grade import',now()-interval '4 hours',now()-interval '3 hours',now()-interval '2 hours',50);",
            run = q(&run),
            manager = q(&manager),
        ))
        .await?;
        let import_exam = |who: &str, version: i64, expected: Option<i64>, score: i64, via_gate: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let learner = learner.clone();
            async move {
                let prefix = if via_gate {
                    gate("/rpc/import_course_exam_grades", "POST")
                } else {
                    String::new()
                };
                let rows = json!([{
                    "participant_id": learner,
                    "expected_score": expected,
                    "score": score,
                }]);
                db.actor(
                    &who,
                    &format!(
                        "{prefix}select public.import_course_exam_grades({},{version},{}::jsonb)",
                        q(&run),
                        q(&rows.to_string()),
                    ),
                )
                .await
            }
        };
        assert_rejects(import_exam(&client, 1, None, 79, true).await, "42501");
        assert_eq!(import_exam(&teacher, 1, None, 79, true).await?, "1");
        assert_eq!(
            db.sql(&format!(
                "select score from private.course_exam_results where run_id={} and participant_id={}",
                q(&run),
                q(&learner),
            ))
            .await?,
            "79"
        );

        let mut grace_terms = terms.clone();
        grace_terms.release_commit = next_release.clone();
        grace_terms.issued_at = date(-6)?;
        grace_terms.expires_at = date(-2)?;
        renew(grace_terms).await?;

        assert_eq!(
            portfolio(&teacher, Some(&run), true).await?,
            shared_portfolio
        );
        assert_eq!(portfolio(&learner, None, true).await?, personal_portfolio);
        assert_eq!(
            academy_evidence(&teacher, receipt_share_id, true).await?["name"],
            "academy-portfolio.txt"
        );
        assert_eq!(
            academy_evidence(&learner, &portfolio_entry, false).await?["sha256"],
            evidence_digest
        );
        assert_rejects(reserve_evidence(true).await, "42501");
        assert_rejects(reserve_evidence(false).await, "42501");
        assert_rejects(evidence_status().await, "42501");
        assert_rejects(
            portfolio_edit(
                &learner,
                "unlink",
                &json!({ "version_id": evidence["version_id"] }),
                2,
            )
            .await,
            "42501",
        );
        assert_rejects(
            portfolio_edit(
                &learner,
                "revoke",
                &json!({ "share_id": receipt["share_id"] }),
                0,
            )
            .await,
            "42501",
        );
        assert_rejects(
            portfolio_edit(&learner, "archive", &json!({ "state_revision": 0 }), 2).await,
            "42501",
        );
        assert_rejects(
            db.actor(
                &learner,
                &format!(
                    "select public.learning_portfolio_command({},'archive','{{\"state_revision\":0}}',2)",
                    q(&portfolio_entry)
                ),
            )
            .await,
            "42501",
        );
        assert_eq!(weighted(&learner, None, true).await?, weighted_released);
        assert_rejects(import_exam(&teacher, 2, Some(79), 80, true).await, "42501");
        assert_rejects(
            import_exam(&teacher, 2, Some(79), 80, false).await,
            "42501",
        );
        assert_eq!(grade_inbox(&learner).await?, released_receipt);
        assert_eq!(
            weighted(&teacher, Some(&learner), true).await?["can_manage"],
            false
        );
        assert_rejects(
            weighted_write(&teacher, "policy", 1, &weighted_policy).await,
            "42501",
        );
        let mut grace_gradebook = published_gradebook.clone();
        grace_gradebook["can_manage"] = json!(false);
        assert_eq!(gradebook(&teacher, &run).await?, grace_gradebook);
        assert_eq!(gradebook(&learner, &run).await?, learner_gradebook);
        assert_eq!(
            gradebook_history(&teacher, Some(&learner), true).await?,
            staff_history
        );
        assert_eq!(
            gradebook_history(&learner, None, true).await?,
            learner_history
        );
        assert_eq!(gradebook_export(&teacher, true).await?, staff_export);
        assert_eq!(completion_status(&learner, None, true).await?, completion);
        assert_eq!(
            completion_status(&teacher, Some(&learner), true).await?,
            completion
        );

        // Both the request gate and the dedicated command enforce read-only grace.
        let mut publish_again = publish.clone();
        publish_again["expected_revision"] = json!(2);
        publish_again["reason"] = json!("Reviewed again");
        let mut correct_again = correct.clone();
        correct_again["expected_revision"] = json!(2);
        for (name, payload) in [
            ("gradebook_policy", &policy),
            ("gradebook_publish", &publish_again),
            ("gradebook_correct", &correct_again),
        ] {
            assert_rejects(learning_action(&teacher, name, payload, 1).await, "42501");
            assert_rejects(
                db.actor(&teacher, &learning_call(name, payload, 1)).await,
                "42501",
            );
        }
        assert_eq!(gradebook(&teacher, &run).await?, grace_gradebook);
        assert_eq!(access(&learner, &share, "resource").await?, exact);
        assert_rejects(
            command(&teacher, &share_call(&shared_version, &run, "all")).await,
            "42501",
        );
        assert_rejects(reserve(&teacher, &upload_id, &digest, &run).await, "42501");

        let grace_materials = search(&teacher, "material").await?;
        let grace_rows = grace_materials.as_array().expect("grace materials array");
        assert!(grace_rows.iter().any(|r| r["id"] == share));
        assert!(grace_rows.iter().all(|r| r["can_upload"] == false));
        assert!(grace_rows.iter().all(|r| r["can_edit_metadata"] == false));
        assert_eq!(
            search(&teacher, "master").await?[0]["can_edit_metadata"],
            false
        );
        assert_rejects(
            revise(&teacher, &share, true, &archive, 4).await,
            "42501",
        );
        assert_rejects(
            revise(&teacher, &share, true, &metadata, 0).await,
            "42501",
        );
        assert_rejects(
            revise(&teacher, &share, false, &metadata, 0).await,
            "42501",
        );
        assert_rejects(enrolment_gate(&manager).await, "42501");

        let grace_page = submissions(&learner).await?;
        assert_eq!(grace_page["can_upload"], false);
        assert_eq!(grace_page["entries"][0]["can_withdraw"], false);
        assert_eq!(submissions(&client).await?["can_manage"], false);
        assert_eq!(
            submission_access(&learner, &learner_draft).await?["sha256"],
            digest
        );
        assert_eq!(storage_path(&learner_draft).await?, expected_path);
        assert_rejects(set_submissions(&client, false).await, "42501");
        assert_rejects(
            withdraw_submission(&learner, &learner_draft).await,
            "42501",
        );
        assert_rejects(reserve_submission(&learner, incoming.len()).await, "42501");
        assert_rejects(
            submission_worker(
                &next_submission,
                "clean",
                Some(&next_submission_lease),
                Some(&digest),
                Some(fresh),
            )
            .await,
            "42501",
        );
        submission_worker(
            &next_submission,
            "end",
            Some(&next_submission_lease),
            None,
            None,
        )
        .await?;
        assert_rejects(upload_status(&teacher, &staging, &run).await, "42501");
        assert_rejects(
            worker(
                &grace_reservation,
                "clean",
                Some(&grace_lease),
                Some(&digest),
                Some(fresh),
            )
            .await,
            "42501",
        );
        worker(&grace_reservation, "end", Some(&grace_lease), None, None).await?;
        assert_rejects(db.actor(&teacher, &remove_call(published_id)).await, "42501");

        let mut expired_terms = terms.clone();
        expired_terms.release_commit = next_release;
        expired_terms.issued_at = date(-5)?;
        expired_terms.expires_at = date(-2)?;
        expired_terms.grace_until = date(-1)?;
        renew(expired_terms).await?;

        assert_rejects(portfolio(&learner, None, true).await, "42501");
        assert_rejects(portfolio(&teacher, Some(&run), false).await, "42501");
        assert_rejects(
            portfolio_edit(
                &learner,
                "delete",
                &json!({ "state_revision": 0, "title": note["title"] }),
                1,
            )
            .await,
            "42501",
        );
        assert_rejects(weighted(&learner, None, true).await, "42501");
        assert_rejects(grade_inbox(&learner).await, "42501");
        assert_rejects(
            weighted(&teacher, Some(&learner), false).await,
            "42501",
        );
        assert_rejects(access(&learner, &share, "resource").await, "42501");
        assert_rejects(search(&learner, "material").await, "42501");
        assert_rejects(submissions(&learner).await, "42501");
        assert_rejects(gradebook(&learner, &run).await, "42501");
        for with_gate in [true, false] {
            assert_rejects(
                gradebook_history(&teacher, Some(&learner), with_gate).await,
                "42501",
            );
            assert_rejects(
                completion_status(&learner, None, with_gate).await,
                "42501",
            );
            assert_rejects(gradebook_export(&teacher, with_gate).await, "42501");
        }
        assert_rejects(gradebook(&teacher, &run).await, "42501");
        assert_eq!(storage_path(&learner_draft).await?, "");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_submission_offboard where version_id={}",
                q(learner_draft["version_id"].as_str().expect("version_id")),
            ))
            .await?,
            "1"
        );
        assert_rejects(db.actor(&manager, &read_sql(&share, "resource")).await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_resources
      where id={} and version_id={} and removed_at is null",
                q(&share),
                q(&shared_version),
            ))
            .await?,
            "1"
        );

        println!(
            "PASS {edition} exact course materials, private learner submissions, signed quotas, gradebook, grace and expiry"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_document() {
    if !require_portal_test_mode("db_academy_course_document") {
        return;
    }
    for edition in ["customer-self-hosted", "customer-managed"] {
        run_academy_course_document_edition(edition)
            .await
            .expect("db_academy_course_document failed");
    }
}
