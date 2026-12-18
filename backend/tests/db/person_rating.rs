//! Ported from `scripts/person-rating-db-tests.mjs`.
//! Ratings are scoped to visible active accounts and private to the two actors.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn rating(db: &TestDatabase, user: &str, person: &str) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!(
            "select coalesce(public.person_rating({}), 'null'::jsonb)",
            q(person)
        ),
    )
    .await
}

async fn save(
    db: &TestDatabase,
    user: &str,
    person: &str,
    stars: i64,
    comment: Option<&str>,
) -> Result<Value, QaError> {
    let comment_sql = match comment {
        Some(c) => q(c),
        None => "null".to_owned(),
    };
    db.actor_json(
        user,
        &format!(
            "select public.save_person_rating({},{stars},{comment_sql})",
            q(person)
        ),
    )
    .await
}

async fn participant_gate(
    db: &TestDatabase,
    actor_id: &str,
    path: &str,
    method: &str,
    profile: &str,
) -> Result<String, QaError> {
    let headers = json!({
        "accept-profile": profile,
        "content-profile": profile,
    })
    .to_string();
    db.actor(
        actor_id,
        &format!(
            "\n      set local request.path={};\n      set local request.method={};\n      set local request.headers={};\n      select public.require_portal_access();\n    ",
            q(path),
            q(method),
            q(&headers),
        ),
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
async fn db_person_rating() {
    if !qa::require_portal_test_mode("db_person_rating") {
        return;
    }

    with_default_test_database("person_rating", |db| async move {
        let lecturer = random_uuid();
        let administrator = random_uuid();
        let colleague = random_uuid();
        let unconnected = random_uuid();

        let user_rows = [&lecturer, &administrator, &colleague, &unconnected]
            .into_iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at)\n    values {user_rows};\n    insert into public.user_roles(user_id,role) values\n      ({},'admin'),({},'lecturer'),\n      ({},'lecturer'),({},'participant');\n  ",
            q(&administrator),
            q(&lecturer),
            q(&colleague),
            q(&unconnected),
        ))
        .await?;

        assert_eq!(
            rating(&db, &lecturer, &administrator).await?,
            json!({
                "stars": null,
                "comment": "",
            })
        );
        assert_eq!(rating(&db, &unconnected, &administrator).await?, Value::Null);
        assert_err_matches(
            save(&db, &unconnected, &administrator, 5, Some("Out of scope")).await,
            "42501",
        );
        assert_err_matches(
            save(&db, &lecturer, &lecturer, 5, Some("Self rating")).await,
            "42501",
        );
        assert_err_matches(
            save(&db, &lecturer, &administrator, 0, Some("")).await,
            "22023",
        );
        assert_err_matches(
            save(&db, &lecturer, &administrator, 6, Some("")).await,
            "22023",
        );
        assert_err_matches(
            save(&db, &lecturer, &administrator, 1, Some(&"x".repeat(2001))).await,
            "22023",
        );
        assert_err_matches(
            db.actor(&lecturer, "select * from private.person_ratings").await,
            "42501",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon', 'public.person_rating(uuid)', 'EXECUTE')",
            )
            .await?,
            "f"
        );

        assert_eq!(
            save(&db, &lecturer, &administrator, 4, Some("  First review  ")).await?,
            json!({
                "stars": 4,
                "comment": "First review",
            })
        );
        let admin_rating = rating(&db, &administrator, &administrator).await?;
        let first = &admin_rating["received"][0];
        let mut first_keys: Vec<&str> = first
            .as_object()
            .expect("received[0] object")
            .keys()
            .map(String::as_str)
            .collect();
        first_keys.sort();
        assert_eq!(first_keys, vec!["comment", "id", "stars"]);
        assert_eq!(first["comment"], "First review");
        let first_id = first["id"].as_str().expect("first id").to_owned();

        // Re-rating the same account edits the existing record and preserves its UUID.
        assert_eq!(
            save(&db, &lecturer, &administrator, 5, Some("Second review")).await?,
            json!({
                "stars": 5,
                "comment": "Second review",
            })
        );
        assert_eq!(
            rating(&db, &lecturer, &administrator).await?,
            json!({
                "stars": 5,
                "comment": "Second review",
            })
        );
        assert_eq!(
            rating(&db, &colleague, &administrator).await?,
            json!({
                "stars": null,
                "comment": "",
            })
        );
        assert_eq!(
            rating(&db, &administrator, &administrator).await?["received"],
            json!([
                { "id": first_id, "stars": 5, "comment": "Second review" }
            ])
        );
        assert_eq!(
            save(&db, &administrator, &lecturer, 3, None).await?,
            json!({
                "stars": 3,
                "comment": "",
            })
        );
        let lecturer_received = rating(&db, &lecturer, &lecturer).await?;
        let received_pairs: Vec<Vec<Value>> = lecturer_received["received"]
            .as_array()
            .expect("received array")
            .iter()
            .map(|entry| vec![entry["stars"].clone(), entry["comment"].clone()])
            .collect();
        assert_eq!(received_pairs, vec![vec![json!(3), json!("")]]);

        participant_gate(&db, &unconnected, "/rpc/person_rating", "POST", "public").await?;
        participant_gate(&db, &unconnected, "/rpc/save_person_rating", "POST", "public").await?;
        assert_err_matches(
            participant_gate(&db, &unconnected, "/rpc/person_rating", "GET", "public").await,
            "42501",
        );
        assert_err_matches(
            participant_gate(&db, &unconnected, "/rpc/save_person_rating", "POST", "private")
                .await,
            "42501",
        );

        let peer = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let room = random_uuid();
        let participant_sql = [&unconnected, &peer]
            .into_iter()
            .map(|id| {
                let link = random_uuid();
                format!(
                    "\n        insert into private.company_participant_link_requests\n          (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)\n          select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'\n          from public.profiles where id={};\n        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)\n          values ({},{},'active',{},{},now());\n        insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n          values ({},{},'enrolled',{});\n        insert into public.chat_members(room_id,user_id) values ({},{});\n      ",
                    q(&link),
                    q(&organisation),
                    q(&administrator),
                    q(&random_uuid()),
                    q(id),
                    q(&organisation),
                    q(id),
                    q(&link),
                    q(&administrator),
                    q(&run),
                    q(id),
                    q(&administrator),
                    q(&room),
                    q(id),
                )
            })
            .collect::<Vec<_>>()
            .join("");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values ({},{},now());\n    insert into public.user_roles(user_id,role) values ({},'participant');\n    insert into public.organisations(id,name) values ({},'Fictional Rating Company');\n    insert into private.company_premium_settings(organisation_id,enabled) values ({},true)\n      on conflict (organisation_id) do update set enabled=true;\n    insert into public.course_templates(id,title) values ({},'Fictional Ratings Course');\n    insert into public.course_runs(id,template_id,organisation_id,published)\n      values ({},{},{},true);\n    insert into public.chat_rooms(id,kind,course_run_id) values ({},'participant_course',{});\n    {participant_sql}\n  ",
            q(&peer),
            q(&format!("{peer}@example.invalid")),
            q(&peer),
            q(&organisation),
            q(&organisation),
            q(&template),
            q(&run),
            q(&template),
            q(&organisation),
            q(&room),
            q(&run),
        ))
        .await?;

        assert_eq!(
            save(&db, &unconnected, &peer, 5, Some("Current course chat peer")).await?,
            json!({
                "stars": 5,
                "comment": "Current course chat peer",
            })
        );
        assert_eq!(
            rating(&db, &peer, &peer).await?["received"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        db.sql(&format!(
            "\n    update public.chat_members set removed_at = now()\n    where room_id = {} and user_id = {}\n  ",
            q(&room),
            q(&peer),
        ))
        .await?;
        assert_eq!(rating(&db, &unconnected, &peer).await?, Value::Null);
        assert_err_matches(
            save(&db, &unconnected, &peer, 5, Some("Former chat peer")).await,
            "42501",
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&administrator)
        ))
        .await?;
        assert_eq!(rating(&db, &lecturer, &administrator).await?, Value::Null);
        assert_err_matches(
            save(&db, &lecturer, &administrator, 1, Some("Disabled account")).await,
            "42501",
        );

        for id in [&lecturer, &administrator] {
            let selector = db
                .sql(&format!(
                    "select private.deletion_selector(\n      private.deletion_scope('account', {}), 'private.person_ratings')",
                    q(id)
                ))
                .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.person_ratings x where {selector}"
                ))
                .await?,
                "2"
            );
        }

        Ok(())
    })
    .await
    .expect("db_person_rating failed");
}
