//! Ported from `scripts/qualification-passport-db-tests.mjs`.
//! Real isolated PostgreSQL proves own-only passport facts, provenance and
//! revocation without changing ordinary accounts, document bytes or attestations.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn passport(
    db: &TestDatabase,
    who: &str,
    locale: &str,
    as_of: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select public.own_qualification_passport({},{})",
                q(locale),
                q(as_of),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn find_qualification<'a>(result: &'a Value, topic_id: &str) -> &'a Value {
    result["data"]["qualifications"]
        .as_array()
        .expect("qualifications array")
        .iter()
        .find(|x| x["topic_id"].as_str() == Some(topic_id))
        .expect("qualification entry for topic_id")
}

#[tokio::test]
async fn db_qualification_passport() {
    if !qa::require_portal_test_mode("db_qualification_passport") {
        return;
    }

    with_default_test_database("passport", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let learner = random_uuid();
        let verified = random_uuid();
        let expired = random_uuid();
        let unverified = random_uuid();
        let doc = random_uuid();
        let version = random_uuid();

        let users_values = [&teacher, &peer, &admin, &learner]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email)values{users_values};
    insert into public.user_roles(user_id,role)values({teacher},'lecturer'),({peer},'lecturer'),({admin},'admin'),({learner},'participant');
    update public.profiles set display_name='Fictional Passport Teacher',phone='PRIVATE PHONE',time_zone='Europe/Berlin' where id={teacher};
    insert into public.topics(id,label_de,label_en,kind)values({verified},'Geprüftes Fach','Verified topic','topic'),({expired},'Abgelaufenes Fach','Expired topic','topic'),({unverified},'Eigene Auswahl','Own selection','topic');
    insert into public.lecturer_topics(user_id,topic_id,verified,valid_until)values({teacher},{verified},true,null),({teacher},{expired},true,now()-interval '1 day'),({teacher},{unverified},false,null);
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({doc},{teacher},{teacher},'personal','certificate','Exact certificate.txt','text/plain',3,'clean',{doc_client});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({version},{doc},{teacher},{ver_client},1,'PRIVATE/OBJECT/PATH','Exact certificate.txt','text/plain',3,'clean',repeat('a',64));",
            teacher = q(&teacher),
            peer = q(&peer),
            admin = q(&admin),
            learner = q(&learner),
            verified = q(&verified),
            expired = q(&expired),
            unverified = q(&unverified),
            doc = q(&doc),
            version = q(&version),
            doc_client = q(&random_uuid()),
            ver_client = q(&random_uuid()),
        ))
        .await?;

        let stamp = db.sql("select now()::text").await?;

        let mut result = passport(&db, &teacher, "de", &stamp, "aal1").await?;
        let statuses: BTreeSet<&str> = result["data"]["qualifications"]
            .as_array()
            .expect("qualifications array")
            .iter()
            .filter_map(|x| x["status"].as_str())
            .collect();
        assert_eq!(
            statuses,
            BTreeSet::from(["verified", "expired", "unverified"])
        );
        assert_eq!(find_qualification(&result, &verified)["attestation"], Value::Null);
        assert_eq!(
            passport(&db, &teacher, "de", &stamp, "aal1").await?,
            result
        );

        let hash = result["hash"].as_str().expect("hash string");
        assert!(
            hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "expected 64-char lowercase hex hash, got {hash}"
        );
        let data_json = serde_json::to_string(&result["data"])?;
        assert_eq!(
            db.sql(&format!(
                "select encode(sha256(convert_to({}::jsonb::text,'UTF8')),'hex')",
                q(&data_json),
            ))
            .await?,
            hash
        );
        assert!(!result.to_string().contains("PRIVATE"));
        println!(
            "PASS Exact current states, honest legacy unknown provenance, stable facts/hash and no contact/storage leakage"
        );

        assert_rejects(passport(&db, &admin, "de", &stamp, "aal1").await, "42501");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'lecturer')",
            q(&admin),
        ))
        .await?;
        for who in [&peer, &admin] {
            assert_eq!(
                passport(&db, who, "en", &stamp, "aal1").await?["data"]["qualifications"],
                json!([])
            );
        }
        assert_rejects(passport(&db, &learner, "de", &stamp, "aal1").await, "42501");
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.own_qualification_passport(text,timestamptz)','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('service_role','public.own_qualification_passport(text,timestamptz)','execute')")
                .await?,
            "f"
        );
        println!(
            "PASS Explicit lecturers export only themselves; permission administrator alone, participant, anonymous and service role denied"
        );

        let bound = db
            .actor_json(
                &teacher,
                &format!(
                    "select public.save_qualification_evidence({},{},0,{})",
                    q(&verified),
                    q(&version),
                    q(&random_uuid()),
                ),
            )
            .await?;
        let evidence_id = bound["evidence"]["id"]
            .as_str()
            .expect("evidence id string");
        db.actor_with_aal(
            &admin,
            "aal1",
            &format!(
                "select public.attest_qualification({},{},true,null,{},1,{})",
                q(&teacher),
                q(&verified),
                q(evidence_id),
                q(&random_uuid()),
            ),
        )
        .await?;

        result = passport(&db, &teacher, "de", &stamp, "aal1").await?;
        let entry = find_qualification(&result, &verified);
        let expected_sha = "a".repeat(64);
        assert_eq!(entry["current_evidence_status"], "available");
        assert_eq!(entry["current_evidence"]["sha256"], expected_sha);
        assert_eq!(entry["attestation"]["basis"], "document_evidence");
        assert_eq!(entry["attestation"]["evidence_sha256"], expected_sha);
        assert!(
            entry["attestation"]["at"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected truthy attestation.at, got {:?}",
            entry["attestation"]["at"]
        );
        let prior = result["hash"].as_str().expect("prior hash").to_owned();

        db.actor(
            &teacher,
            &format!(
                "select public.save_qualification_evidence({},null,2,{})",
                q(&verified),
                q(&random_uuid()),
            ),
        )
        .await?;
        result = passport(&db, &teacher, "de", &stamp, "aal1").await?;
        let entry = find_qualification(&result, &verified);
        assert_eq!(entry["status"], "verified");
        assert_eq!(entry["current_evidence_status"], "none");
        assert_eq!(entry["current_evidence"], Value::Null);
        assert_eq!(entry["attestation"]["evidence_withdrawn"], true);
        assert_ne!(result["hash"].as_str().expect("new hash"), prior);
        println!(
            "PASS Exact certificate provenance stays historical after withdrawal; export never silently changes verification"
        );

        db.actor(
            &teacher,
            &format!(
                "select public.save_qualification_evidence({},{},3,{})",
                q(&verified),
                q(&version),
                q(&random_uuid()),
            ),
        )
        .await?;
        db.sql(&format!(
            "update public.document_versions
         set status='rejected'
         where id = {}",
            q(&version),
        ))
        .await?;
        let refreshed = passport(&db, &teacher, "de", &stamp, "aal1").await?;
        let entry = find_qualification(&refreshed, &verified);
        assert_eq!(entry["current_evidence_status"], "unavailable");
        assert_eq!(entry["current_evidence"], Value::Null);
        println!(
            "PASS Removed/rejected current evidence no longer exposes a current proof projection"
        );

        for (locale, as_of) in [
            ("fr", stamp.as_str()),
            ("de", "2000-01-01T00:00Z"),
            ("de", "2099-01-01T00:00Z"),
            ("de", "infinity"),
        ] {
            assert_rejects(
                passport(&db, &teacher, locale, as_of, "aal1").await,
                "22023",
            );
        }

        let english = passport(&db, &teacher, "en", &stamp, "aal1").await?;
        assert_eq!(english["data"]["locale"], "en");
        db.sql(&format!(
            "update public.profiles
               set active= false
               where id = {}",
            q(&teacher),
        ))
        .await?;
        assert_rejects(passport(&db, &teacher, "de", &stamp, "aal1").await, "42501");
        println!(
            "PASS Bounded current server timestamp, strict DE/EN selection and immediate suspension refusal"
        );
        println!("5 qualification passport PostgreSQL groups passed");
        Ok(())
    })
    .await
    .expect("db_qualification_passport failed");
}
