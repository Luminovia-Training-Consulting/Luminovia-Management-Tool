//! Ported from `scripts/profile-topic-visibility-db-tests.mjs`.
//! Directory expertise visibility on real PostgreSQL with isolated fictional roles.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn call_json(
    db: &TestDatabase,
    who: &str,
    statement: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db.actor_with_aal(who, aal, statement).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn profile(db: &TestDatabase, who: &str, target: &str, aal: &str) -> Result<Value, QaError> {
    call_json(
        db,
        who,
        &format!("select public.person_profile({})", q(target)),
        aal,
    )
    .await
}

async fn directory(
    db: &TestDatabase,
    who: &str,
    topic_id: Option<&str>,
    aal: &str,
) -> Result<Value, QaError> {
    let topic_arg = topic_id.map_or_else(|| "null".to_owned(), q);
    call_json(
        db,
        who,
        &format!("select public.people_directory('','',{topic_arg})"),
        aal,
    )
    .await
}

fn directory_contains(entries: &Value, target_id: &str) -> bool {
    entries.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["id"].as_str() == Some(target_id))
    })
}

async fn preference(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    call_json(db, who, "select public.profile_topic_preferences()", "aal1").await
}

async fn save(db: &TestDatabase, who: &str, value: bool, version: i64) -> Result<Value, QaError> {
    call_json(
        db,
        who,
        &format!("select public.save_profile_topic_preferences({value},{version})"),
        "aal1",
    )
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_profile_topic_visibility() {
    if !qa::require_portal_test_mode("db_profile_topic_visibility") {
        return;
    }

    with_default_test_database("profile_topic_visibility", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let client = random_uuid();
        let topic = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values({},'owner@example.invalid'),({},'peer@example.invalid'),({},'admin@example.invalid'),({},'client@example.invalid');\n insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin'),({},'client');\n insert into public.topics(id,label_de,label_en,kind) values({},'Fiktives Thema','Fictional topic','topic');\n insert into public.lecturer_topics(user_id,topic_id,verified) values({},{},true);",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&client),
            q(&owner),
            q(&peer),
            q(&admin),
            q(&client),
            q(&topic),
            q(&owner),
            q(&topic),
        ))
        .await?;

        assert_eq!(preference(&db, &owner).await?["visible"], true);

        // Neither the peer profile nor a topic-directory filter can disclose the
        // qualification, even when the owner's company sharing preference is on.
        assert_eq!(profile(&db, &peer, &owner, "aal1").await?["topics"], json!([]));
        assert!(!directory_contains(
            &directory(&db, &peer, Some(&topic), "aal1").await?,
            &owner,
        ));
        assert!(directory_contains(
            &directory(&db, &admin, Some(&topic), "aal1").await?,
            &owner,
        ));

        assert_eq!(save(&db, &owner, false, 0).await?["version"], 1);
        assert_eq!(profile(&db, &peer, &owner, "aal1").await?["topics"], json!([]));
        assert!(!directory_contains(
            &directory(&db, &peer, Some(&topic), "aal1").await?,
            &owner,
        ));

        let peer_directory = directory(&db, &peer, None, "aal1").await?;
        let entry = peer_directory
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(owner.as_str())))
            .expect("owner entry must be present in peer directory");
        assert_eq!(entry["topics"], json!([]));

        assert_eq!(
            profile(&db, &owner, &owner, "aal1").await?["topics"][0]["id"],
            topic.as_str()
        );
        assert_eq!(
            profile(&db, &admin, &owner, "aal1").await?["topics"][0]["id"],
            topic.as_str()
        );
        assert_eq!(
            profile(&db, &admin, &owner, "aal1").await?["topics"],
            profile(&db, &admin, &owner, "aal2").await?["topics"],
            "Current qualification permission applies equally to password-only and higher-assurance sessions"
        );

        assert_eq!(
            db.actor(
                &peer,
                &format!(
                    "select count(*)\n             from public.lecturer_topics\n             where user_id = {}",
                    q(&owner)
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor_with_aal(
                &admin,
                "aal2",
                &format!(
                    "select count(*)\n             from public.lecturer_topics\n             where user_id = {}",
                    q(&owner)
                ),
            )
            .await?,
            "1"
        );

        assert_err_matches(profile(&db, &client, &owner, "aal1").await, "42501");
        assert_err_matches(
            db.actor(
                &peer,
                &format!(
                    "select public.save_profile_topic_preferences(false,1,{})",
                    q(&owner)
                ),
            )
            .await,
            "42883",
        );
        assert_err_matches(save(&db, &owner, true, 0).await, "40001");

        let (r1, r2) = tokio::join!(save(&db, &owner, true, 1), save(&db, &owner, false, 1));
        let concurrent = [r1, r2];
        assert_eq!(concurrent.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            concurrent
                .iter()
                .filter(|r| matches!(r, Err(err) if err.matches("40001")))
                .count(),
            1
        );

        let saved = preference(&db, &owner).await?;
        assert_eq!(saved["version"], 2);
        assert_eq!(profile(&db, &peer, &owner, "aal1").await?["topics"], json!([]));
        assert_eq!(
            profile(&db, &owner, &owner, "aal1").await?["topics"][0]["id"],
            topic.as_str()
        );
        assert_eq!(
            call_json(
                &db,
                &owner,
                "select public.contact_visibility_preferences()",
                "aal1"
            )
            .await?["version"],
            0,
            "independent contact version"
        );

        db.sql(&format!(
            "update public.profiles\n               set active= false\n               where id = {}",
            q(&owner)
        ))
        .await?;
        assert_err_matches(save(&db, &owner, false, 2).await, "42501");
        assert_err_matches(preference(&db, &owner).await, "42501");

        println!(
            "PASS profile/topic privacy, filter isolation, current MFA, independent settings, forged calls, suspension and concurrent CAS"
        );
        Ok(())
    })
    .await
    .expect("db_profile_topic_visibility failed");
}
