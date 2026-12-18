//! Ported from `scripts/chat-room-archive-db-tests.mjs`.
//! Personal archive stays bound to current room membership and never alters shared data.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn set_archive(
    db: &TestDatabase,
    who: &str,
    id: &str,
    flag: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!("select public.set_chat_personal_archive({},{flag})", q(id)),
    )
    .await
}

async fn list_archives(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    let val = db
        .actor_json(who, "select to_json(public.chat_personal_archives())")
        .await?;
    Ok(val
        .as_array()
        .ok_or_else(|| QaError::new("chat_personal_archives: expected JSON array"))?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect())
}

#[tokio::test]
async fn db_chat_room_archive() {
    if !crate::qa::require_portal_test_mode("db_chat_room_archive") {
        return;
    }

    with_default_test_database("chat_personal_archive", |db| async move {
        let a = random_uuid();
        let b = random_uuid();
        let stranger = random_uuid();
        let course = random_uuid();

        let users_values = [&a, &b, &stranger]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};
 insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'lecturer');",
            q(&a),
            q(&b),
            q(&stranger),
        ))
        .await?;

        let topic = db
            .actor(
                &a,
                &format!(
                    "select public.create_chat_group('Fictional group',array[{}::uuid],'topic',null)",
                    q(&b),
                ),
            )
            .await?;
        let dm = db
            .actor(&a, &format!("select public.create_dm({})", q(&b)))
            .await?;
        db.sql(&format!(
            "insert into public.chat_rooms(id, kind, title)
         values ({}, 'lecturer_course', 'Fictional course');
        insert into public.chat_members(room_id, user_id)
        values ({}, {});",
            q(&course),
            q(&course),
            q(&a),
        ))
        .await?;

        set_archive(&db, &a, &topic, "true").await?;
        set_archive(&db, &a, &dm, "true").await?;

        let mut actual_a = list_archives(&db, &a).await?;
        actual_a.sort();
        let mut expected_a = vec![topic.clone(), dm.clone()];
        expected_a.sort();
        assert_eq!(actual_a, expected_a);
        assert_eq!(list_archives(&db, &b).await?, Vec::<String>::new());

        assert_eq!(
            db.actor(
                &b,
                &format!(
                    "select count(*)
             from public.chat_rooms_list()
             where id = {}",
                    q(&topic),
                ),
            )
            .await?,
            "1",
        );
        db.actor(
            &a,
            &format!(
                "select public.send_message({},'Fictional retained access',{},null)",
                q(&topic),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(
            db.actor(
                &b,
                &format!(
                    "select count(*)
             from public.chat_messages({})
             where body = 'Fictional retained access'",
                    q(&topic),
                ),
            )
            .await?,
            "1",
        );
        assert_eq!(
            db.actor(
                &a,
                &format!(
                    "select count(*)
             from public.chat_rooms_list()
             where id in ({}, {})",
                    q(&topic),
                    q(&dm),
                ),
            )
            .await?,
            "2",
        );

        assert_rejected(set_archive(&db, &stranger, &topic, "true").await, "42501");
        assert_rejected(set_archive(&db, &a, &course, "true").await, "22023");
        assert_rejected(set_archive(&db, &a, &topic, "null").await, "22023");
        assert_rejected(
            db.actor(
                &a,
                &format!(
                    "update public.chat_members
             set personal_archived= true
             where room_id = {}
               and user_id = {}",
                    q(&topic),
                    q(&b),
                ),
            )
            .await,
            "42501",
        );

        set_archive(&db, &a, &topic, "false").await?;
        assert_eq!(list_archives(&db, &a).await?, vec![dm.clone()]);

        db.sql(&format!(
            "update public.chat_members
         set removed_at=clock_timestamp()
         where room_id = {}
           and user_id = {}",
            q(&dm),
            q(&a),
        ))
        .await?;
        assert_eq!(list_archives(&db, &a).await?, Vec::<String>::new());
        assert_rejected(set_archive(&db, &a, &dm, "false").await, "42501");

        db.sql(&format!(
            "update public.profiles
               set active= false
               where id = {}",
            q(&a),
        ))
        .await?;
        assert_rejected(set_archive(&db, &a, &topic, "true").await, "42501");
        assert_rejected(
            db.sql("set role anon;select public.chat_personal_archives()")
                .await,
            "42501",
        );

        println!(
            "PASS personal archive/restore, isolation, course exclusion, forgery, removal and suspension"
        );
        Ok(())
    })
    .await
    .expect("db_chat_room_archive failed");
}
